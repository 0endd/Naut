use crate::folders::Folder;
// Local imports keep folder names, page titles and HTTP(S) links.
use super::{Bookmark, Result, privacy::is_web};
use html5ever::tokenizer::*;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, collections::HashSet, fs, path::Path};
use url::Url;

pub const SESSION_FILES: [&str; 3] = [
    "sessionstore.jsonlz4",
    "sessionstore-backups/recovery.jsonlz4",
    "sessionstore-backups/previous.jsonlz4",
];
const LIMIT: usize = 64 * 1024 * 1024;
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub folders: Vec<Folder>,
    pub marks: Vec<Bookmark>,
    pub history: Vec<Bookmark>,
    pub tabs: Vec<Bookmark>,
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
            self.history.extend_from_slice(&other.history)
        }
        if which[2] {
            self.tabs.extend_from_slice(&other.tabs)
        }
    }
    pub fn unique(&mut self, old: &Self) {
        for (new, existing) in [
            (&mut self.marks, &old.marks),
            (&mut self.history, &old.history),
            (&mut self.tabs, &old.tabs),
        ] {
            let mut seen: HashSet<_> = existing
                .iter()
                .map(|m| (m.url.clone(), m.folder.clone()))
                .collect();
            new.retain(|m| seen.insert((m.url.clone(), m.folder.clone())));
        }
    }
}
fn add(list: &mut Vec<Bookmark>, title: &str, link: &str) {
    let link = link.trim();
    if link.len() > 8192 || !is_web(link) {
        return;
    }
    let url = Url::parse(link).unwrap().to_string();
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
            json_link(&mut out.history, row)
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
                    json_link(&mut out.tabs, entry)
                }
            } else {
                json_link(&mut out.tabs, tab)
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
fn sqlite(path: &Path, out: &mut Library, firefox: bool) -> Result<()> {
    let db = readonly(path)?;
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
        let mut folders = std::collections::HashMap::new();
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
        let mut q=db.prepare("SELECT coalesce(b.title,p.title),p.url,b.parent FROM moz_bookmarks b JOIN moz_places p ON b.fk=p.id WHERE b.type=1 ORDER BY b.parent,b.position")?;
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
            &mut out.history,
        )?;
    } else {
        read(
            "SELECT title,url FROM urls WHERE last_visit_time>0 ORDER BY last_visit_time DESC LIMIT 100000",
            &mut out.history,
        )?;
    }
    Ok(())
}
fn file(path: &Path, out: &mut Library) -> Result<()> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if name == "places.sqlite" || name == "history" {
        return sqlite(path, out, name == "places.sqlite");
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
    let text = std::str::from_utf8(&data)?.trim_start_matches('\u{feff}');
    if name.ends_with(".html") || name.ends_with(".htm") {
        out.marks.extend(html(text))
    } else if name.ends_with(".txt") {
        for line in text.lines() {
            let (link, title) = line.split_once(" | ").unwrap_or((line, ""));
            add(&mut out.tabs, title, link)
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
                &mut out.history,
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
pub fn preview(path: &Path, existing: &Library) -> Result<(Library, String)> {
    let mut out = Library::default();
    let mut warnings = vec![];
    if path.is_dir() {
        for item in ["Bookmarks", "History", "places.sqlite"] {
            let p = path.join(item);
            if p.is_file() && file(&p, &mut out).is_err() {
                warnings.push(item)
            }
        }
        for item in SESSION_FILES {
            let p = path.join(item);
            if p.is_file() {
                if file(&p, &mut out).is_ok() {
                    break;
                } else {
                    warnings.push(item)
                }
            }
        }
    } else {
        file(path, &mut out)?
    }
    let raw = out.counts();
    out.unique(existing);
    let label = if raw == [0, 0, 0] {
        "No supported links found. Select a profile folder or export."
    } else if out.counts() == [0, 0, 0] {
        "All links are already in your library."
    } else {
        "Choose the new links to keep."
    };
    let message = if warnings.is_empty() {
        label.to_owned()
    } else {
        format!(
            "{label} Could not read {}. Try closing the source browser.",
            warnings.join(", ")
        )
    };
    Ok((out, message))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_import() {
        let m = html(
            "<DL><H3>Work</H3><DL><H3>Dev</H3><DL><A HREF='https://a.org'>Dev</A></DL></DL><A HREF='https://b.org'>Top</A></DL>",
        );
        assert_eq!(m[0].folder, ["Work", "Dev"]);
        assert!(m[1].folder.is_empty());
        let mut lib = Library::default();
        read_json(br#"{"roots":{"bookmark_bar":{"name":"Toolbar","children":[{"name":"Dev","children":[{"url":"https://example.com"}]}]}}}"#,&mut lib).unwrap();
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
    fn profiles() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("Bookmarks"),r#"{"roots":{"bookmark_bar":{"children":[{"url":"https://example.org","name":"Test"}]}}}"#).unwrap();
        let db = Connection::open(root.path().join("History")).unwrap();
        db.execute_batch("CREATE TABLE urls(title,url,last_visit_time);INSERT INTO urls VALUES('Site','https://example.com',13);").unwrap();
        drop(db);
        let (l, _) = preview(root.path(), &Library::default()).unwrap();
        assert_eq!(l.counts(), [1, 1, 0]);
        let (dup, _) = preview(root.path(), &l).unwrap();
        assert_eq!(dup.counts(), [0, 0, 0]);
    }
    #[test]
    fn firefox() {
        let root = tempfile::tempdir().unwrap();
        let db = Connection::open(root.path().join("places.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE moz_places(id,title,url,last_visit_date);CREATE TABLE moz_bookmarks(fk,title,type,dateAdded,id,parent,position);INSERT INTO moz_places VALUES(1,'Site','https://example.org',1); INSERT INTO moz_bookmarks VALUES(1,'Example',1,2,2,1,0); INSERT INTO moz_bookmarks VALUES(NULL,'Folder',2,1,1,0,0);").unwrap();
        drop(db);
        let (mut l, _) = preview(root.path(), &Library::default()).unwrap();
        read_json(br#"{"windows":[{"tabs":[{"index":1,"entries":[{"url":"https://example.com"},{"url":"https://wrong.example"}]}]}]}"#,&mut l).unwrap();
        assert_eq!(l.counts(), [1, 1, 1]);
        assert_eq!(l.tabs[0].url, "https://example.com/");
        assert_eq!(l.marks[0].folder, ["Folder"]);
    }
    #[test]
    fn reject_credentials() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join("creds.csv");
        fs::write(
            &p,
            "name,url,username,password\nExample,https://example.com,u,p",
        )
        .unwrap();
        assert!(preview(&p, &Library::default()).is_err())
    }
}
