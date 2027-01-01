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
        crate::save_json(path, &self.saved, false)
    }
}

// Retain sub-percent gain. Rounding 5% of 5% to integer percent used to
// mute the entire WebView, which disagreed with the window mute toggle.
pub fn combined(site: u8, master: u16) -> f64 {
    f64::from(site.min(100)) * f64::from(master.min(200)) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_volume_is_audible_until_a_control_reaches_zero() {
        assert_eq!(combined(5, 5), 0.25);
        assert_eq!(combined(5, 150), 7.5);
        assert_eq!(combined(100, 200), 200.0);
        assert_eq!(combined(100, 0), 0.0);
        assert_eq!(combined(0, 200), 0.0);
    }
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
