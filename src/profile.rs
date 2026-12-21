use crate::Result;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use tempfile::TempDir;

// A persistent profile is never eligible for temporary cleanup, even when
// the preference changes while this window is running.
pub enum Profile {
    Saved(PathBuf),
    Temporary(TempDir),
}
impl Profile {
    pub fn open(data: &Path, keep: bool) -> Result<Self> {
        if keep {
            let path = data.join("SavedProfile");
            fs::create_dir_all(&path)?;
            Ok(Self::Saved(path))
        } else {
            Ok(Self::Temporary(
                tempfile::Builder::new()
                    .prefix("Session-")
                    .tempdir_in(data)?,
            ))
        }
    }
    pub fn path(&self) -> &Path {
        match self {
            Self::Saved(dir) => dir,
            Self::Temporary(dir) => dir.path(),
        }
    }
    pub fn close(self) -> Result<()> {
        let Self::Temporary(dir) = self else {
            return Ok(());
        };
        // Allow time for WebView2 to release file handles on normal exit.
        for _ in 0..40 {
            if fs::remove_dir_all(dir.path()).is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(125));
        }
        dir.close()
            .map_err(|e| format!("Temporary session cleanup failed. {e}"))?;
        Ok(())
    }
}
// A single private browsing environment shared only by the current private tabs.
// The separate data directory keeps normal cookies and third-party extensions out.
pub struct PrivateTabs {
    pub downloads: crate::downloads::Downloads,
    pub blocker: crate::ublock::Blocker,
    _context: wry::WebContext,
    directory: TempDir,
}
impl PrivateTabs {
    pub fn close(self) -> thread::JoinHandle<()> {
        let directory = self.directory;
        drop(self.downloads);
        drop(self.blocker);
        drop(self._context);
        thread::spawn(move || {
            let _ = Profile::Temporary(directory).close();
        })
    }
    pub fn new(window: &tao::window::Window, prefs: &crate::Settings) -> Result<Self> {
        use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
        let directory = tempfile::Builder::new().prefix("Naut-Private-").tempdir()?;
        let mut context = wry::WebContext::new(Some(directory.path().join("Runtime")));
        let anchor = WebViewBuilder::new_with_web_context(&mut context)
            .with_additional_browser_args(crate::browser_arguments(prefs))
            .with_browser_extensions_enabled(true)
            .with_profile_name("Sites")
            .with_bounds(crate::rect(0, 0, 1, 1))
            .with_visible(false)
            .with_focused(false)
            .build_as_child(window)?;
        crate::privacy::tracking(&anchor, prefs.strict)?;
        crate::downloads::enable_reputation_checks(&anchor);
        let _ = anchor.set_memory_usage_level(wry::MemoryUsageLevel::Low);
        let mut blocker = crate::ublock::Blocker::new(anchor, directory.path());
        blocker.start(prefs.ublock, false)?;
        let _ = crate::sleep_silent(blocker.anchor());
        Ok(Self {
            downloads: Default::default(),
            blocker,
            _context: context,
            directory,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_cleanup_never_touches_saved_profile() -> Result<()> {
        let root = tempfile::tempdir()?;
        let saved = Profile::open(root.path(), true)?;
        let marker = saved.path().join("marker");
        fs::write(&marker, "sample")?;
        saved.close()?;
        let tmp = Profile::open(root.path(), false)?;
        let scratch = tmp.path().to_path_buf();
        tmp.close()?;
        assert!(!scratch.exists());
        assert_eq!(fs::read_to_string(marker)?, "sample");
        Ok(())
    }
}
