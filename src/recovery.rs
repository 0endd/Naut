//! Window-local checkpoints. The OS releases the lock even on a crash.
use crate::{Browser, Result, Tab, privacy, protected_data::protect};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default, Serialize, Deserialize, PartialEq)]
struct Snapshot {
    urls: Vec<String>,
    active: usize,
    clean: bool,
    time: u64,
}
impl Snapshot {
    fn collect(tabs: &[Tab], active: usize) -> Self {
        let mut snapshot = Self::default();
        for (i, t) in tabs.iter().enumerate() {
            if !t.private && t.url.len() <= 8192 && privacy::is_web(&t.url) {
                if i <= active {
                    snapshot.active = snapshot.urls.len()
                }
                snapshot.urls.push(t.url.clone());
                if snapshot.urls.len() == 500 {
                    break;
                }
            }
        }
        snapshot
    }
    fn read(path: &Path) -> Result<Self> {
        if fs::metadata(path)?.len() > 8 * 1024 * 1024 {
            return Err("Invalid checkpoint".into());
        }
        let snapshot: Self = serde_json::from_slice(&protect(&fs::read(path)?, false)?)?;
        if snapshot.urls.is_empty()
            || snapshot.urls.len() > 500
            || snapshot
                .urls
                .iter()
                .any(|s| s.len() > 8192 || !privacy::is_web(s))
        {
            return Err("Invalid session".into());
        }
        Ok(snapshot)
    }
}
struct Previous {
    path: PathBuf,
    snapshot: Snapshot,
}

pub struct Recovery {
    dir: PathBuf,
    current: Option<tempfile::NamedTempFile>,
    previous: Vec<Previous>,
    last: Snapshot,
    pub deadline: Option<Instant>,
}
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
fn locked(path: &Path) -> bool {
    let lock = path.with_extension("lock");
    match fs::OpenOptions::new().read(true).write(true).open(&lock) {
        Ok(f) => f.try_lock().is_err(),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}
impl Recovery {
    pub fn new(data: &Path) -> Self {
        Self {
            dir: data.join("Sessions"),
            current: None,
            previous: vec![],
            last: Default::default(),
            deadline: None,
        }
    }
    pub fn configure(&mut self, enabled: bool) -> Result<()> {
        self.deadline = None;
        self.last = Default::default();
        self.previous.clear();
        if let Some(lock) = self.current.take() {
            remove(&lock.path().with_extension("bin"))?;
        }
        if !enabled && !self.dir.exists() {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        for entry in fs::read_dir(&self.dir)?.flatten() {
            let path = entry.path();
            if !path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("window-"))
                || locked(&path)
            {
                continue;
            }
            if path.extension().is_some_and(|v| v == "lock") {
                let _ = remove(&path);
            } else if path.extension().is_some_and(|v| v == "bin") {
                if !enabled {
                    remove(&path)?;
                } else if let Ok(snapshot) = Snapshot::read(&path) {
                    self.previous.push(Previous { path, snapshot });
                }
            }
        }
        if enabled {
            self.previous
                .sort_by_key(|s| std::cmp::Reverse(s.snapshot.time));
            if self.previous.len() > 8 {
                for stale in self.previous.drain(8..) {
                    let _ = remove(&stale.path);
                }
            }
            let lock = tempfile::Builder::new()
                .prefix("window-")
                .suffix(".lock")
                .tempfile_in(&self.dir)?;
            lock.as_file().try_lock()?;
            self.current = Some(lock);
        }
        Ok(())
    }
    pub fn resume_token(&self) -> Option<String> {
        let path = self.current.as_ref()?.path().with_extension("bin");
        if !path.is_file() {
            return None;
        }
        Some(path.file_name()?.to_str()?.to_owned())
    }
    pub fn index_of(&self, token: &str) -> Option<usize> {
        self.previous
            .iter()
            .position(|prev| prev.path.file_name().is_some_and(|name| name == token))
    }
    pub fn is_empty(&self) -> bool {
        self.previous.is_empty()
    }
    pub fn summary(&self) -> serde_json::Value {
        serde_json::Value::Array(self.previous.iter().map(|entry|serde_json::json!({
            "count":entry.snapshot.urls.len(),"clean":entry.snapshot.clean,"time":entry.snapshot.time
        })).collect())
    }
    pub fn schedule(&mut self) {
        if self.current.is_some() && self.deadline.is_none() {
            self.deadline = Some(Instant::now() + Duration::from_millis(550))
        }
    }
    pub fn save(&mut self, tabs: &[Tab], active: usize, clean: bool) -> Result<()> {
        self.deadline = None;
        let Some(lock) = &self.current else {
            return Ok(());
        };
        let mut next = Snapshot::collect(tabs, active);
        next.clean = clean;
        if next == self.last {
            return Ok(());
        }
        let file = lock.path().with_extension("bin");
        if next.urls.is_empty() {
            remove(&file)?
        } else {
            let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
            next.time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
            let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&next)?);
            temp.write_all(&protect(&bytes, true)?)?;
            temp.persist(file)?;
            next.time = 0;
        }
        self.last = next;
        Ok(())
    }
    pub fn forget(&mut self, index: usize) -> Result<()> {
        if let Some(prev) = self.previous.get(index) {
            remove(&prev.path)?;
            self.previous.remove(index);
        }
        Ok(())
    }
}

impl Browser {
    pub fn restore_session(&mut self, index: usize) -> Result<()> {
        let entry = self
            .recovery
            .previous
            .get(index)
            .ok_or("This session is no longer available.")?;
        if !entry.path.is_file() {
            return Err("This session was already restored or cleared.".into());
        }
        let mut tabs = vec![];
        let mut selected = 0;
        for (i, url) in entry.snapshot.urls.iter().enumerate() {
            if !self.policy.allows(url) {
                continue;
            }
            self.counter += 1;
            let mut tab = Tab::new(self.counter);
            tab.url = url.clone();
            tab.zoom = self.prefs.zoom;
            tab.volume = self.site_volume.get(url, false);
            tab.unloaded = true;
            if i <= entry.snapshot.active {
                selected = tabs.len();
            }
            tabs.push(tab);
        }
        if tabs.is_empty() {
            return Err("No tabs in that session match your navigation settings.".into());
        }
        // Replace only an unused new tab. Never reload every background page.
        let first = if self.tabs.len() == 1 && self.tabs[0].url.is_empty() && !self.tabs[0].private
        {
            self.tabs = tabs;
            0
        } else {
            let pos = self.tabs.len();
            self.tabs.extend(tabs);
            pos
        };
        self.select_tab(first + selected, false);
        self.recovery.save(&self.tabs, self.active, false)?;
        self.recovery.forget(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_private_and_live_windows_and_recovers_after_crash() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut tabs = vec![Tab::new(1), Tab::new(2), Tab::new(3), Tab::new(4)];
        tabs[0].url = "https://example.org/first".into();
        tabs[1].url = "https://example.org/private".into();
        tabs[1].private = true;
        tabs[2].url = crate::SETTINGS_URL.into();
        tabs[3].url = "https://example.org/end".into();
        let mut a = Recovery::new(dir.path());
        a.configure(true)?;
        a.save(&tabs, 3, false)?;
        let mut b = Recovery::new(dir.path());
        b.configure(true)?;
        assert!(b.previous.is_empty());
        let token = a.resume_token().unwrap();
        drop(a);
        b.configure(true)?;
        assert_eq!(b.index_of(&token), Some(0));
        assert!(b.index_of("unrelated.bin").is_none());
        let old = &b.previous[0];
        assert_eq!(old.snapshot.active, 1);
        assert_eq!(
            old.snapshot.urls,
            [tabs[0].url.as_str(), tabs[3].url.as_str()]
        );
        assert!(!old.snapshot.clean);
        assert!(!String::from_utf8_lossy(&fs::read(&old.path)?).contains("example.org"));
        b.forget(0)?;
        assert!(b.index_of(&token).is_none());
        b.save(&tabs, 0, true)?;
        drop(b);
        let mut c = Recovery::new(dir.path());
        c.configure(true)?;
        assert!(c.previous[0].snapshot.clean);
        c.configure(false)?;
        c.configure(true)?;
        assert!(c.previous.is_empty());
        Ok(())
    }
}
