//! Window-local checkpoints. The OS releases the lock even on a crash.
use crate::{Browser, Result, Tab, privacy, protected_data::protect};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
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
    fn write(&self, path: &Path) -> Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing session folder")?)?;
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(self)?);
        temp.write_all(&protect(&bytes, true)?)?;
        temp.persist(path)?;
        Ok(())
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
    action_id: u64,
    path: PathBuf,
    snapshot: Snapshot,
}
impl Previous {
    fn new(path: PathBuf, snapshot: Snapshot) -> Self {
        // A queued Restore or Forget must not follow a changing list position.
        // Keep this ID local to the process and never expose checkpoint paths.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { action_id: NEXT.fetch_add(1, Ordering::Relaxed), path, snapshot }
    }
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
                    self.previous.push(Previous::new(path, snapshot));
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
    // Users can opt out of session history and still restart after an update.
    // Reuse a normal checkpoint when enabled. Otherwise hand off a protected,
    // one-time snapshot. Never pass URLs or private tabs on the command line.
    pub fn update_token(&self, tabs: &[Tab], active: usize) -> Result<Option<String>> {
        if self.current.is_some() {
            return Ok(self.resume_token());
        }
        let mut snapshot = Snapshot::collect(tabs, active);
        if snapshot.urls.is_empty() {
            return Ok(None);
        }
        snapshot.clean = true;
        snapshot.time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&snapshot)?);
        fs::create_dir_all(&self.dir)?;
        let mut file = tempfile::Builder::new()
            .prefix("update-")
            .suffix(".bin")
            .rand_bytes(20)
            .tempfile_in(&self.dir)?;
        file.write_all(&protect(&bytes, true)?)?;
        file.as_file().sync_all()?;
        let (_, path) = file.keep()?;
        Ok(path.file_name().and_then(|s| s.to_str()).map(str::to_owned))
    }
    pub fn import_update(&mut self, token: Option<&str>) -> Result<()> {
        let Some(token) = token else { return Ok(()) };
        let Some(id) = token
            .strip_prefix("update-")
            .and_then(|s| s.strip_suffix(".bin"))
        else {
            return Ok(());
        };
        if id.len() != 20 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("Invalid restart token.".into());
        }
        let path = self.dir.join(token);
        let snapshot = Snapshot::read(&path)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        if now.abs_diff(snapshot.time) > 3_600_000 {
            remove(&path)?;
            return Err("This update session has expired.".into());
        }
        self.previous.insert(0, Previous::new(path, snapshot));
        Ok(())
    }
    pub fn index_of(&self, token: &str) -> Option<usize> {
        self.previous
            .iter()
            .position(|prev| prev.path.file_name().is_some_and(|name| name == token))
    }
    pub fn is_empty(&self) -> bool {
        self.previous.is_empty()
    }
    pub fn action_index(&self, id: u64) -> Option<usize> {
        self.previous.iter().position(|entry| entry.action_id == id)
    }
    pub fn summary(&self) -> serde_json::Value {
        serde_json::Value::Array(self.previous.iter().map(|entry|serde_json::json!({
            "id":entry.action_id,"count":entry.snapshot.urls.len(),"clean":entry.snapshot.clean,"time":entry.snapshot.time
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
            next.time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
            next.write(&file)?;
            next.time = 0;
        }
        self.last = next;
        Ok(())
    }
    fn forget(&mut self, index: usize) -> Result<()> {
        if let Some(prev) = self.previous.get(index) {
            remove(&prev.path)?;
            self.previous.remove(index);
        }
        Ok(())
    }
}

impl Browser {
    // A checkpoint may be listed in multiple windows under different action
    // IDs. Update by path after the disk operation succeeds. A partial restore
    // gets a new ID so a queued second click cannot act on the remaining tabs.
    pub fn forget_session(&mut self, index: usize) -> Result<()> {
        self.finish_session(index, None)
    }
    fn finish_session(&mut self, index: usize, remaining: Option<Snapshot>) -> Result<()> {
        let Some(entry) = self.recovery.previous.get(index) else { return Ok(()) };
        let path = entry.path.clone();
        if let Some(snapshot) = &remaining {
            snapshot.write(&path)?;
        } else {
            self.recovery.forget(index)?;
        }
        self.each_frame(|frame| {
            let list = &mut frame.recovery.previous;
            if let Some(i) = list.iter().position(|v| v.path == path) {
                if let Some(snapshot) = &remaining {
                    list[i] = Previous::new(path.clone(), snapshot.clone());
                } else {
                    list.remove(i);
                }
            }
            Ok(())
        })
    }
    pub fn restore_session(&mut self, index: usize) -> Result<()> {
        let entry = self
            .recovery
            .previous
            .get(index)
            .ok_or("This session is no longer available.")?;
        if !entry.path.is_file() {
            self.forget_session(index)?;
            return Err("This session was already restored or cleared.".into());
        }
        let mut tabs = vec![];
        let mut selected = 0;
        let mut blocked = Snapshot {
            clean: entry.snapshot.clean, time: entry.snapshot.time, ..Default::default()
        };
        for (i, url) in entry.snapshot.urls.iter().enumerate() {
            if !self.policy.allows(url) {
                if i <= entry.snapshot.active { blocked.active = blocked.urls.len(); }
                blocked.urls.push(url.clone());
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
        // Do not turn a one-time updater handoff into session history.
        if !blocked.urls.is_empty() && self.recovery.current.is_some() {
            self.finish_session(index, Some(blocked))?;
            self.warning = "Some tabs stayed saved because your navigation settings blocked them.".into();
            Ok(())
        } else {
            self.forget_session(index)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_session_action_does_not_target_the_next_checkpoint() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut recovery = Recovery::new(tmp.path());
        for name in ["first", "second"] {
            let mut tab = Tab::new(1);
            tab.url = format!("https://{name}.invalid/");
            let token = recovery.update_token(&[tab], 0)?.unwrap();
            recovery.import_update(Some(&token))?;
        }
        let before = recovery.summary();
        let removed = before[0]["id"].as_u64().unwrap();
        let retained = before[1]["id"].as_u64().unwrap();
        recovery.forget(recovery.action_index(removed).unwrap())?;
        assert_eq!(recovery.action_index(removed), None);
        assert_eq!(recovery.action_index(retained), Some(0));
        assert!(recovery.previous[0].path.is_file());
        assert_eq!(recovery.summary()[0], before[1]);
        Ok(())
    }
    #[test]
    fn update_restart_without_session_history() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut tabs = vec![Tab::new(1), Tab::new(2), Tab::new(3)];
        tabs[0].url = "https://first.invalid/".into();
        tabs[1].url = "https://private.invalid/".into();
        tabs[1].private = true;
        tabs[2].url = "https://last.invalid/".into();
        let token = Recovery::new(tmp.path()).update_token(&tabs, 2)?.unwrap();
        let mut new = Recovery::new(tmp.path());
        assert!(new.import_update(Some("update-../other.bin")).is_err());
        new.import_update(Some(&token))?;
        let i = new.index_of(&token).unwrap();
        let snapshot = &new.previous[i].snapshot;
        assert_eq!(
            snapshot.urls,
            ["https://first.invalid/", "https://last.invalid/"]
        );
        assert_eq!(snapshot.active, 1);
        new.forget(i)?;
        assert!(!new.dir.join(&token).exists());
        assert!(new.resume_token().is_none());
        Ok(())
    }
    #[test]
    #[ignore = "run the packaged browser with a temporary profile and a loopback site"]
    fn packaged_update_restart() -> Result<()> {
        packaged_restart(false)
    }
    #[test]
    #[ignore = "exercise real Windows maximize, restore and minimize on a temporary local page"]
    fn packaged_video_resize() -> Result<()> {
        packaged_restart(true)
    }
    fn packaged_restart(resize: bool) -> Result<()> {
        use std::io::Read;
        use windows::Win32::{
            Foundation::{HWND, LPARAM, RECT},
            UI::WindowsAndMessaging::*,
        };
        let root = tempfile::tempdir()?;
        let data = root.path().join("Profile");
        fs::create_dir_all(&data)?;
        let exe = root.path().join("naut.exe");
        fs::write(&exe, b"original")?;
        let staged = tempfile::NamedTempFile::new_in(root.path())?.into_temp_path();
        // The test runner lives in <target>/<profile>/deps, including when
        // CARGO_TARGET_DIR points outside the project.
        let runner = std::env::current_exe()?;
        let target = runner.ancestors().nth(3).ok_or("Missing cargo target directory")?;
        fs::copy(target.join("release/naut.exe"), &staged)?;
        crate::updater::install_staged(staged, &exe, crate::updater::CURRENT_VERSION)?;
        assert_eq!(fs::read(root.path().join("naut.exe.old"))?, b"original");
        let prefs = crate::Settings {
            theme: "Ocean".into(),
            zoom: 110,
            auto_update: false,
            background: false,
            stream_border: false,
            startup_restore: false,
            recover_tabs: true,
            ublock: false,
            sounds: false,
            ..Default::default()
        };
        let settings = data.join("settings.json");
        fs::write(&settings, serde_json::to_vec(&prefs)?)?;
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let base = format!("http://{}", listener.local_addr()?);
        let mut tabs = vec![Tab::new(1), Tab::new(2), Tab::new(3)];
        tabs[0].url = format!("{base}/first");
        tabs[1].url = format!("{base}/private");
        tabs[1].private = true;
        tabs[2].url = format!("{base}/last");
        let mut old = Recovery::new(&data);
        old.configure(true)?;
        old.save(&tabs, 2, true)?;
        let token = old.update_token(&tabs, 2)?.unwrap();
        let old_file = old.dir.join(&token);
        drop(old);
        let mut child = std::process::Command::new(exe)
            .arg(format!("--data-dir={}", data.display()))
            .arg(format!("--resume-naut={token}"))
            .arg("--new-window")
            .spawn()?;
        struct Probe {
            pid: u32,
            window: HWND,
        }
        unsafe extern "system" fn find(hwnd: HWND, param: LPARAM) -> windows::core::BOOL {
            unsafe {
                let info = &mut *(param.0 as *mut Probe);
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == info.pid && IsWindowVisible(hwnd).as_bool() {
                    let mut buf = [0u16; 128];
                    let n = GetWindowTextW(hwnd, &mut buf) as usize;
                    if String::from_utf16_lossy(&buf[..n]) == "Naut" {
                        info.window = hwnd;
                        return false.into();
                    }
                }
                true.into()
            }
        }
        let mut probe = Probe {
            pid: child.id(),
            window: HWND::default(),
        };
        let start = Instant::now();
        let mut loaded = None;
        let mut native = false;
        let mut viewport = (0, 0);
        let mut step = 0;
        let mut inset = None;
        let mut changed = start;
        let mut last_state = None;
        let mut loads = 0;
        // Toggle between normal and maximized. After the third toggle,
        // minimize and restore the maximized window, then continue.
        const TRANSITIONS: usize = 9;
        while start.elapsed() < Duration::from_secs(25) {
            if child.try_wait()?.is_some() {
                break;
            }
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_read_timeout(Some(Duration::from_millis(300)))?;
                let mut b = [0u8; 2048];
                let n = stream.read(&mut b).unwrap_or(0);
                if b[..n].starts_with(b"GET /last ") {
                    loaded = Some(Instant::now());
                    loads += 1;
                }
                if resize && let Some(pair) = b[..n].strip_prefix(b"GET /size/") {
                    let data = String::from_utf8_lossy(pair);
                    let mut fields = data.split(['/', ' ']).take(2).map(str::parse::<i32>);
                    if let (Some(Ok(w)), Some(Ok(h))) = (fields.next(), fields.next()) {
                        viewport = (w, h);
                    }
                    let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                } else if resize {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n");
                    // Sample the rendered box independently of the resize event.
                    // Each report has its own URL, even for a return to the same size.
                    let _ = stream.write_all(br#"<!doctype html><title>Naut video viewport</title>
                      <style>video{position:fixed;inset:0;width:100vw;height:100vh}</style><video muted></video>
                      <script>let seq=0
                      setInterval(()=>{
                        if(document.hidden)return
                        const r=document.querySelector('video').getBoundingClientRect()
                        const px=n=>Math.round(n*devicePixelRatio)
                        fetch('/size/'+px(r.width)+'/'+px(r.height)+'/'+(++seq),{cache:'no-store'})
                      },160)</script>"#);
                } else {
                    let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>Naut local restart check</title><p>Local test</p>");
                }
            }
            unsafe {
                let _ = EnumWindows(Some(find), LPARAM((&mut probe as *mut Probe) as isize));
                if !probe.window.is_invalid()
                    && let Ok(bar) =
                        FindWindowExW(Some(probe.window), None, windows::core::w!("STATIC"), None)
                {
                    native |= IsWindowVisible(bar).as_bool();
                }
            }
            if resize && !probe.window.is_invalid() && changed.elapsed() > Duration::from_millis(420) {
                let window = probe.window;
                let mut rect = RECT::default();
                let iconic = unsafe { IsIconic(window) }.as_bool();
                let max = unsafe { IsZoomed(window) }.as_bool();
                if unsafe { GetClientRect(window, &mut rect) }.is_err() { break; }
                let state = (step, max, iconic, rect.right, rect.bottom, viewport);
                if last_state != Some(state) {
                    last_state = Some(state);
                    eprintln!("Step {step} maximized={max} minimized={iconic} client={}x{} video={viewport:?}", rect.right, rect.bottom);
                }
                if changed.elapsed() > Duration::from_secs(6) { break; }
                let ready = if step == 4 {
                    iconic
                } else {
                    !iconic && max == (step % 2 == 1) && viewport.1 > 0
                        && (viewport.0 - rect.right).abs() <= 2
                        && inset.is_none_or(|top: i32| (rect.bottom - viewport.1 - top).abs() <= 2)
                };
                if ready {
                    inset.get_or_insert(rect.bottom - viewport.1);
                    if step == TRANSITIONS {
                        step += 1;
                        break;
                    }
                    let sent = if step == 3 {
                        unsafe { ShowWindowAsync(window, SW_MINIMIZE) }.as_bool()
                    } else {
                        crate::resize::toggle_maximize(window)
                    };
                    if !sent { break; }
                    viewport = (0, 0);
                    step += 1;
                    changed = Instant::now();
                }
            }
            if !resize && loaded.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) && !old_file.is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !probe.window.is_invalid() {
            unsafe {
                let _ = PostMessageW(
                    Some(probe.window),
                    WM_CLOSE,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        let stop = Instant::now();
        while child.try_wait()?.is_none() && stop.elapsed() < Duration::from_secs(12) {
            std::thread::sleep(Duration::from_millis(100))
        }
        if child.try_wait()?.is_none() {
            child.kill()?;
            let _ = child.wait();
            return Err("Test browser did not close".into());
        }
        assert!(child.wait()?.success());
        assert!(!old_file.exists() && loaded.is_some());
        if resize {
            assert_eq!(step, TRANSITIONS + 1);
            assert!(viewport.1 > 0 && inset.is_some_and(|v| v > 0));
            assert_eq!(loads, 1, "resize reloaded the page");
        }
        let mut restored = Recovery::new(&data);
        restored.configure(true)?;
        let s = &restored.previous[0].snapshot;
        assert_eq!(s.urls, [tabs[0].url.as_str(), tabs[2].url.as_str()]);
        assert_eq!(s.active, 1);
        let actual: crate::Settings = serde_json::from_slice(&fs::read(settings)?)?;
        assert_eq!(
            (actual.theme.as_str(), actual.zoom, actual.startup_restore),
            ("Ocean", 110, false)
        );
        eprintln!(
            "Restart verified, 2 regular tabs, second selected, private excluded, settings intact, native header observed {native}"
        );
        Ok(())
    }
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
