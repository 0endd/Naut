//! Local DPAPI-protected login storage and CSV / browser profile login import.
use crate::protected_data::protect;
use crate::{Result, icons::origin};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::Path,
};
use zeroize::{Zeroize, Zeroizing};

pub const NAME: &str = "logins.dpapi";

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub site: String,
    pub username: String,
    pub password: String,
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.password.zeroize();
        self.username.zeroize();
    }
}

fn read(path: &Path, max: usize) -> Result<Zeroizing<Vec<u8>>> {
    let mut data = Zeroizing::new(Vec::new());
    fs::File::open(path)?
        .take((max + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > max {
        return Err("File too large.".into());
    }
    Ok(data)
}

pub fn load_entries(path: &Path) -> Result<Vec<Entry>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let data = read(path, 32 * 1024 * 1024)?;
    Ok(serde_json::from_slice(&protect(&data, false)?)?)
}

pub fn summary(path: &Path) -> (usize, Vec<String>) {
    let Ok(items) = load_entries(path) else {
        return (0, vec![]);
    };
    let count = items.len();
    let sites: BTreeSet<String> = items.iter().map(|e| e.site.clone()).collect();
    (count, sites.into_iter().collect())
}

pub fn normalize_site(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(o) = origin(trimmed) {
        return Some(o);
    }
    if !trimmed.contains("://") && !trimmed.contains(':') && trimmed.contains('.') && !trimmed.contains(' ') {
        return origin(&format!("https://{trimmed}"));
    }
    None
}

pub fn parse_csv_bytes(data: &[u8]) -> Result<(Vec<Entry>, usize)> {
    let slice = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let mut csv = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(slice);
    let headers: Vec<String> = csv
        .headers()?
        .iter()
        .map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase())
        .collect();
    let find_col = |names: &[&str]| headers.iter().position(|h| names.iter().any(|n| h == n));
    let url = find_col(&["url", "uri", "login_uri", "origin", "website", "hostname", "host"])
        .ok_or("Choose a CSV with url, username and password columns.")?;
    let user = find_col(&["username", "login_username", "user", "email", "login"])
        .ok_or("Choose a CSV with url, username and password columns.")?;
    let pass = find_col(&["password", "login_password", "pass"])
        .ok_or("Choose a CSV with url, username and password columns.")?;
    let mut out = Vec::new();
    let mut skipped = 0;
    for row in csv.records() {
        let row = row?;
        let raw_url = row.get(url).unwrap_or("");
        let raw_user = row.get(user).unwrap_or("");
        let raw_pass = row.get(pass).unwrap_or("");
        if let Some(site) = normalize_site(raw_url)
            && !raw_pass.is_empty()
            && raw_pass.len() <= 4096
            && raw_user.len() <= 2048
            && !out
                .iter()
                .any(|e: &Entry| e.site == site && e.username == raw_user)
        {
            if out.len() >= 10000 {
                break;
            }
            out.push(Entry {
                site,
                username: raw_user.into(),
                password: raw_pass.into(),
            });
        } else {
            skipped += 1;
        }
    }
    Ok((out, skipped))
}

pub fn parse_csv(source: &Path) -> Result<(Vec<Entry>, usize)> {
    let data = read(source, 8 * 1024 * 1024)?;
    parse_csv_bytes(&data)
}

pub fn dedup_against_file(staged: &mut Vec<Entry>, target: &Path) {
    let existing = load_entries(target).unwrap_or_default();
    let mut seen: std::collections::HashSet<(String, String)> = existing
        .iter()
        .map(|e| (e.site.clone(), e.username.clone()))
        .collect();
    staged.retain(|e| seen.insert((e.site.clone(), e.username.clone())));
}

pub fn merge_entries(new_entries: &[Entry], target: &Path) -> Result<(usize, usize)> {
    let mut items = load_entries(target)?;
    let before = items.len();
    let mut skipped = 0;
    for entry in new_entries {
        if !entry.password.is_empty()
            && entry.password.len() <= 4096
            && entry.username.len() <= 2048
            && !items
                .iter()
                .any(|e| e.site == entry.site && e.username == entry.username)
        {
            if items.len() >= 10000 {
                return Err("Too many entries.".into());
            }
            items.push(entry.clone());
        } else {
            skipped += 1;
        }
    }
    let added = items.len() - before;
    if added > 0 {
        let bytes = Zeroizing::new(serde_json::to_vec(&items)?);
        let protected = protect(&bytes, true)?;
        if protected.len() > 32 * 1024 * 1024 {
            return Err("Too many entries.".into());
        }
        let mut file = tempfile::NamedTempFile::new_in(target.parent().unwrap())?;
        file.write_all(&protected)?;
        file.persist(target)?;
    }
    Ok((added, skipped))
}

pub fn import(source: &Path, target: &Path) -> Result<String> {
    let (parsed, parse_skipped) = parse_csv(source)?;
    let (added, merge_skipped) = merge_entries(&parsed, target)?;
    let skipped = parse_skipped + merge_skipped;
    Ok(format!(
        "Added {added} logins. Skipped {skipped} duplicates or unsupported entries. Delete the unencrypted CSV after checking the import."
    ))
}

// Only reveal a single matching account in the isolated settings view on
// explicit request. Never send credentials into web content or global UI state.
pub fn show(path: &Path, url: &str, index: usize) -> Result<Zeroizing<String>> {
    let site = origin(url).ok_or("Open the matching site first.")?;
    let items = load_entries(path)?;
    let matches: Vec<_> = items.iter().filter(|e| e.site == site).collect();
    let selected = matches
        .get(index)
        .ok_or("No saved login for this exact site.")?;
    let data = Zeroizing::new(serde_json::to_string(&(selected, index, matches.len()))?);
    Ok(Zeroizing::new(format!("showAccount(...{})", data.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_export_round_trip() -> Result<()> {
        let root = tempfile::tempdir()?;
        let csv = root.path().join("demo.csv");
        let output = root.path().join(NAME);
        fs::write(
            &csv,
            "url,username,password\nhttps://example.invalid/login,example,\"demo,only!\"\nfile:///etc,skip,skip\n",
        )?;
        assert!(import(&csv, &output)?.starts_with("Added 1"));
        assert!(import(&csv, &output)?.starts_with("Added 0"));
        assert!(!String::from_utf8_lossy(&fs::read(&output)?).contains("demo,only!"));
        assert!(show(&output, "https://example.invalid/", 0)?.contains("demo,only!"));
        assert!(show(&output, "https://sub.example.invalid/", 0).is_err());
        assert!(show(&output, "http://example.invalid/", 0).is_err());
        let (count, sites) = summary(&output);
        assert_eq!(count, 1);
        assert_eq!(sites, ["https://example.invalid"]);
        Ok(())
    }

    #[test]
    fn bitwarden_and_stacked_logins() -> Result<()> {
        let root = tempfile::tempdir()?;
        let output = root.path().join(NAME);
        let bw = root.path().join("bitwarden.csv");
        fs::write(
            &bw,
            "\u{feff}folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,Site,,,,https://a.invalid/sign,alice,pw1,\n",
        )?;
        assert!(import(&bw, &output)?.starts_with("Added 1"));
        let (added, skipped) = merge_entries(
            &[
                Entry {
                    site: "https://a.invalid".into(),
                    username: "alice".into(),
                    password: "dup".into(),
                },
                Entry {
                    site: "https://b.invalid".into(),
                    username: "bob".into(),
                    password: "pw2".into(),
                },
            ],
            &output,
        )?;
        assert_eq!((added, skipped), (1, 1));
        assert_eq!(summary(&output).0, 2);
        Ok(())
    }
}
