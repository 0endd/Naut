//! Remember only explicitly adjusted web origins. Never persist private tabs.
use crate::{Result, icons::origin};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Levels {
    path: Option<PathBuf>,
    saved: BTreeMap<String, u8>,
    private: BTreeMap<String, u8>,
    pub deadline: Option<Instant>,
}

impl Levels {
    pub fn load(data: &Path, isolated: bool) -> Self {
        if isolated {
            return Self::default();
        }
        let path = data.join("site-volume.json");
        let mut saved: BTreeMap<String, u8> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        saved.retain(|key, value| *value < 100 && origin(key).as_ref() == Some(key));
        Self {
            saved,
            path: Some(path),
            ..Self::default()
        }
    }
    pub fn get(&self, url: &str, private: bool) -> u8 {
        let map = if private { &self.private } else { &self.saved };
        if map.is_empty() {
            return 100;
        }
        origin(url)
            .and_then(|key| map.get(&key).copied())
            .unwrap_or(100)
    }
    pub fn record(&mut self, url: &str, private: bool, level: u8) {
        let Some(key) = origin(url) else { return };
        let map = if private {
            &mut self.private
        } else {
            &mut self.saved
        };
        let changed = if level >= 100 {
            map.remove(&key).is_some()
        } else {
            map.insert(key, level) != Some(level)
        };
        if changed && !private && self.path.is_some() {
            self.deadline = Some(Instant::now() + Duration::from_millis(500));
        }
    }
    pub fn clear_private(&mut self) {
        self.private.clear()
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.deadline.take().is_none() {
            return Ok(());
        }
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer(&mut file, &self.saved)?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remembers_only_explicit_web_origins() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut levels = Levels::load(dir.path(), false);
        let site = "https://example.org";
        levels.record("", false, 45);
        assert!(levels.deadline.is_none());
        levels.record("https://example.org:443/watch?x=123", false, 35);
        levels.record("https://music.example.org", false, 0);
        levels.record(site, true, 25);
        assert_eq!(levels.get(site, true), 25);
        levels.clear_private();
        assert_eq!(levels.get(site, true), 100);
        levels.flush()?;
        let mut levels = Levels::load(dir.path(), false);
        assert_eq!(levels.get("https://example.org/other", false), 35);
        assert_eq!(levels.get("https://music.example.org/track", false), 0);
        assert_eq!(levels.get("http://example.org", false), 100);
        assert_eq!(levels.get("https://example.org:123", false), 100);
        levels.record(site, false, 100);
        levels.flush()?;
        let restored = Levels::load(dir.path(), false);
        assert!(!restored.saved.contains_key(site));
        assert_eq!(restored.get(site, false), 100);
        Ok(())
    }
    #[test]
    fn private_and_isolated_changes_never_schedule_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for isolated in [false, true] {
            let mut levels = Levels::load(dir.path(), isolated);
            levels.record("https://example.org", !isolated, 0);
            assert_eq!(levels.get("https://example.org", !isolated), 0);
            assert!(levels.deadline.is_none());
            levels.flush()?;
        }
        assert_eq!(dir.path().read_dir()?.count(), 0);
        Ok(())
    }
}
