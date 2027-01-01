use crate::folders::Folder;
use crate::{Bookmark, Result, logins, privacy::is_web, protected_data};
use base64::prelude::*;
use html5ever::tokenizer::*;
use ring::{aead, digest, hmac, pbkdf2};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::Security::Cryptography::*,
    core::{HSTRING, Interface, PCWSTR},
};
use wry::{WebView, WebViewExtWindows};
use zeroize::{Zeroize, Zeroizing};

pub const SESSION_FILES: [&str; 3] = [
    "sessionstore.jsonlz4",
    "sessionstore-backups/recovery.jsonlz4",
    "sessionstore-backups/previous.jsonlz4",
];
const LIMIT: usize = 64 * 1024 * 1024;
const WEBKIT_EPOCH_DIFF_US: i64 = 11_644_473_600 * 1_000_000;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub folders: Vec<Folder>,
    pub marks: Vec<Bookmark>,
    // Bookmark edits share imported lists with pending writes until a list changes.
    pub history: Arc<Vec<Bookmark>>,
    pub tabs: Arc<Vec<Bookmark>>,
}
impl Library {
    pub fn counts(&self) -> [usize; 3] {
        [self.marks.len(), self.history.len(), self.tabs.len()]
    }
    pub fn merge(&mut self, other: &Self, which: [bool; 3]) {
        if which[0] {
            self.marks.extend_from_slice(&other.marks)
        }
        if which[1] {
            Arc::make_mut(&mut self.history).extend_from_slice(&other.history)
        }
        if which[2] {
            Arc::make_mut(&mut self.tabs).extend_from_slice(&other.tabs)
        }
    }
    pub fn unique(&mut self, old: &Self) {
        for (new, existing) in [
            (&mut self.marks, &old.marks),
            (Arc::make_mut(&mut self.history), &*old.history),
            (Arc::make_mut(&mut self.tabs), &*old.tabs),
        ] {
            let mut seen: HashSet<_> = existing
                .iter()
                .map(|m| (m.url.clone(), m.folder.clone()))
                .collect();
            new.retain(|m| seen.insert((m.url.clone(), m.folder.clone())));
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ImportedCookie {
    pub host: String,
    pub name: String,
    pub value: String,
    pub path: String,
    pub expires_unix: Option<f64>,
    pub is_secure: bool,
    pub is_httponly: bool,
    pub same_site: i32,
    pub updated_us: i64,
}
impl Drop for ImportedCookie {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

#[derive(Default)]
pub struct PendingImport {
    pub library: Library,
    pub cookies: Vec<ImportedCookie>,
    pub logins: Vec<logins::Entry>,
    pub icon_sources: Vec<PathBuf>,
    pub sources: Vec<String>,
    pub source_paths: Vec<(String, PathBuf)>,
    pub notes: Vec<String>,
    pub app_bound_cookies: usize,
    pub app_bound_logins: usize,
    pub needs_password: bool,
}
impl PendingImport {
    pub fn counts(&self) -> [usize; 5] {
        [
            self.library.marks.len(),
            self.library.history.len(),
            self.library.tabs.len(),
            self.cookies.len(),
            self.logins.len(),
        ]
    }
    pub fn is_empty(&self) -> bool {
        self.counts().iter().all(|&n| n == 0)
    }
    pub fn clear(&mut self) {
        self.library = Library::default();
        self.cookies.clear();
        self.logins.clear();
        self.icon_sources.clear();
        self.sources.clear();
        self.source_paths.clear();
        self.notes.clear();
        self.app_bound_cookies = 0;
        self.app_bound_logins = 0;
        self.needs_password = false;
    }
    pub fn dedup(&mut self, existing_lib: &Library, logins_path: &Path) {
        self.library.unique(existing_lib);
        logins::dedup_against_file(&mut self.logins, logins_path);
        // Deduplicate cookies by (lowercase host, name, path), keeping the newest update timestamp.
        let mut best: HashMap<(String, String, String), usize> = HashMap::new();
        let mut kept: Vec<ImportedCookie> = Vec::with_capacity(self.cookies.len());
        for c in std::mem::take(&mut self.cookies) {
            let key = (c.host.to_ascii_lowercase(), c.name.clone(), c.path.clone());
            if let Some(&idx) = best.get(&key) {
                if c.updated_us >= kept[idx].updated_us {
                    kept[idx] = c;
                }
            } else {
                best.insert(key, kept.len());
                kept.push(c);
            }
        }
        self.cookies = kept;
    }
    pub fn stage(
        &mut self,
        label: Option<&str>,
        path: &Path,
        existing_lib: &Library,
        logins_path: &Path,
        master_password: &str,
    ) -> Result<()> {
        let display = label
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        let mut part = PendingImport::default();
        if path.is_dir() {
            extract_profile_dir(path, &display, master_password, &mut part);
        } else {
            extract_single_file(path, master_password, &mut part)?;
        }
        if !self.sources.contains(&display) {
            self.sources.push(display.clone());
        }
        if !self.source_paths.iter().any(|(_, p)| p == path) {
            self.source_paths.push((display, path.to_path_buf()));
        }
        self.library.merge(&part.library, [true, true, true]);
        self.cookies.extend(part.cookies);
        self.logins.extend(part.logins);
        for icon_dir in part.icon_sources {
            if !self.icon_sources.contains(&icon_dir) {
                self.icon_sources.push(icon_dir);
            }
        }
        for note in part.notes {
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
        }
        self.app_bound_cookies += part.app_bound_cookies;
        self.app_bound_logins += part.app_bound_logins;
        self.needs_password |= part.needs_password;
        self.dedup(existing_lib, logins_path);
        Ok(())
    }
    pub fn stage_cookie_text(
        &mut self,
        text: &str,
        existing_lib: &Library,
        logins_path: &Path,
    ) -> Result<usize> {
        let parsed = parse_cookie_text(text);
        if parsed.is_empty() {
            return Err(
                "No valid unexpired cookies found. Paste Cookie-Editor JSON or Netscape cookies.txt."
                    .into(),
            );
        }
        let added = parsed.len();
        self.cookies.extend(parsed);
        let label = "Pasted cookies".to_owned();
        if !self.sources.contains(&label) {
            self.sources.push(label);
        }
        self.dedup(existing_lib, logins_path);
        Ok(added)
    }
    pub fn status_message(&self) -> String {
        let header = if self.sources.is_empty() {
            String::new()
        } else {
            format!("{} — ", self.sources.join(" + "))
        };
        let base = if self.is_empty() {
            if self.needs_password {
                "Primary password required to unlock logins."
            } else if self.app_bound_cookies > 0 || self.app_bound_logins > 0 {
                "Browser data uses Windows App-Bound Encryption."
            } else {
                "No new items found (everything is already in Naut or unreadable)."
            }
        } else {
            "Choose what to import."
        };
        format!("{header}{base}")
    }
}

fn now_unix_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn add(list: &mut Vec<Bookmark>, title: &str, link: &str) {
    let link = link.trim();
    if link.len() > 8192 || !is_web(link) {
        return;
    }
    let Ok(parsed) = Url::parse(link) else {
        return;
    };
    let url = parsed.to_string();
    let title = title
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect();
    list.push(Bookmark {
        title,
        url,
        folder: vec![],
    })
}

#[derive(Default)]
struct Links {
    heading: RefCell<Option<String>>,
    path: RefCell<Folder>,
    current: RefCell<Option<(String, String)>>,
    rows: RefCell<Vec<Bookmark>>,
}
impl TokenSink for Links {
    type Handle = ();
    fn process_token(&self, t: Token, _: u64) -> TokenSinkResult<()> {
        match t {
            TagToken(tag) if &*tag.name == "h3" => {
                if tag.kind == StartTag {
                    self.heading.replace(Some(String::new()));
                } else if let Some(name) = self.heading.take()
                    && self.path.borrow().len() < 40
                {
                    self.path
                        .borrow_mut()
                        .push(name.trim().chars().take(120).collect());
                }
            }
            TagToken(tag) if &*tag.name == "dl" && tag.kind == EndTag => {
                self.path.borrow_mut().pop();
            }
            TagToken(tag) if &*tag.name == "a" => {
                if let Some((title, url)) = self.current.take() {
                    let mut rows = self.rows.borrow_mut();
                    let n = rows.len();
                    add(&mut rows, &title, &url);
                    if let Some(m) = rows.get_mut(n) {
                        m.folder = self.path.borrow().clone();
                    }
                }
                if tag.kind == StartTag
                    && let Some(a) = tag.attrs.iter().find(|a| &*a.name.local == "href")
                {
                    self.current
                        .replace(Some((String::new(), a.value.to_string())));
                }
            }
            CharacterTokens(text) => {
                if let Some(name) = self.heading.borrow_mut().as_mut() {
                    name.push_str(&text)
                }
                if let Some((title, _)) = self.current.borrow_mut().as_mut() {
                    title.push_str(&text)
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn html(raw: &str) -> Vec<Bookmark> {
    let input = BufferQueue::default();
    input.push_back(raw.into());
    let t = Tokenizer::new(Links::default(), Default::default());
    let _ = t.feed(&input);
    t.end();
    t.sink.rows.into_inner()
}

fn json_link(out: &mut Vec<Bookmark>, v: &Value) {
    let link = v["url"].as_str().or(v["uri"].as_str()).unwrap_or("");
    let title = v["title"].as_str().or(v["name"].as_str()).unwrap_or("");
    add(out, title, link)
}

fn tree(out: &mut Vec<Bookmark>, v: &Value, mut path: Folder) {
    let n = out.len();
    json_link(out, v);
    if let Some(m) = out.get_mut(n) {
        m.folder = path;
        return;
    }
    if let Some(children) = v["children"].as_array().or_else(|| v.as_array()) {
        if let Some(name) = v["title"].as_str().or(v["name"].as_str())
            && !name.trim().is_empty()
            && path.len() < 40
        {
            path.push(name.trim().chars().take(120).collect())
        }
        for child in children {
            tree(out, child, path.clone())
        }
    }
}

fn try_parse_json_cookies(v: &Value, out: &mut Vec<ImportedCookie>) -> bool {
    let arr = v.as_array().or_else(|| v["cookies"].as_array());
    let Some(items) = arr else {
        return false;
    };
    if items.is_empty() {
        return false;
    }
    let looks_like_cookies = items.iter().take(5).any(|item| {
        (item["domain"].is_string() || item["host"].is_string())
            && item["name"].is_string()
            && item["value"].is_string()
    });
    if !looks_like_cookies {
        return false;
    }
    let now = now_unix_secs();
    let now_us = (now * 1_000_000.0) as i64;
    for item in items {
        let Some(host) = item["domain"].as_str().or_else(|| item["host"].as_str()) else {
            continue;
        };
        let Some(name) = item["name"].as_str() else {
            continue;
        };
        let Some(value) = item["value"].as_str() else {
            continue;
        };
        if host.trim().is_empty() || name.is_empty() {
            continue;
        }
        let path = item["path"].as_str().unwrap_or("/");
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        let raw_exp = item["expirationDate"]
            .as_f64()
            .or_else(|| item["expiry"].as_f64())
            .or_else(|| item["expires"].as_f64());
        let expires_unix = match raw_exp {
            Some(e) if e > 0.0 => {
                let secs = if e >= 1e11 { e / 1000.0 } else { e };
                if secs < now {
                    continue;
                }
                Some(secs)
            }
            _ => None,
        };
        let is_secure = item["secure"].as_bool().unwrap_or(false)
            || name.starts_with("__Secure-")
            || name.starts_with("__Host-");
        let is_httponly = item["httpOnly"]
            .as_bool()
            .or_else(|| item["httponly"].as_bool())
            .unwrap_or(false);
        let same_site = if let Some(n) = item["sameSite"].as_i64() {
            match n {
                0 if is_secure => 0,
                2 => 2,
                _ => 1,
            }
        } else {
            match item["sameSite"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "no_restriction" | "none" if is_secure => 0,
                "strict" => 2,
                "" | "unspecified"
                    if is_secure
                        && (name.starts_with("__Secure-3P") || name.starts_with("__Host-3P")) =>
                {
                    0
                }
                _ => 1,
            }
        };
        let host_only = item["hostOnly"].as_bool();
        let mut clean_host = host.trim().to_owned();
        if name.starts_with("__Host-") || host_only == Some(true) {
            clean_host = clean_host.trim_start_matches('.').to_owned();
        } else if host_only == Some(false) && !clean_host.starts_with('.') {
            clean_host.insert(0, '.');
        }
        out.push(ImportedCookie {
            host: clean_host,
            name: name.to_owned(),
            value: value.to_owned(),
            path: if name.starts_with("__Host-") {
                "/".into()
            } else {
                path
            },
            expires_unix,
            is_secure,
            is_httponly,
            same_site,
            updated_us: now_us,
        });
    }
    true
}

fn read_json(data: &[u8], out: &mut Library) -> Result<()> {
    let v: Value = serde_json::from_slice(data)?;
    if let Some(roots) = v["roots"].as_object() {
        for node in roots.values() {
            tree(&mut out.marks, node, vec![])
        }
    } else if let Some(rows) = v["Browser History"]
        .as_array()
        .or_else(|| v["history"].as_array())
    {
        for row in rows {
            json_link(Arc::make_mut(&mut out.history), row)
        }
        if v["marks"].is_array() {
            tree(&mut out.marks, &v["marks"], vec![])
        }
    } else if v["windows"].is_null() && v["tabs"].is_null() {
        tree(&mut out.marks, &v, vec![])
    }
    for w in std::iter::once(&v).chain(v["windows"].as_array().into_iter().flatten()) {
        for tab in w["tabs"].as_array().into_iter().flatten() {
            if let Some(entries) = tab["entries"].as_array() {
                let i = tab["index"]
                    .as_u64()
                    .unwrap_or(entries.len() as u64)
                    .saturating_sub(1) as usize;
                if let Some(entry) = entries.get(i) {
                    json_link(Arc::make_mut(&mut out.tabs), entry)
                }
            } else {
                json_link(Arc::make_mut(&mut out.tabs), tab)
            }
        }
    }
    Ok(())
}

pub fn readonly(path: &Path) -> Result<Connection> {
    // Immutable mode avoids creating journal files in another browser's profile.
    let mut uri = Url::from_file_path(path).map_err(|_| "Select a local database.")?;
    uri.set_query(Some("immutable=1&mode=ro"));
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    Ok(db)
}

/// Copy a SQLite database (plus any -wal/-shm sidecars) into a temporary directory
/// so committed WAL writes are visible and the source browser profile is never touched.
pub fn open_db_snapshot(path: &Path) -> Result<(Connection, Option<tempfile::TempDir>)> {
    if let Ok(tmp) = tempfile::Builder::new().prefix("naut-imp-").tempdir() {
        let base_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let dst = tmp.path().join(&base_name);
        if fs::copy(path, &dst).is_ok() {
            let raw = path.as_os_str().to_string_lossy();
            for suffix in ["-wal", "-shm", "-journal"] {
                let side = PathBuf::from(format!("{raw}{suffix}"));
                if side.is_file() {
                    let _ = fs::copy(&side, tmp.path().join(format!("{base_name}{suffix}")));
                }
            }
            if let Ok(db) = Connection::open_with_flags(&dst, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                let _ = db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;");
                return Ok((db, Some(tmp)));
            }
        }
    }
    Ok((readonly(path)?, None))
}

fn sqlite_links(path: &Path, out: &mut Library, firefox: bool) -> Result<()> {
    let (db, _tmp) = open_db_snapshot(path)?;
    let read = |sql: &str, list: &mut Vec<Bookmark>| -> Result<()> {
        let mut statement = db.prepare(sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            if let Ok(url) = row.get::<_, String>(1) {
                add(list, &row.get::<_, String>(0).unwrap_or_default(), &url)
            }
        }
        Ok(())
    };
    if firefox {
        let mut folders = HashMap::new();
        let mut q = db.prepare("SELECT id,parent,title FROM moz_bookmarks WHERE type=2")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            folders.insert(
                r.get::<_, i64>(0)?,
                (
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2).unwrap_or_default(),
                ),
            );
        }
        let mut q = db.prepare(
            "SELECT coalesce(b.title,p.title),p.url,b.parent FROM moz_bookmarks b JOIN moz_places p ON b.fk=p.id WHERE b.type=1 ORDER BY b.parent,b.position",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let n = out.marks.len();
            add(
                &mut out.marks,
                &r.get::<_, String>(0).unwrap_or_default(),
                &r.get::<_, String>(1)?,
            );
            if let Some(m) = out.marks.get_mut(n) {
                let mut parent = r.get::<_, i64>(2)?;
                for _ in 0..40 {
                    let Some((id, name)) = folders.get(&parent) else {
                        break;
                    };
                    if !name.trim().is_empty() {
                        m.folder.push(name.trim().chars().take(120).collect())
                    }
                    parent = *id;
                }
                m.folder.reverse();
            }
        }
        read(
            "SELECT title,url FROM moz_places WHERE last_visit_date IS NOT NULL ORDER BY last_visit_date DESC LIMIT 100000",
            Arc::make_mut(&mut out.history),
        )?;
    } else {
        read(
            "SELECT title,url FROM urls WHERE last_visit_time>0 ORDER BY last_visit_time DESC LIMIT 100000",
            Arc::make_mut(&mut out.history),
        )?;
    }
    Ok(())
}

// --- Windows CNG BCrypt CBC helper (AES-256-CBC and 3DES-CBC for Firefox key4.db / logins.json) ---
struct BcryptCleanup {
    alg: BCRYPT_ALG_HANDLE,
    key: BCRYPT_KEY_HANDLE,
}
impl Drop for BcryptCleanup {
    fn drop(&mut self) {
        unsafe {
            if !self.key.is_invalid() {
                let _ = BCryptDestroyKey(self.key);
            }
            if !self.alg.is_invalid() {
                let _ = BCryptCloseAlgorithmProvider(self.alg, 0);
            }
        }
    }
}

fn unpad_pkcs7(data: &mut Vec<u8>, block_size: usize) -> Result<()> {
    let Some(&pad) = data.last() else {
        return Err("Empty decrypted block.".into());
    };
    let pad_len = pad as usize;
    if pad_len == 0 || pad_len > block_size || pad_len > data.len() {
        return Err("Invalid PKCS#7 padding.".into());
    }
    if !data[data.len() - pad_len..].iter().all(|&b| b == pad) {
        return Err("Invalid PKCS#7 padding.".into());
    }
    data.truncate(data.len() - pad_len);
    Ok(())
}

fn bcrypt_cbc_decrypt(
    alg_id: PCWSTR,
    key: &[u8],
    iv: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let block_size = iv.len();
    if ciphertext.is_empty() || block_size == 0 || !ciphertext.len().is_multiple_of(block_size) {
        return Err("Invalid CBC ciphertext length.".into());
    }
    let mut guard = BcryptCleanup {
        alg: BCRYPT_ALG_HANDLE::default(),
        key: BCRYPT_KEY_HANDLE::default(),
    };
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut guard.alg,
            alg_id,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()?;
        let mode: Vec<u8> = BCRYPT_CHAIN_MODE_CBC
            .as_wide()
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .chain([0u8, 0u8])
            .collect();
        BCryptSetProperty(BCRYPT_HANDLE(guard.alg.0), BCRYPT_CHAINING_MODE, &mode, 0).ok()?;
        BCryptGenerateSymmetricKey(guard.alg, &mut guard.key, None, key, 0).ok()?;
        let mut iv_buf = Zeroizing::new(iv.to_vec());
        let mut out = Zeroizing::new(vec![0u8; ciphertext.len()]);
        let mut written = 0u32;
        BCryptDecrypt(
            guard.key,
            Some(ciphertext),
            None,
            Some(iv_buf.as_mut_slice()),
            Some(out.as_mut_slice()),
            &mut written,
            BCRYPT_FLAGS(0),
        )
        .ok()?;
        out.truncate(written as usize);
        unpad_pkcs7(&mut out, block_size)?;
        Ok(out)
    }
}

// --- Minimal bounds-checked ASN.1 DER parser ---
#[derive(Clone, Copy)]
struct Der<'a> {
    tag: u8,
    body: &'a [u8],
    raw: &'a [u8],
}

fn parse_der(input: &[u8]) -> Option<(Der<'_>, &[u8])> {
    if input.len() < 2 {
        return None;
    }
    let tag = input[0];
    let first_len = input[1];
    let (len, header_len) = if first_len < 0x80 {
        (first_len as usize, 2usize)
    } else {
        let count = (first_len & 0x7f) as usize;
        if count == 0 || count > 4 || input.len() < 2 + count {
            return None;
        }
        let mut len = 0usize;
        for &b in &input[2..2 + count] {
            len = (len << 8) | b as usize;
        }
        (len, 2 + count)
    };
    let end = header_len.checked_add(len)?;
    if end > input.len() {
        return None;
    }
    Some((
        Der {
            tag,
            body: &input[header_len..end],
            raw: &input[..end],
        },
        &input[end..],
    ))
}

fn der_children(mut body: &[u8]) -> Option<Vec<Der<'_>>> {
    let mut items = Vec::new();
    while !body.is_empty() {
        let (item, rest) = parse_der(body)?;
        items.push(item);
        body = rest;
    }
    Some(items)
}

fn der_u32(body: &[u8]) -> Option<u32> {
    if body.is_empty() || body.len() > 5 {
        return None;
    }
    let mut val = 0u64;
    for &b in body {
        val = (val << 8) | b as u64;
    }
    u32::try_from(val).ok()
}

// OID 1.2.840.113549.1.5.13 (PBES2)
const OID_PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
// OID 1.2.840.113549.1.12.5.1.3 (pbeWithSHA1And3-KeyTripleDES-CBC / Mozilla NSS legacy PBE)
const OID_NSS_3DES_PBE: &[u8] = &[
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01, 0x03,
];

fn decrypt_nss_pbe(
    global_salt: &[u8],
    master_password: &[u8],
    der: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let (top, _) = parse_der(der).ok_or("Invalid NSS DER envelope.")?;
    if top.tag != 0x30 {
        return Err("Invalid NSS DER sequence.".into());
    }
    let top_items = der_children(top.body).ok_or("Invalid NSS DER children.")?;
    if top_items.len() < 2 {
        return Err("Truncated NSS PBE record.".into());
    }
    let algo_items = der_children(top_items[0].body).ok_or("Invalid NSS algorithm.")?;
    if algo_items.len() < 2 {
        return Err("Truncated NSS algorithm.".into());
    }
    let oid = algo_items[0].body;
    let params = algo_items[1];
    let ciphertext = top_items[1].body;

    // HP = SHA1(global_salt || master_password)
    let mut hp_in = Zeroizing::new(Vec::with_capacity(global_salt.len() + master_password.len()));
    hp_in.extend_from_slice(global_salt);
    hp_in.extend_from_slice(master_password);
    let hp = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &hp_in);

    if oid == OID_PBES2 {
        let pbes2 = der_children(params.body).ok_or("Invalid PBES2 params.")?;
        if pbes2.len() < 2 {
            return Err("Truncated PBES2 params.".into());
        }
        let kdf_seq = der_children(pbes2[0].body).ok_or("Invalid PBKDF2 sequence.")?;
        let kdf_params =
            der_children(kdf_seq.get(1).ok_or("Missing PBKDF2 params.")?.body)
                .ok_or("Invalid PBKDF2 params.")?;
        let entry_salt = kdf_params.first().ok_or("Missing PBKDF2 salt.")?.body;
        let iterations = der_u32(kdf_params.get(1).ok_or("Missing PBKDF2 iterations.")?.body)
            .ok_or("Invalid PBKDF2 iterations.")?;
        let key_len = kdf_params
            .get(2)
            .filter(|d| d.tag == 0x02)
            .and_then(|d| der_u32(d.body))
            .unwrap_or(32) as usize;
        if key_len != 32 || iterations == 0 || iterations > 5_000_000 {
            return Err("Unsupported PBES2 key parameters.".into());
        }

        let enc_seq = der_children(pbes2[1].body).ok_or("Invalid PBES2 cipher.")?;
        let iv_item = *enc_seq.get(1).ok_or("Missing PBES2 IV.")?;
        let iv: Vec<u8> = if iv_item.body.len() == 16 {
            iv_item.body.to_vec()
        } else if iv_item.body.len() == 14 && iv_item.raw.len() == 16 {
            // Mozilla NSS uses the full 16-byte DER OCTET STRING ([0x04, 0x0e, <14 bytes>]) as the AES-CBC IV.
            iv_item.raw.to_vec()
        } else {
            return Err("Unsupported PBES2 IV length.".into());
        };

        let mut key = Zeroizing::new(vec![0u8; 32]);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            NonZeroU32::new(iterations).unwrap(),
            entry_salt,
            hp.as_ref(),
            &mut key,
        );
        bcrypt_cbc_decrypt(BCRYPT_AES_ALGORITHM, &key, &iv, ciphertext)
    } else if oid == OID_NSS_3DES_PBE {
        let pbe_params = der_children(params.body).ok_or("Invalid 3DES PBE params.")?;
        let entry_salt = pbe_params.first().ok_or("Missing 3DES salt.")?.body;
        let mut pes = [0u8; 20];
        let copy_len = entry_salt.len().min(20);
        pes[..copy_len].copy_from_slice(&entry_salt[..copy_len]);

        let mut chp_in = Zeroizing::new(Vec::with_capacity(20 + entry_salt.len()));
        chp_in.extend_from_slice(hp.as_ref());
        chp_in.extend_from_slice(entry_salt);
        let chp = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &chp_in);

        let hmac_key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, chp.as_ref());
        let mut k1_in = Vec::with_capacity(20 + entry_salt.len());
        k1_in.extend_from_slice(&pes);
        k1_in.extend_from_slice(entry_salt);
        let k1 = hmac::sign(&hmac_key, &k1_in);
        let tk = hmac::sign(&hmac_key, &pes);
        let mut k2_in = Vec::with_capacity(20 + entry_salt.len());
        k2_in.extend_from_slice(tk.as_ref());
        k2_in.extend_from_slice(entry_salt);
        let k2 = hmac::sign(&hmac_key, &k2_in);

        let mut k = Zeroizing::new(Vec::with_capacity(40));
        k.extend_from_slice(k1.as_ref());
        k.extend_from_slice(k2.as_ref());
        bcrypt_cbc_decrypt(BCRYPT_3DES_ALGORITHM, &k[..24], &k[32..40], ciphertext)
    } else {
        Err("Unsupported Firefox key encryption algorithm.".into())
    }
}

fn decrypt_nss_sdr(master_key: &[u8], b64: &str) -> Result<Zeroizing<String>> {
    let raw = BASE64_STANDARD.decode(b64.trim())?;
    let (top, _) = parse_der(&raw).ok_or("Invalid SDR DER.")?;
    let items = der_children(top.body).ok_or("Invalid SDR sequence.")?;
    if items.len() < 3 {
        return Err("Truncated SDR payload.".into());
    }
    let algo = der_children(items[1].body).ok_or("Invalid SDR cipher.")?;
    let iv = algo.get(1).ok_or("Missing SDR IV.")?.body;
    let ciphertext = items[2].body;
    let plain = if iv.len() == 8 && master_key.len() >= 24 {
        bcrypt_cbc_decrypt(BCRYPT_3DES_ALGORITHM, &master_key[..24], iv, ciphertext)?
    } else if iv.len() == 16 && master_key.len() >= 32 {
        bcrypt_cbc_decrypt(BCRYPT_AES_ALGORITHM, &master_key[..32], iv, ciphertext)?
    } else {
        return Err("Unsupported SDR IV or key length.".into());
    };
    let text = String::from_utf8(plain.to_vec())?;
    Ok(Zeroizing::new(text))
}

enum FirefoxLoginsResult {
    Found(Vec<logins::Entry>),
    NeedsPassword,
    Missing,
    Failed(String),
}

fn extract_firefox_logins(profile: &Path, master_password: &str) -> FirefoxLoginsResult {
    let logins_path = profile.join("logins.json");
    let key4_path = profile.join("key4.db");
    if !logins_path.is_file() || !key4_path.is_file() {
        return FirefoxLoginsResult::Missing;
    }
    let Ok(raw_json) = fs::read(&logins_path) else {
        return FirefoxLoginsResult::Failed("Could not read logins.json.".into());
    };
    let Ok(v) = serde_json::from_slice::<Value>(&raw_json) else {
        return FirefoxLoginsResult::Failed("Invalid logins.json.".into());
    };
    let Some(rows) = v["logins"].as_array() else {
        return FirefoxLoginsResult::Found(vec![]);
    };
    if rows.is_empty() {
        return FirefoxLoginsResult::Found(vec![]);
    }
    let Ok((db, _tmp)) = open_db_snapshot(&key4_path) else {
        return FirefoxLoginsResult::Failed("Could not open key4.db.".into());
    };
    let meta_row: rusqlite::Result<(Vec<u8>, Vec<u8>)> =
        db.query_row("SELECT item1, item2 FROM metadata WHERE id = 'password'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        });
    let Ok((global_salt, item2)) = meta_row else {
        return FirefoxLoginsResult::Failed("Unsupported key4.db metadata.".into());
    };
    let check = decrypt_nss_pbe(&global_salt, master_password.as_bytes(), &item2);
    let Ok(check_bytes) = check else {
        return FirefoxLoginsResult::NeedsPassword;
    };
    if check_bytes.as_slice() != b"password-check" {
        return FirefoxLoginsResult::NeedsPassword;
    }

    // Prefer the standard SDR key (CKA_ID = f8000000000000000000000000000001), fallback to first a11.
    let sdr_cka_id: [u8; 16] = [
        0xf8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
    ];
    let mut a11_blob: Option<Vec<u8>> = None;
    if let Ok(mut stmt) = db.prepare("SELECT a11, a102 FROM nssPrivate WHERE a11 IS NOT NULL")
        && let Ok(mut q) = stmt.query([])
    {
        while let Ok(Some(r)) = q.next() {
            let Ok(a11) = r.get::<_, Vec<u8>>(0) else {
                continue;
            };
            let a102: Vec<u8> = r.get(1).unwrap_or_default();
            if a102 == sdr_cka_id {
                a11_blob = Some(a11);
                break;
            }
            if a11_blob.is_none() {
                a11_blob = Some(a11);
            }
        }
    }
    let Some(a11) = a11_blob else {
        return FirefoxLoginsResult::Failed("Could not find encryption key in key4.db.".into());
    };
    let Ok(master_key) = decrypt_nss_pbe(&global_salt, master_password.as_bytes(), &a11) else {
        return FirefoxLoginsResult::NeedsPassword;
    };

    let mut entries = Vec::new();
    for row in rows {
        let host = row["hostname"].as_str().unwrap_or("");
        let Some(site) = logins::normalize_site(host) else {
            continue;
        };
        let (Some(eu), Some(ep)) = (
            row["encryptedUsername"].as_str(),
            row["encryptedPassword"].as_str(),
        ) else {
            continue;
        };
        let (Ok(user), Ok(pass)) = (
            decrypt_nss_sdr(&master_key, eu),
            decrypt_nss_sdr(&master_key, ep),
        ) else {
            continue;
        };
        if !pass.is_empty() && pass.len() <= 4096 && user.len() <= 2048 {
            entries.push(logins::Entry {
                site,
                username: user.as_str().to_owned(),
                password: pass.as_str().to_owned(),
            });
        }
    }
    FirefoxLoginsResult::Found(entries)
}

// --- Gecko cookies.sqlite ---
fn extract_firefox_cookies(path: &Path, out: &mut Vec<ImportedCookie>) -> Result<()> {
    let (db, _tmp) = open_db_snapshot(path)?;
    let now = now_unix_secs();
    let now_us = (now * 1_000_000.0) as i64;
    let modern = db.prepare(
        "SELECT originAttributes, name, value, host, path, expiry, isSecure, isHttpOnly, sameSite, updateTime FROM moz_cookies",
    );
    let mut stmt = match modern {
        Ok(s) => s,
        Err(_) => db.prepare(
            "SELECT '' as originAttributes, name, value, host, path, expiry, isSecure, isHttpOnly, 1 as sameSite, lastAccessed FROM moz_cookies",
        )?,
    };
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let oa: String = r.get(0).unwrap_or_default();
        // Keep unpartitioned default cookies (skip private / container-isolated cookies).
        if !oa.is_empty() {
            continue;
        }
        let Ok(name) = r.get::<_, String>(1) else {
            continue;
        };
        let Ok(value) = r.get::<_, String>(2) else {
            continue;
        };
        let Ok(host) = r.get::<_, String>(3) else {
            continue;
        };
        if host.trim().is_empty() || name.is_empty() {
            continue;
        }
        let path_str: String = r.get(4).unwrap_or_else(|_| "/".into());
        let expiry: i64 = r.get(5).unwrap_or(0);
        let expires_unix = if expiry <= 0 {
            None
        } else {
            let secs = if expiry >= 100_000_000_000 {
                expiry as f64 / 1000.0
            } else {
                expiry as f64
            };
            if secs < now {
                continue;
            }
            Some(secs)
        };
        let is_secure = r.get::<_, i64>(6).unwrap_or(0) != 0;
        let is_httponly = r.get::<_, i64>(7).unwrap_or(0) != 0;
        let raw_ss = r.get::<_, i64>(8).unwrap_or(1);
        let same_site = match raw_ss {
            0 if is_secure => 0,
            2 => 2,
            _ => 1,
        };
        let updated_us = r.get::<_, i64>(9).unwrap_or(now_us);
        out.push(ImportedCookie {
            host: host.trim().to_owned(),
            name,
            value,
            path: if path_str.starts_with('/') {
                path_str
            } else {
                format!("/{path_str}")
            },
            expires_unix,
            is_secure,
            is_httponly,
            same_site,
            updated_us,
        });
    }
    Ok(())
}

// --- Chromium Local State / DPAPI / AES-256-GCM ---
fn read_chromium_key(profile: &Path) -> Option<Zeroizing<Vec<u8>>> {
    let candidates = [
        Some(profile.join("Local State")),
        profile.parent().map(|p| p.join("Local State")),
        profile
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("Local State")),
    ];
    for candidate in candidates.into_iter().flatten() {
        if !candidate.is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(&candidate) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(enc_b64) = v["os_crypt"]["encrypted_key"].as_str() else {
            continue;
        };
        let Ok(raw) = BASE64_STANDARD.decode(enc_b64.trim()) else {
            continue;
        };
        if let Some(dpapi_blob) = raw.strip_prefix(b"DPAPI")
            && let Ok(key) = protected_data::protect(dpapi_blob, false)
            && key.len() == 32
        {
            return Some(key);
        }
    }
    None
}

enum ChromiumSecret {
    Plain(Zeroizing<Vec<u8>>),
    AppBound,
    Failed,
}

fn decrypt_chromium_blob(blob: &[u8], master_key: Option<&[u8]>) -> ChromiumSecret {
    if blob.is_empty() {
        return ChromiumSecret::Plain(Zeroizing::new(Vec::new()));
    }
    if blob.starts_with(b"v20") {
        return ChromiumSecret::AppBound;
    }
    if (blob.starts_with(b"v10") || blob.starts_with(b"v11")) && blob.len() >= 3 + 12 + 16 {
        let Some(key_bytes) = master_key else {
            return ChromiumSecret::Failed;
        };
        let Ok(unbound) = aead::UnboundKey::new(&aead::AES_256_GCM, key_bytes) else {
            return ChromiumSecret::Failed;
        };
        let key = aead::LessSafeKey::new(unbound);
        let Ok(nonce) = aead::Nonce::try_assume_unique_for_key(&blob[3..15]) else {
            return ChromiumSecret::Failed;
        };
        let mut buf = Zeroizing::new(blob[15..].to_vec());
        return match key.open_in_place(nonce, aead::Aad::empty(), &mut buf) {
            Ok(plain) => {
                let len = plain.len();
                buf.truncate(len);
                ChromiumSecret::Plain(buf)
            }
            Err(_) => ChromiumSecret::Failed,
        };
    }
    match protected_data::protect(blob, false) {
        Ok(plain) => ChromiumSecret::Plain(plain),
        Err(_) => ChromiumSecret::Failed,
    }
}

fn extract_chromium_cookies(
    db_path: &Path,
    profile_hint: &Path,
    out: &mut Vec<ImportedCookie>,
) -> Result<usize> {
    let (db, _tmp) = open_db_snapshot(db_path)?;
    let master_key = read_chromium_key(profile_hint);
    let db_version: i64 = db
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |r| {
            r.get::<_, String>(0)
                .map(|s| s.parse::<i64>().unwrap_or(0))
                .or_else(|_| r.get::<_, i64>(0))
        })
        .unwrap_or(0);
    let modern = db.prepare(
        "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite, last_update_utc FROM cookies",
    );
    let mut stmt = match modern {
        Ok(s) => s,
        Err(_) => db.prepare(
            "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, 1, last_access_utc FROM cookies",
        )?,
    };
    let now = now_unix_secs();
    let mut app_bound = 0usize;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let Ok(host) = r.get::<_, String>(0) else {
            continue;
        };
        let Ok(name) = r.get::<_, String>(1) else {
            continue;
        };
        if host.trim().is_empty() || name.is_empty() {
            continue;
        }
        let plain_val: String = r.get(2).unwrap_or_default();
        let enc_val: Vec<u8> = r.get(3).unwrap_or_default();
        let value = if !plain_val.is_empty() {
            plain_val
        } else if !enc_val.is_empty() {
            match decrypt_chromium_blob(&enc_val, master_key.as_deref().map(Vec::as_slice)) {
                ChromiumSecret::Plain(raw) => {
                    let slice = if db_version >= 24 && raw.len() >= 32 {
                        let expected = digest::digest(&digest::SHA256, host.as_bytes());
                        if &raw[..32] == expected.as_ref() {
                            &raw[32..]
                        } else {
                            &raw[..]
                        }
                    } else {
                        &raw[..]
                    };
                    match std::str::from_utf8(slice) {
                        Ok(s) => s.to_owned(),
                        Err(_) => continue,
                    }
                }
                ChromiumSecret::AppBound => {
                    app_bound += 1;
                    continue;
                }
                ChromiumSecret::Failed => continue,
            }
        } else {
            String::new()
        };
        let path_str: String = r.get(4).unwrap_or_else(|_| "/".into());
        let exp_wk: i64 = r.get(5).unwrap_or(0);
        let expires_unix = if exp_wk <= 0 {
            None
        } else {
            let secs = (exp_wk - WEBKIT_EPOCH_DIFF_US) as f64 / 1_000_000.0;
            if secs < now {
                continue;
            }
            Some(secs)
        };
        let is_secure = r.get::<_, i64>(6).unwrap_or(0) != 0;
        let is_httponly = r.get::<_, i64>(7).unwrap_or(0) != 0;
        let raw_ss = r.get::<_, i64>(8).unwrap_or(1);
        let same_site = match raw_ss {
            0 if is_secure => 0,
            2 => 2,
            _ => 1,
        };
        let upd_wk = r.get::<_, i64>(9).unwrap_or(0);
        let updated_us = if upd_wk > WEBKIT_EPOCH_DIFF_US {
            upd_wk - WEBKIT_EPOCH_DIFF_US
        } else {
            (now * 1_000_000.0) as i64
        };
        out.push(ImportedCookie {
            host: host.trim().to_owned(),
            name,
            value,
            path: if path_str.starts_with('/') {
                path_str
            } else {
                format!("/{path_str}")
            },
            expires_unix,
            is_secure,
            is_httponly,
            same_site,
            updated_us,
        });
    }
    Ok(app_bound)
}

fn extract_chromium_logins(
    db_path: &Path,
    profile_hint: &Path,
    out: &mut Vec<logins::Entry>,
) -> Result<usize> {
    let (db, _tmp) = open_db_snapshot(db_path)?;
    let master_key = read_chromium_key(profile_hint);
    let mut stmt = db.prepare(
        "SELECT origin_url, action_url, username_value, password_value FROM logins WHERE blacklisted_by_user = 0",
    )?;
    let mut rows = stmt.query([])?;
    let mut app_bound = 0usize;
    while let Some(r) = rows.next()? {
        let origin_url: String = r.get(0).unwrap_or_default();
        let action_url: String = r.get(1).unwrap_or_default();
        let Some(site) =
            logins::normalize_site(&origin_url).or_else(|| logins::normalize_site(&action_url))
        else {
            continue;
        };
        let username: String = r.get(2).unwrap_or_default();
        let enc_pass: Vec<u8> = r.get(3).unwrap_or_default();
        if enc_pass.is_empty() {
            continue;
        }
        match decrypt_chromium_blob(&enc_pass, master_key.as_deref().map(Vec::as_slice)) {
            ChromiumSecret::Plain(raw) => {
                if let Ok(pass) = std::str::from_utf8(&raw)
                    && !pass.is_empty()
                    && pass.len() <= 4096
                    && username.len() <= 2048
                {
                    out.push(logins::Entry {
                        site,
                        username,
                        password: pass.to_owned(),
                    });
                }
            }
            ChromiumSecret::AppBound => app_bound += 1,
            ChromiumSecret::Failed => {}
        }
    }
    Ok(app_bound)
}

// --- Chromium SNSS Session / Tabs parser ---
fn parse_snss_tabs(data: &[u8], out: &mut Vec<Bookmark>) {
    if data.len() < 8 || &data[..4] != b"SNSS" {
        return;
    }
    let mut pos = 8usize;
    let mut latest: HashMap<i32, (i32, String, String)> = HashMap::new();
    let mut order: Vec<i32> = Vec::new();
    while pos + 3 <= data.len() {
        let size = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if size == 0 || pos + size > data.len() {
            break;
        }
        let cmd = data[pos];
        let payload = &data[pos + 1..pos + size];
        pos += size;
        // Command 1 (TabRestore/Tabs_*) and Command 6 (Session_*) are kCommandUpdateTabNavigation.
        if (cmd == 1 || cmd == 6) && payload.len() >= 16 {
            let tab_id = i32::from_le_bytes(payload[4..8].try_into().unwrap());
            let nav_index = i32::from_le_bytes(payload[8..12].try_into().unwrap());
            let url_len = u32::from_le_bytes(payload[12..16].try_into().unwrap()) as usize;
            let url_start = 16usize;
            let Some(url_end) = url_start.checked_add(url_len) else {
                continue;
            };
            if url_end > payload.len() || url_len == 0 || url_len > 8192 {
                continue;
            }
            let Ok(url_str) = std::str::from_utf8(&payload[url_start..url_end]) else {
                continue;
            };
            if !is_web(url_str) {
                continue;
            }
            let title_pos = (url_end + 3) & !3;
            let title = if title_pos + 4 <= payload.len() {
                let chars =
                    u32::from_le_bytes(payload[title_pos..title_pos + 4].try_into().unwrap())
                        as usize;
                let byte_len = chars.saturating_mul(2);
                if chars <= 512 && title_pos + 4 + byte_len <= payload.len() {
                    let units: Vec<u16> = payload[title_pos + 4..title_pos + 4 + byte_len]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    String::from_utf16_lossy(&units)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            if !latest.contains_key(&tab_id) {
                order.push(tab_id);
            }
            let replace = latest
                .get(&tab_id)
                .is_none_or(|(prev_idx, _, _)| nav_index >= *prev_idx);
            if replace {
                latest.insert(tab_id, (nav_index, title, url_str.to_owned()));
            }
        }
    }
    for tab_id in order {
        if let Some((_, title, url)) = latest.get(&tab_id) {
            add(out, title, url);
        }
    }
}

fn extract_chromium_tabs(profile: &Path, out: &mut Vec<Bookmark>) {
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let sessions = profile.join("Sessions");
    if let Ok(entries) = fs::read_dir(&sessions) {
        for e in entries.flatten() {
            let name = e.file_name();
            let s = name.to_string_lossy();
            if (s.starts_with("Tabs_") || s.starts_with("Session_"))
                && let Ok(m) = e.metadata()
                && m.is_file()
                && m.len() <= LIMIT as u64
            {
                let stamp = m.modified().unwrap_or(UNIX_EPOCH);
                candidates.push((stamp, e.path()));
            }
        }
    }
    candidates.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    // Prefer the most recent Tabs_* and Session_* file (avoiding stale older snapshots).
    let mut picked_tabs = false;
    let mut picked_session = false;
    for (_, path) in candidates {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with("Tabs_") && !picked_tabs {
            if let Ok(bytes) = fs::read(&path) {
                parse_snss_tabs(&bytes, out);
                picked_tabs = true;
            }
        } else if name.starts_with("Session_") && !picked_session {
            if let Ok(bytes) = fs::read(&path) {
                parse_snss_tabs(&bytes, out);
                picked_session = true;
            }
        }
        if picked_tabs && picked_session {
            break;
        }
    }
    if out.is_empty() {
        for legacy in ["Current Tabs", "Last Tabs", "Current Session", "Last Session"] {
            let p = profile.join(legacy);
            if p.is_file()
                && let Ok(meta) = fs::metadata(&p)
                && meta.len() <= LIMIT as u64
                && let Ok(bytes) = fs::read(&p)
            {
                parse_snss_tabs(&bytes, out);
                if !out.is_empty() {
                    break;
                }
            }
        }
    }
}

// --- Netscape cookies.txt parser ---
fn parse_netscape_cookies(text: &str, out: &mut Vec<ImportedCookie>) -> bool {
    let now = now_unix_secs();
    let now_us = (now * 1_000_000.0) as i64;
    let mut matched = false;
    for raw_line in text.lines() {
        let raw = raw_line.trim_end_matches(['\r', '\n']);
        let leading = raw.trim_start();
        if leading.is_empty() {
            continue;
        }
        let (is_httponly, line) = if let Some(rest) = leading.strip_prefix("#HttpOnly_") {
            (true, rest)
        } else if leading.starts_with('#') {
            if leading.to_ascii_lowercase().contains("netscape http cookie") {
                matched = true;
            }
            continue;
        } else {
            (false, leading)
        };
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 7 {
            continue;
        }
        let raw_host = cols[0].trim();
        let include_sub = cols[1].trim().eq_ignore_ascii_case("TRUE");
        let path = cols[2].trim();
        let secure_flag = cols[3].trim();
        let exp_str = cols[4].trim();
        let name = cols[5].trim();
        let value = cols[6];
        if raw_host.is_empty()
            || name.is_empty()
            || !matches!(
                secure_flag.to_ascii_uppercase().as_str(),
                "TRUE" | "FALSE"
            )
        {
            continue;
        }
        let Ok(exp_num) = exp_str.parse::<i64>() else {
            continue;
        };
        matched = true;
        let expires_unix = if exp_num <= 0 {
            None
        } else {
            let secs = if exp_num >= 100_000_000_000 {
                exp_num as f64 / 1000.0
            } else {
                exp_num as f64
            };
            if secs < now {
                continue;
            }
            Some(secs)
        };
        let is_secure = secure_flag.eq_ignore_ascii_case("TRUE")
            || name.starts_with("__Secure-")
            || name.starts_with("__Host-");
        let mut host = raw_host.to_owned();
        if name.starts_with("__Host-") || !include_sub {
            host = host.trim_start_matches('.').to_owned();
        } else if include_sub && !host.starts_with('.') {
            host.insert(0, '.');
        }
        let same_site = if is_secure
            && (name.starts_with("__Secure-3P") || name.starts_with("__Host-3P"))
        {
            0
        } else {
            1
        };
        out.push(ImportedCookie {
            host,
            name: name.to_owned(),
            value: value.to_owned(),
            path: if name.starts_with("__Host-") {
                "/".into()
            } else if path.starts_with('/') {
                path.to_owned()
            } else {
                format!("/{path}")
            },
            expires_unix,
            is_secure,
            is_httponly,
            same_site,
            updated_us: now_us,
        });
    }
    matched
}

pub fn parse_cookie_text(text: &str) -> Vec<ImportedCookie> {
    let clean = text.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Ok(v) = serde_json::from_str::<Value>(clean)
        && try_parse_json_cookies(&v, &mut out)
    {
        return out;
    }
    parse_netscape_cookies(clean, &mut out);
    out
}

fn extract_profile_dir(
    path: &Path,
    display: &str,
    master_password: &str,
    out: &mut PendingImport,
) {
    let mut locked = Vec::new();
    for item in ["Bookmarks", "History", "places.sqlite"] {
        let p = path.join(item);
        if p.is_file() && extract_links_file(&p, &mut out.library).is_err() {
            locked.push(item);
        }
    }
    for item in SESSION_FILES {
        let p = path.join(item);
        if p.is_file() {
            if extract_links_file(&p, &mut out.library).is_ok() {
                break;
            } else {
                locked.push(item);
            }
        }
    }
    if out.library.tabs.is_empty() {
        extract_chromium_tabs(path, Arc::make_mut(&mut out.library.tabs));
    }
    if path.join("favicons.sqlite").is_file() || path.join("Favicons").is_file() {
        out.icon_sources.push(path.to_path_buf());
    }

    // Windows-protected Chromium profiles still provide ordinary browsing
    // data. Leave protected cookie and login stores unopened.
    if !path.join("places.sqlite").is_file() && crate::detection::is_app_bound_chromium(path) {
        if !locked.is_empty() {
            out.notes.push(format!("{display} could not read {}.", locked.join(", ")));
        }
        out.notes.push(format!("{display} skipped Windows-protected cookies and logins."));
        return;
    }

    // Cookies: Gecko cookies.sqlite or Chromium Network/Cookies or Cookies
    let ff_cookies = path.join("cookies.sqlite");
    if ff_cookies.is_file() && extract_firefox_cookies(&ff_cookies, &mut out.cookies).is_err() {
        locked.push("Cookies");
    }
    for rel in ["Network/Cookies", "Cookies"] {
        let cr_cookies = path.join(rel);
        if cr_cookies.is_file() {
            match extract_chromium_cookies(&cr_cookies, path, &mut out.cookies) {
                Ok(ab) if ab > 0 => {
                    out.app_bound_cookies += ab;
                    out.notes.push(format!(
                        "{display}: {ab} cookies use Windows App-Bound Encryption."
                    ));
                }
                Ok(_) => {}
                Err(_) => locked.push("Cookies"),
            }
            break;
        }
    }

    // Logins: Gecko logins.json + key4.db or Chromium Login Data / Login Data For Account
    match extract_firefox_logins(path, master_password) {
        FirefoxLoginsResult::Found(entries) => out.logins.extend(entries),
        FirefoxLoginsResult::NeedsPassword => {
            out.needs_password = true;
            out.notes.push(format!(
                "{display}: Logins protected by a Primary Password."
            ));
        }
        FirefoxLoginsResult::Failed(msg) => out.notes.push(format!("{display}: {msg}")),
        FirefoxLoginsResult::Missing => {}
    }
    for rel in ["Login Data", "Login Data For Account"] {
        let cr_logins = path.join(rel);
        if cr_logins.is_file() {
            match extract_chromium_logins(&cr_logins, path, &mut out.logins) {
                Ok(ab) if ab > 0 => {
                    out.app_bound_logins += ab;
                    out.notes.push(format!(
                        "{display}: {ab} saved logins use App-Bound Encryption (import via password CSV)."
                    ));
                }
                Ok(_) => {}
                Err(_) => locked.push(rel),
            }
        }
    }

    if !locked.is_empty() {
        out.notes.push(format!(
            "{display}: Could not read {} (close the browser first for a full snapshot).",
            locked.join(", ")
        ));
    }
}

fn extract_links_file(path: &Path, out: &mut Library) -> Result<()> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if name == "places.sqlite" || name == "history" {
        return sqlite_links(path, out, name == "places.sqlite");
    }
    if fs::metadata(path)?.len() > LIMIT as u64 {
        return Err("Export exceeds 64 MB.".into());
    }
    let data = fs::read(path)?;
    if data.starts_with(b"mozLz40\0") && data.len() >= 12 {
        let n = u32::from_le_bytes(data[8..12].try_into()?) as usize;
        if n > LIMIT {
            return Err("Session exceeds the 64 MB import limit.".into());
        }
        let bytes =
            lz4_flex::block::decompress(&data[12..], n).map_err(|_| "Invalid Firefox backup.")?;
        return read_json(&bytes, out);
    }
    if data.starts_with(b"SNSS") {
        parse_snss_tabs(&data, Arc::make_mut(&mut out.tabs));
        return Ok(());
    }
    let text = std::str::from_utf8(&data)?.trim_start_matches('\u{feff}');
    if name.ends_with(".html") || name.ends_with(".htm") {
        out.marks.extend(html(text))
    } else if name.ends_with(".txt") {
        for line in text.lines() {
            let (link, title) = line.split_once(" | ").unwrap_or((line, ""));
            add(Arc::make_mut(&mut out.tabs), title, link)
        }
    } else if name.ends_with(".csv") {
        let mut reader = csv::Reader::from_reader(text.as_bytes());
        let headers: Vec<_> = reader
            .headers()?
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .collect();
        if headers
            .iter()
            .any(|h| h.contains("password") || h == "username")
        {
            return Err("Choose a history export without account data.".into());
        }
        let u = headers
            .iter()
            .position(|h| h == "url")
            .ok_or("History CSV needs a URL column.")?;
        let t = headers.iter().position(|h| h == "title");
        for row in reader.records() {
            let r = row?;
            add(
                Arc::make_mut(&mut out.history),
                t.and_then(|i| r.get(i)).unwrap_or(""),
                r.get(u).unwrap_or(""),
            )
        }
    } else if name == "bookmarks" || name.ends_with(".json") {
        read_json(text.as_bytes(), out)?
    } else {
        return Err("Unrecognized browser export.".into());
    }
    Ok(())
}

fn extract_single_file(path: &Path, master_password: &str, out: &mut PendingImport) -> Result<()> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if name == "cookies.sqlite" {
        return extract_firefox_cookies(path, &mut out.cookies);
    }
    if name == "cookies" {
        let hint = path.parent().unwrap_or(path);
        let ab = extract_chromium_cookies(path, hint, &mut out.cookies)?;
        if ab > 0 {
            out.app_bound_cookies += ab;
            out.notes
                .push(format!("{ab} cookies use Windows App-Bound Encryption."));
        }
        return Ok(());
    }
    if name == "login data" || name == "login data for account" {
        let hint = path.parent().unwrap_or(path);
        let ab = extract_chromium_logins(path, hint, &mut out.logins)?;
        if ab > 0 {
            out.app_bound_logins += ab;
            out.notes.push(format!(
                "{ab} saved logins use App-Bound Encryption (import via password CSV)."
            ));
        }
        return Ok(());
    }
    if name == "logins.json"
        && let Some(parent) = path.parent()
    {
        match extract_firefox_logins(parent, master_password) {
            FirefoxLoginsResult::Found(entries) => {
                out.logins.extend(entries);
                return Ok(());
            }
            FirefoxLoginsResult::NeedsPassword => {
                out.needs_password = true;
                out.notes
                    .push("Logins protected by a Primary Password.".into());
                return Ok(());
            }
            FirefoxLoginsResult::Failed(e) => return Err(e.into()),
            FirefoxLoginsResult::Missing => {
                return Err("Select the profile folder containing both logins.json and key4.db.".into());
            }
        }
    }
    if name == "places.sqlite" || name == "history" {
        return sqlite_links(path, &mut out.library, name == "places.sqlite");
    }
    if fs::metadata(path)?.len() > LIMIT as u64 {
        return Err("Export exceeds 64 MB.".into());
    }
    let data = fs::read(path)?;
    if data.starts_with(b"mozLz40\0") || data.starts_with(b"SNSS") {
        return extract_links_file(path, &mut out.library);
    }
    let text = std::str::from_utf8(&data)?.trim_start_matches('\u{feff}');
    if name.ends_with(".csv") {
        if let Ok((entries, _)) = logins::parse_csv_bytes(&data) {
            out.logins.extend(entries);
            return Ok(());
        }
        return extract_links_file(path, &mut out.library);
    }
    if name.ends_with(".txt") {
        if parse_netscape_cookies(text, &mut out.cookies) {
            return Ok(());
        }
        return extract_links_file(path, &mut out.library);
    }
    if name.ends_with(".json") {
        if let Ok(v) = serde_json::from_slice::<Value>(text.as_bytes())
            && try_parse_json_cookies(&v, &mut out.cookies)
        {
            return Ok(());
        }
        return read_json(text.as_bytes(), &mut out.library);
    }
    extract_links_file(path, &mut out.library)
}

pub const PENDING_COOKIES: &str = "pending-cookies.bin";

fn read_pending_cookies(path: &Path) -> Vec<ImportedCookie> {
    let Ok(enc) = fs::read(path) else {
        return Vec::new();
    };
    let Ok(plain) = protected_data::protect(&enc, false) else {
        return Vec::new();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

/// Queue DPAPI-encrypted cookies for replay into SavedProfile on the next launch when the
/// user imports cookies while still running in a temporary session.
pub fn save_pending_cookies(path: &Path, cookies: &[ImportedCookie]) -> Result<()> {
    if cookies.is_empty() {
        return Ok(());
    }
    let mut merged = read_pending_cookies(path);
    merged.extend_from_slice(cookies);
    let mut best: HashMap<(String, String, String), usize> = HashMap::new();
    let mut kept: Vec<ImportedCookie> = Vec::with_capacity(merged.len());
    for c in merged {
        let key = (c.host.to_ascii_lowercase(), c.name.clone(), c.path.clone());
        if let Some(&idx) = best.get(&key) {
            if c.updated_us >= kept[idx].updated_us {
                kept[idx] = c;
            }
        } else {
            best.insert(key, kept.len());
            kept.push(c);
        }
    }
    let plain = Zeroizing::new(serde_json::to_vec(&kept)?);
    let sealed = protected_data::protect(&plain, true)?;
    let dir = path.parent().ok_or("Invalid pending cookies path.")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    use std::io::Write;
    tmp.write_all(&sealed)?;
    tmp.flush()?;
    tmp.persist(path)?;
    Ok(())
}

/// Read and remove any queued cookies once Naut is running inside the persistent SavedProfile.
pub fn take_pending_cookies(path: &Path) -> Vec<ImportedCookie> {
    if !path.is_file() {
        return Vec::new();
    }
    let list = read_pending_cookies(path);
    let _ = fs::remove_file(path);
    list
}

/// Inject imported cookies live into WebView2's CookieManager so sites stay signed in immediately.
pub fn inject_cookies(page: &WebView, cookies: &[ImportedCookie]) -> Result<(usize, usize)> {
    let core = page.webview();
    unsafe {
        if let Ok(v3) = core.cast::<ICoreWebView2_3>() {
            let _ = v3.Resume();
        }
        let manager = core.cast::<ICoreWebView2_2>()?.CookieManager()?;
        let mut applied = 0usize;
        let mut failed = 0usize;
        for c in cookies {
            if c.host.is_empty()
                || c.name.is_empty()
                || c.host.contains('\0')
                || c.name.contains('\0')
                || c.value.contains('\0')
                || c.path.contains('\0')
            {
                failed += 1;
                continue;
            }
            let is_host_prefix = c.name.starts_with("__Host-");
            let is_secure = c.is_secure || is_host_prefix || c.name.starts_with("__Secure-");
            let host = if is_host_prefix {
                c.host.trim().trim_start_matches('.')
            } else {
                c.host.trim()
            };
            if host.is_empty() {
                failed += 1;
                continue;
            }
            let path = if is_host_prefix {
                "/"
            } else if c.path.starts_with('/') {
                c.path.as_str()
            } else {
                "/"
            };
            let created = manager.CreateCookie(
                &HSTRING::from(&c.name),
                &HSTRING::from(&c.value),
                &HSTRING::from(host),
                &HSTRING::from(path),
            );
            let Ok(cookie) = created else {
                failed += 1;
                continue;
            };
            if let Some(exp) = c.expires_unix
                && exp.is_finite()
                && exp > 0.0
            {
                let _ = cookie.SetExpires(exp.min(253_402_300_799.0));
            }
            let _ = cookie.SetIsHttpOnly(c.is_httponly);
            let _ = cookie.SetIsSecure(is_secure);
            let ss = match c.same_site {
                0 if is_secure => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
                2 => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
                _ => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
            };
            let _ = cookie.SetSameSite(ss);
            if manager.AddOrUpdateCookie(&cookie).is_ok() {
                applied += 1;
            } else {
                failed += 1;
            }
        }
        Ok((applied, failed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Cryptography::BCryptEncrypt;

    fn bcrypt_cbc_encrypt_for_test(alg_id: PCWSTR, key: &[u8], iv: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let block = iv.len();
        let pad = block - (plaintext.len() % block);
        let mut padded = plaintext.to_vec();
        padded.resize(plaintext.len() + pad, pad as u8);
        let mut guard = BcryptCleanup {
            alg: BCRYPT_ALG_HANDLE::default(),
            key: BCRYPT_KEY_HANDLE::default(),
        };
        unsafe {
            BCryptOpenAlgorithmProvider(
                &mut guard.alg,
                alg_id,
                None,
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
            .ok()
            .unwrap();
            let mode: Vec<u8> = BCRYPT_CHAIN_MODE_CBC
                .as_wide()
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .chain([0u8, 0u8])
                .collect();
            BCryptSetProperty(BCRYPT_HANDLE(guard.alg.0), BCRYPT_CHAINING_MODE, &mode, 0)
                .ok()
                .unwrap();
            BCryptGenerateSymmetricKey(guard.alg, &mut guard.key, None, key, 0)
                .ok()
                .unwrap();
            let mut iv_buf = iv.to_vec();
            let mut out = vec![0u8; padded.len()];
            let mut written = 0u32;
            BCryptEncrypt(
                guard.key,
                Some(&padded),
                None,
                Some(&mut iv_buf),
                Some(&mut out),
                &mut written,
                BCRYPT_FLAGS(0),
            )
            .ok()
            .unwrap();
            out.truncate(written as usize);
            out
        }
    }

    fn der_wrap(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![tag];
        if body.len() < 0x80 {
            v.push(body.len() as u8);
        } else if body.len() <= 0xff {
            v.push(0x81);
            v.push(body.len() as u8);
        } else {
            v.push(0x82);
            v.push((body.len() >> 8) as u8);
            v.push((body.len() & 0xff) as u8);
        }
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn folder_import() {
        let m = html(
            "<DL><H3>Work</H3><DL><H3>Dev</H3><DL><A HREF='https://a.org'>Dev</A></DL></DL><A HREF='https://b.org'>Top</A></DL>",
        );
        assert_eq!(m[0].folder, ["Work", "Dev"]);
        assert!(m[1].folder.is_empty());
        let mut lib = Library::default();
        read_json(
            br#"{"roots":{"bookmark_bar":{"name":"Toolbar","children":[{"name":"Dev","children":[{"url":"https://example.com"}]}]}}}"#,
            &mut lib,
        )
        .unwrap();
        assert_eq!(lib.marks[0].folder, ["Toolbar", "Dev"]);
    }

    #[test]
    fn exported_links() {
        let mut lib = Library {
            marks: html(
                r#"<A HREF="https://example.com">a &amp; b</A><a href='https://example.com/'>duplicate</a><a href='javascript:x'>bad</a>"#,
            ),
            ..Default::default()
        };
        lib.unique(&Library::default());
        assert_eq!(lib.counts(), [1, 0, 0]);
        assert_eq!(lib.marks[0].title, "a & b")
    }

    #[test]
    fn stack_multiple_browsers_and_cookies() {
        let root = tempfile::tempdir().unwrap();
        let logins_store = root.path().join(logins::NAME);

        // Browser 1: Chromium profile with Bookmarks, History, v10 v24 Cookies, and Login Data
        let cr_root = root.path().join("Chrome");
        let cr_prof = cr_root.join("Default");
        fs::create_dir_all(cr_prof.join("Network")).unwrap();
        let master_key = [0x42u8; 32];
        let sealed_key = protected_data::protect(&master_key, true).unwrap();
        let mut ls_blob = b"DPAPI".to_vec();
        ls_blob.extend_from_slice(&sealed_key);
        fs::write(
            cr_root.join("Local State"),
            serde_json::json!({"os_crypt": {"encrypted_key": BASE64_STANDARD.encode(&ls_blob)}})
                .to_string(),
        )
        .unwrap();
        fs::write(
            cr_prof.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"children":[{"url":"https://example.org","name":"Test"}]}}}"#,
        )
        .unwrap();
        let hdb = Connection::open(cr_prof.join("History")).unwrap();
        hdb.execute_batch(
            "CREATE TABLE urls(title,url,last_visit_time);INSERT INTO urls VALUES('Site','https://example.com',13);",
        )
        .unwrap();
        drop(hdb);

        let nonce = [7u8; 12];
        let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, &master_key).unwrap();
        let aead_key = aead::LessSafeKey::new(unbound);
        let mut cookie_pt = digest::digest(&digest::SHA256, b".example.org")
            .as_ref()
            .to_vec();
        cookie_pt.extend_from_slice(b"session-from-chrome");
        aead_key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut cookie_pt,
            )
            .unwrap();
        let mut enc_cookie = b"v10".to_vec();
        enc_cookie.extend_from_slice(&nonce);
        enc_cookie.extend_from_slice(&cookie_pt);
        let future_wk = ((now_unix_secs() as i64) + 86400) * 1_000_000 + WEBKIT_EPOCH_DIFF_US;
        let cdb = Connection::open(cr_prof.join("Network/Cookies")).unwrap();
        cdb.execute_batch("CREATE TABLE meta(key TEXT, value TEXT); INSERT INTO meta VALUES('version','24'); CREATE TABLE cookies(host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER, last_update_utc INTEGER);").unwrap();
        cdb.execute(
            "INSERT INTO cookies VALUES('.example.org','sid','',?,'/',?,1,1,1,?)",
            rusqlite::params![enc_cookie, future_wk, future_wk],
        )
        .unwrap();
        drop(cdb);

        let mut pass_pt = b"chrome-pass!".to_vec();
        let unbound2 = aead::UnboundKey::new(&aead::AES_256_GCM, &master_key).unwrap();
        let aead_key2 = aead::LessSafeKey::new(unbound2);
        aead_key2
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut pass_pt,
            )
            .unwrap();
        let mut enc_pass = b"v10".to_vec();
        enc_pass.extend_from_slice(&nonce);
        enc_pass.extend_from_slice(&pass_pt);
        let ldb = Connection::open(cr_prof.join("Login Data")).unwrap();
        ldb.execute_batch("CREATE TABLE logins(origin_url TEXT, action_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER);").unwrap();
        ldb.execute(
            "INSERT INTO logins VALUES('https://example.org/login','','alice',?,0)",
            rusqlite::params![enc_pass],
        )
        .unwrap();
        drop(ldb);

        // Browser 2: Firefox profile with places.sqlite, cookies.sqlite, key4.db + logins.json
        let ff_prof = root.path().join("LibreWolf");
        fs::create_dir_all(&ff_prof).unwrap();
        let pdb = Connection::open(ff_prof.join("places.sqlite")).unwrap();
        pdb.execute_batch("CREATE TABLE moz_places(id,title,url,last_visit_date);CREATE TABLE moz_bookmarks(fk,title,type,dateAdded,id,parent,position);INSERT INTO moz_places VALUES(1,'Site','https://ff.example',1); INSERT INTO moz_bookmarks VALUES(1,'FF Mark',1,2,2,1,0); INSERT INTO moz_bookmarks VALUES(NULL,'Folder',2,1,1,0,0);").unwrap();
        drop(pdb);

        let fcdb = Connection::open(ff_prof.join("cookies.sqlite")).unwrap();
        let future_sec = (now_unix_secs() as i64) + 7200;
        fcdb.execute_batch("CREATE TABLE moz_cookies(originAttributes TEXT, name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER, updateTime INTEGER);").unwrap();
        fcdb.execute(
            "INSERT INTO moz_cookies VALUES('','ff_tok','ff-val','.ff.example','/',?,1,1,1,100)",
            rusqlite::params![future_sec],
        )
        .unwrap();
        drop(fcdb);

        // Synthesize PBES2 AES-256-CBC key4.db + 3DES-CBC logins.json
        let global_salt = [0x11u8; 20];
        let entry_salt = [0x22u8; 32];
        let iv_14 = [0x33u8; 14];
        let mut iv_16 = vec![0x04, 0x0e];
        iv_16.extend_from_slice(&iv_14);
        let hp = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &global_salt);
        let mut aes_key = [0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            NonZeroU32::new(10).unwrap(),
            &entry_salt,
            hp.as_ref(),
            &mut aes_key,
        );
        let build_pbes2 = |pt: &[u8]| {
            let ct = bcrypt_cbc_encrypt_for_test(BCRYPT_AES_ALGORITHM, &aes_key, &iv_16, pt);
            let kdf_params = der_wrap(
                0x30,
                &[
                    der_wrap(0x04, &entry_salt),
                    der_wrap(0x02, &[10]),
                    der_wrap(0x02, &[32]),
                ]
                .concat(),
            );
            let kdf_seq = der_wrap(0x30, &[der_wrap(0x06, &[1, 2, 3]), kdf_params].concat());
            let enc_seq = der_wrap(
                0x30,
                &[der_wrap(0x06, &[4, 5, 6]), der_wrap(0x04, &iv_14)].concat(),
            );
            let pbes2_params = der_wrap(0x30, &[kdf_seq, enc_seq].concat());
            let algo = der_wrap(0x30, &[der_wrap(0x06, OID_PBES2), pbes2_params].concat());
            der_wrap(0x30, &[algo, der_wrap(0x04, &ct)].concat())
        };
        let item2 = build_pbes2(b"password-check");
        let sdr_key = [0x55u8; 24];
        let a11 = build_pbes2(&sdr_key);
        let kdb = Connection::open(ff_prof.join("key4.db")).unwrap();
        kdb.execute_batch("CREATE TABLE metadata(id TEXT, item1 BLOB, item2 BLOB); CREATE TABLE nssPrivate(a11 BLOB, a102 BLOB);").unwrap();
        kdb.execute(
            "INSERT INTO metadata VALUES('password', ?, ?)",
            rusqlite::params![&global_salt[..], item2],
        )
        .unwrap();
        let cka: [u8; 16] = [0xf8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        kdb.execute(
            "INSERT INTO nssPrivate VALUES(?, ?)",
            rusqlite::params![a11, &cka[..]],
        )
        .unwrap();
        drop(kdb);

        let build_sdr = |text: &str| {
            let iv8 = [0x66u8; 8];
            let ct = bcrypt_cbc_encrypt_for_test(BCRYPT_3DES_ALGORITHM, &sdr_key, &iv8, text.as_bytes());
            let algo = der_wrap(0x30, &[der_wrap(0x06, &[1, 2]), der_wrap(0x04, &iv8)].concat());
            let sdr = der_wrap(
                0x30,
                &[der_wrap(0x04, &cka), algo, der_wrap(0x04, &ct)].concat(),
            );
            BASE64_STANDARD.encode(sdr)
        };
        fs::write(
            ff_prof.join("logins.json"),
            serde_json::json!({"logins": [{"hostname": "https://ff.example", "encryptedUsername": build_sdr("bob"), "encryptedPassword": build_sdr("ff-secret!")}]})
                .to_string(),
        )
        .unwrap();

        // Stack BOTH browsers into one PendingImport!
        let mut pending = PendingImport::default();
        pending
            .stage(Some("Chrome"), &cr_prof, &Library::default(), &logins_store, "")
            .unwrap();
        pending
            .stage(Some("LibreWolf"), &ff_prof, &Library::default(), &logins_store, "")
            .unwrap();

        assert_eq!(pending.counts(), [2, 2, 0, 2, 2]);
        assert!(pending.cookies.iter().any(|c| c.name == "sid" && c.value == "session-from-chrome"));
        assert!(pending.cookies.iter().any(|c| c.name == "ff_tok" && c.value == "ff-val"));
        assert!(pending.logins.iter().any(|l| l.site == "https://example.org" && l.password == "chrome-pass!"));
        assert!(pending.logins.iter().any(|l| l.site == "https://ff.example" && l.password == "ff-secret!"));
    }

    #[test]
    fn netscape_json_cookies_and_password_csv_routing() {
        let root = tempfile::tempdir().unwrap();
        let logins_store = root.path().join(logins::NAME);
        let future = (now_unix_secs() as i64) + 3600;

        let ns = root.path().join("cookies.txt");
        fs::write(
            &ns,
            format!("# Netscape HTTP Cookie File\n#HttpOnly_.site.invalid\tTRUE\t/\tTRUE\t{future}\tsess\tabc123\n"),
        )
        .unwrap();
        let csv_p = root.path().join("creds.csv");
        fs::write(
            &csv_p,
            "name,url,username,password\nExample,https://example.invalid,u,p",
        )
        .unwrap();

        let mut pending = PendingImport::default();
        pending
            .stage(None, &ns, &Library::default(), &logins_store, "")
            .unwrap();
        pending
            .stage(None, &csv_p, &Library::default(), &logins_store, "")
            .unwrap();
        // Password CSV must go ONLY to logins, NEVER into bookmarks/history/tabs!
        assert_eq!(pending.counts(), [0, 0, 0, 1, 1]);
        assert!(pending.cookies[0].is_httponly && pending.cookies[0].value == "abc123");
        assert_eq!(pending.logins[0].username, "u");
    }

    #[test]
    fn chromium_snss_tabs_extraction() {
        let url = b"https://example.org/docs";
        let title_u16: Vec<u16> = "Example Docs".encode_utf16().collect();
        let mut payload = Vec::new();
        payload.extend_from_slice(&0u32.to_le_bytes()); // pickle size
        payload.extend_from_slice(&7i32.to_le_bytes()); // tab_id
        payload.extend_from_slice(&2i32.to_le_bytes()); // nav_index
        payload.extend_from_slice(&(url.len() as u32).to_le_bytes());
        payload.extend_from_slice(url);
        while !payload.len().is_multiple_of(4) {
            payload.push(0);
        }
        payload.extend_from_slice(&(title_u16.len() as u32).to_le_bytes());
        for u in title_u16 {
            payload.extend_from_slice(&u.to_le_bytes());
        }
        let mut snss = b"SNSS".to_vec();
        snss.extend_from_slice(&3u32.to_le_bytes());
        let rec_size = (payload.len() + 1) as u16;
        snss.extend_from_slice(&rec_size.to_le_bytes());
        snss.push(6); // kCommandUpdateTabNavigation
        snss.extend_from_slice(&payload);

        let mut tabs = Vec::new();
        parse_snss_tabs(&snss, &mut tabs);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].url, "https://example.org/docs");
        assert_eq!(tabs[0].title, "Example Docs");
    }

    #[test]
    fn paste_cookie_text_and_pending_dpapi_roundtrip() {
        let future = (now_unix_secs() as i64) + 7200;
        let ns = format!(
            "# Netscape HTTP Cookie File\n#HttpOnly_youtube.com\tTRUE\t/\tTRUE\t{future}\t__Secure-3PSID\ttok1\n.accounts.google.com\tFALSE\t/login\tTRUE\t{future}\t__Host-1PLSID\ttok2\n"
        );
        let parsed = parse_cookie_text(&ns);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].host, ".youtube.com");
        assert_eq!(parsed[0].same_site, 0);
        assert_eq!(parsed[1].host, "accounts.google.com");
        assert_eq!(parsed[1].path, "/");
        assert!(parsed[1].is_secure);

        let json_txt = serde_json::json!([
            {"domain": ".youtube.com", "hostOnly": false, "name": "LOGIN_INFO", "value": "abc", "path": "/", "secure": true, "httpOnly": true, "sameSite": "no_restriction", "expirationDate": future},
            {"domain": ".accounts.google.com", "hostOnly": true, "name": "__Host-GAPS", "value": "xyz", "path": "/", "secure": true, "httpOnly": true}
        ])
        .to_string();
        let jparsed = parse_cookie_text(&json_txt);
        assert_eq!(jparsed.len(), 2);
        assert_eq!(jparsed[0].host, ".youtube.com");
        assert_eq!(jparsed[0].same_site, 0);
        assert_eq!(jparsed[1].host, "accounts.google.com");

        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join(PENDING_COOKIES);
        save_pending_cookies(&store, &parsed).unwrap();
        save_pending_cookies(&store, &jparsed).unwrap();
        let loaded = take_pending_cookies(&store);
        assert_eq!(loaded.len(), 4);
        assert!(!store.exists());
    }
}
