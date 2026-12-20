//! Only consumes a CSV explicitly chosen in the dedicated import dialog.
//! No access to browser credential stores, cookies, or page scripts.
use crate::protected_data::protect;
use crate::{Result, icons::origin};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use zeroize::{Zeroize, Zeroizing};

pub const NAME: &str = "logins.dpapi";
#[derive(Serialize, Deserialize)]
struct Entry {
    site: String,
    username: String,
    password: String,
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
fn entries(path: &Path) -> Result<Vec<Entry>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let data = read(path, 32 * 1024 * 1024)?;
    Ok(serde_json::from_slice(&protect(&data, false)?)?)
}
pub fn import(source: &Path, target: &Path) -> Result<String> {
    let data = read(source, 8 * 1024 * 1024)?;
    let mut csv = csv::Reader::from_reader(&data[..]);
    let headers = csv.headers()?;
    let column = |name: &str| {
        headers
            .iter()
            .position(|v| v.trim().eq_ignore_ascii_case(name))
            .ok_or("Choose a CSV with url, username and password columns.")
    };
    let (url, user, pass) = (column("url")?, column("username")?, column("password")?);
    let mut items = entries(target)?;
    let before = items.len();
    let mut skipped = 0;
    for row in csv.records() {
        let row = row?;
        let site = origin(&row[url]);
        if let Some(site) = site
            && !row[pass].is_empty()
            && row[pass].len() <= 4096
            && row[user].len() <= 2048
            && !items
                .iter()
                .any(|entry| entry.site == site && entry.username == row[user])
        {
            if items.len() >= 10000 {
                return Err("Too many entries.".into());
            }
            items.push(Entry {
                site,
                username: row[user].into(),
                password: row[pass].into(),
            });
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
    Ok(format!(
        "Added {added} logins. Skipped {skipped} duplicates or unsupported entries. Delete the unencrypted CSV after checking the import."
    ))
}
// Only reveal a single matching account in the isolated settings view on
// explicit request. Never send credentials into web content or global UI state.
pub fn show(path: &Path, url: &str, index: usize) -> Result<Zeroizing<String>> {
    let site = origin(url).ok_or("Open the matching site first.")?;
    let items = entries(path)?;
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
        Ok(())
    }
}
