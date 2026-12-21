//! Per-window downloads. Keep file paths in Rust and send only display names to the toolbar.
use super::{Msg, Proxy, Result, send};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use webview2_com::{
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*, StateChangedEventHandler,
};
use windows::core::{Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

#[derive(Clone)]
pub struct Protection(Rc<Cell<bool>>);

impl Protection {
    pub fn new(enabled: bool) -> Self {
        Self(Rc::new(Cell::new(enabled)))
    }

    pub fn set(&self, enabled: bool) {
        self.0.set(enabled);
    }

    fn enabled(&self) -> bool {
        self.0.get()
    }
}

fn risky_download(name: &str, mime: &str) -> bool {
    let name = name.trim_end_matches([' ', '.']);
    if name.is_empty()
        || name.contains(':')
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return true;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext).to_ascii_lowercase();
    matches!(ext.as_str(),
        "exe" | "com" | "scr" | "pif" | "cpl" | "dll" | "ocx" | "sys" | "efi" | "drv" |
        "msi" | "msp" | "mst" | "msu" | "appinstaller" | "application" | "diagcab" | "chm" | "xll" | "appx" | "appxbundle" | "msix" | "msixbundle" |
        "bat" | "cmd" | "ps1" | "psm1" | "psd1" | "vbs" | "vbe" | "vb" | "js" | "jse" |
        "ws" | "wsf" | "wsh" | "hta" | "sct" | "jar" | "reg" | "inf" | "gadget" |
        "lnk" | "url" | "scf" | "search-ms" | "library-ms" | "appref-ms" | "settingcontent-ms" |
        "iso" | "img" | "vhd" | "vhdx" | "docm" | "dotm" | "xlsm" | "xlam" | "xlsb" |
        "pptm" | "potm" | "ppam" | "ppsm"
    ) || matches!(mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str(),
        "application/x-msdownload" | "application/x-msdos-program" | "application/x-ms-installer" |
        "application/vnd.microsoft.portable-executable" | "application/x-msi" |
        "application/x-sh" | "application/x-bat" | "application/java-archive"
    )
}


#[test]
fn dangerous_name_and_mime_are_checked_independently() {
    for name in ["program.EXE ", "report.pdf.cmd", "link.lnk", "slides.pptm", "image.jpg:payload", "name\u{202e}txt"] {
        assert!(risky_download(name, "application/octet-stream"), "{name}");
    }
    assert!(risky_download("report.txt", "application/x-msdownload; charset=utf-8"));
    assert!(!risky_download("report.pdf", "application/pdf"));
    assert!(!risky_download("photos.zip", "application/zip"));
}

pub fn enable_reputation_checks(page: &WebView) {
    unsafe {
        if let Ok(settings) = page.webview().Settings()
            && let Ok(reputation) = settings.cast::<ICoreWebView2Settings8>()
        {
            let _ = reputation.SetIsReputationCheckingRequired(true);
        }
    }
}

enum ExtractState {
    Idle,
    Extracting,
    Extracted(PathBuf),
    Failed,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// IDs remain unique after Clear, including across regular and private lists.
static NEXT_DOWNLOAD_ID: AtomicU64 = AtomicU64::new(1);

fn transfer_result(result: windows::core::Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        // WebView2 may have finalized the file since the last progress event.
        Err(e) if e.code().0 as u32 == 0x8007139f => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[test]
fn late_download_controls_refresh_only_for_invalid_state() {
    use windows::core::{Error, HRESULT};
    let invalid = Error::from_hresult(HRESULT(0x8007139fu32 as i32));
    assert!(!transfer_result(Err(invalid)).unwrap());
    assert!(transfer_result(Ok(())).unwrap());
    assert!(transfer_result(Err(Error::from_hresult(HRESULT(0x80070005u32 as i32)))).is_err());
}

// Popup downloads can lose the final state notification even after the
// runtime commits the final file. Never infer completion from byte count alone.
#[derive(Default)]
struct DiskCheck {
    next: Cell<Option<std::time::Instant>>,
    candidate: Cell<Option<(u64, SystemTime)>>,
    saved: Cell<bool>,
}

impl DiskCheck {
    fn confirmed(&self, path: &std::path::Path, expected: u64, started: SystemTime) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        if expected == 0 || !path.is_absolute()
            || path.to_string_lossy().starts_with(r"\\")
            || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("crdownload"))
        {
            return false;
        }
        let stamp = (|| {
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() || meta.len() != expected
                || meta.created().ok()?.max(meta.modified().ok()?) < started {
                return None;
            }
            // Deny sharing only during this read-only check. Active writers,
            // scanners and pending renames must finish first.
            let file = std::fs::OpenOptions::new().read(true).share_mode(0).open(path).ok()?;
            let meta = file.metadata().ok()?;
            if meta.len() != expected { return None; }
            Some((expected, meta.modified().ok()?))
        })();
        let stable = self.candidate.replace(stamp) == stamp && stamp.is_some();
        self.saved.set(stable);
        stable
    }
}

#[test]
fn disk_completion_requires_new_stable_released_final_file() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("example.zip");
    let part = path.with_extension("crdownload");
    let check = DiskCheck::default();
    // Filesystem timestamps can be rounded to the previous clock tick.
    let started = SystemTime::now() - std::time::Duration::from_secs(1);
    std::fs::write(&part, b"abc")?;
    assert!(!check.confirmed(&part, 3, started));
    assert!(!check.confirmed(&part, 3, started));
    std::fs::rename(&part, &path)?;
    assert!(!check.confirmed(&path, 4, started));
    let future = started + std::time::Duration::from_secs(60);
    assert!(!check.confirmed(&path, 3, future));
    assert!(!check.confirmed(&path, 3, future));
    let writing = std::fs::OpenOptions::new().write(true).open(&path)?;
    assert!(!check.confirmed(&path, 3, started));
    assert!(!check.confirmed(&path, 3, started));
    drop(writing);
    assert!(!check.confirmed(&path, 3, started));
    assert!(check.confirmed(&path, 3, started));
    Ok(())
}

struct Entry {
    started: SystemTime,
    disk: DiskCheck,
    source: u64,
    last_progress: Cell<Option<(i64, std::time::Instant)>>,
    pending: Cell<Option<(std::time::Instant, &'static str)>>,
    id: u64,
    op: ICoreWebView2DownloadOperation,
    extract: Arc<Mutex<ExtractState>>,
    recorded_at: Arc<AtomicU64>,
}
impl Entry {
    fn path(&self) -> Result<PathBuf> {
        let mut path = PWSTR::null();
        unsafe { self.op.ResultFilePath(&mut path)? }
        Ok(webview2_com::take_pwstr(path).into())
    }
    fn saved_on_disk(&self) -> bool {
        if self.disk.saved.get() { return true; }
        let now = std::time::Instant::now();
        if self.disk.next.get().is_some_and(|at| now < at) { return false; }
        self.disk.next.set(Some(now + std::time::Duration::from_secs(1)));
        let (mut total, mut received) = (0, 0);
        unsafe {
            if self.op.TotalBytesToReceive(&mut total).is_err() || total <= 0
                || self.op.BytesReceived(&mut received).is_err() || received != total {
                self.disk.candidate.set(None);
                return false;
            }
        }
        self.path().is_ok_and(|path| self.disk.confirmed(&path, total as u64, self.started))
    }
    fn status(&self) -> &'static str {
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
        unsafe {
            if self.op.State(&mut state).is_err() {
                return if self.disk.saved.get() { "Saved on disk" } else { "Stopped" };
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                return match *self.extract.lock().unwrap() {
                    ExtractState::Extracting => "Extracting",
                    ExtractState::Extracted(_) => "Extracted",
                    ExtractState::Failed => "Extract failed",
                    ExtractState::Idle => "Complete",
                };
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                return if self.saved_on_disk() { "Saved on disk" } else { "Downloading" };
            }
            if self.op.InterruptReason(&mut reason).is_ok() {
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                    return "Cancelled";
                }
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
                    return "Paused";
                }
            }
        }
        "Interrupted"
    }
    fn pending_action(&self, status: &str) -> Option<&'static str> {
        let (at, label) = self.pending.get()?;
        if at.elapsed().as_secs() < 2 && matches!(status, "Downloading" | "Paused") {
            return Some(label);
        }
        self.pending.set(None);
        None
    }
    fn control(&self, cmd: &str) -> Result<()> {
        let status = self.status();
        if self.pending_action(status).is_some() {
            return Ok(());
        }
        let mut resumable = windows::core::BOOL::default();
        let resume = matches!(status, "Paused" | "Interrupted")
            && unsafe { self.op.CanResume(&mut resumable) }.is_ok() && resumable.as_bool();
        let (result, label) = unsafe {
            match cmd {
                "cancel" if status == "Downloading" || status == "Paused" || resume =>
                    (self.op.Cancel(), "Cancelling"),
                "pause" if status == "Downloading" => (self.op.Pause(), "Pausing"),
                "resume" if resume => (self.op.Resume(), "Resuming"),
                _ => return Ok(()),
            }
        };
        let accepted = transfer_result(result)?;
        if self.status() == status {
            self.pending.set(Some((std::time::Instant::now(),
                if accepted { label } else { "Updating status" })));
        }
        Ok(())
    }
    fn summary(&self) -> serde_json::Value {
        let path = self.path().unwrap_or_default();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut total = 0;
        let mut bytes = 0;
        let mut resumable = windows::core::BOOL::default();
        unsafe {
            let _ = self.op.TotalBytesToReceive(&mut total);
            let _ = self.op.BytesReceived(&mut bytes);
            let _ = self.op.CanResume(&mut resumable);
        }
        let status = self.status();
        let review = if status != "Downloading" {
            self.last_progress.set(None);
            false
        } else if let Some((last, time)) = self.last_progress.get().filter(|(n, _)| *n == bytes) {
            time.elapsed().as_secs() >= if total > 0 && last >= total { 5 } else { 30 }
        } else {
            self.last_progress.set(Some((bytes, std::time::Instant::now())));
            false
        };
        serde_json::json!({"id":self.id,"name":name,"status":status,"review":review,"pending":self.pending_action(status),"total":total,"bytes":bytes,"resume":resumable.as_bool()})
    }
}

#[derive(Default)]
pub struct Downloads {
    // The WebView owns the lifetime of popup-initiated transfer callbacks.
    hosts: RefCell<Vec<(u64, WebView)>>,
    items: Rc<RefCell<VecDeque<Entry>>>,
}

impl Downloads {
    pub fn transferring(&self, source: u64) -> bool {
        self.items.borrow().iter().any(|e| e.source == source
            && matches!(e.status(), "Downloading" | "Paused"))
    }
    pub fn hold_popup(&self, source: u64, view: WebView) {
        if self.transferring(source) {
            self.hosts.borrow_mut().push((source, view));
        }
    }
    pub fn release_finished(&self) {
        self.hosts.borrow_mut().retain(|(id, _)| self.transferring(*id));
    }
    pub fn busy(&self) -> bool {
        self.items.borrow().iter().any(|d| {
            matches!(
                d.status(),
                "Downloading" | "Paused" | "Interrupted" | "Extracting"
            )
        })
    }
    pub fn prune_older_than(&self, now: u64, max_age_secs: u64) -> bool {
        let mut items = self.items.borrow_mut();
        let before = items.len();
        items.retain(|e| {
            matches!(e.status(), "Downloading" | "Paused" | "Extracting")
                || now.saturating_sub(e.recorded_at.load(Ordering::Relaxed)) < max_age_secs
        });
        items.len() != before
    }
    pub fn observe(
        &self,
        page: &WebView,
        proxy: Proxy,
        source: u64,
        private: bool,
        idm: Option<crate::extensions::idm::Handoff>,
        winrar: Option<crate::winrar::AutoExtract>,
        protection: Protection,
    ) -> Result<()> {
        let weak = Rc::downgrade(&self.items);
        let mut token = 0;
        unsafe {
            page.webview()
                .cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        if let (Some(args), Some(items)) = (args, weak.upgrade()) {
                            let started = SystemTime::now();
                            let op = args.DownloadOperation()?;
                            let mut total = 0i64;
                            let _ = op.TotalBytesToReceive(&mut total);
                            let mut raw = PWSTR::null();
                            let uri = if op.Uri(&mut raw).is_ok() {
                                webview2_com::take_pwstr(raw)
                            } else {
                                String::new()
                            };
                            let mut raw_path = PWSTR::null();
                            let file_path = if args.ResultFilePath(&mut raw_path).is_ok() {
                                webview2_com::take_pwstr(raw_path)
                            } else if op.ResultFilePath(&mut raw_path).is_ok() {
                                webview2_com::take_pwstr(raw_path)
                            } else {
                                String::new()
                            };
                            let name = PathBuf::from(&file_path)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            if protection.enabled() {
                                let mut raw = PWSTR::null();
                                let mime = if op.MimeType(&mut raw).is_ok() {
                                    webview2_com::take_pwstr(raw)
                                } else {
                                    String::new()
                                };
                                if risky_download(&name, &mime) {
                                    args.SetCancel(true)?;
                                    args.SetHandled(true)?;
                                    let _ = proxy.send_event(Msg::DownloadBlocked);
                                    return Ok(());
                                }
                            } else if idm.as_ref().is_some_and(|idm| idm.try_intercept(&uri, total)) {
                                args.SetCancel(true)?;
                                args.SetHandled(true)?;
                                return Ok(());
                            }
                            let extract = Arc::new(Mutex::new(ExtractState::Idle));
                            let recorded_at = Arc::new(AtomicU64::new(now_secs()));
                            {
                                let winrar = winrar.clone();
                                let extract_state = extract.clone();
                                let stamped = recorded_at.clone();
                                let notify = proxy.clone();
                                let protection = protection.clone();
                                let triggered = Arc::new(AtomicBool::new(false));
                                let mut state_token = 0;
                                let _ = op.add_StateChanged(
                                    &StateChangedEventHandler::create(Box::new(
                                        move |sender, _| {
                                            let Some(op) = sender else { return Ok(()) };
                                            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                                            if op.State(&mut state).is_err()
                                                || state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                                            {
                                                return Ok(());
                                            }
                                            stamped.store(now_secs(), Ordering::Relaxed);
                                            let _ = notify.send_event(Msg::DownloadUpdated);
                                            if state != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED
                                                || triggered.swap(true, Ordering::AcqRel)
                                            {
                                                return Ok(());
                                            }
                                            let Some(winrar) = winrar.as_ref().filter(|_| !protection.enabled()) else {
                                                return Ok(());
                                            };
                                            let mut raw = PWSTR::null();
                                            if op.ResultFilePath(&mut raw).is_err() {
                                                return Ok(());
                                            }
                                            let archive = PathBuf::from(webview2_com::take_pwstr(raw));
                                            let Some((backend, dest, delete_after)) =
                                                winrar.plan(&archive)
                                            else {
                                                return Ok(());
                                            };
                                            *extract_state.lock().unwrap() =
                                                ExtractState::Extracting;
                                            let _ = notify.send_event(Msg::DownloadUpdated);
                                            let out_state = extract_state.clone();
                                            let done_stamp = stamped.clone();
                                            let done_notify = notify.clone();
                                            std::thread::spawn(move || {
                                                let result = crate::winrar::extract(
                                                    &backend,
                                                    &archive,
                                                    &dest,
                                                    delete_after,
                                                );
                                                *out_state.lock().unwrap() = match result {
                                                    Ok(folder) => ExtractState::Extracted(folder),
                                                    Err(_) => ExtractState::Failed,
                                                };
                                                done_stamp.store(now_secs(), Ordering::Relaxed);
                                                let _ =
                                                    done_notify.send_event(Msg::DownloadUpdated);
                                            });
                                            Ok(())
                                        },
                                    )),
                                    &mut state_token,
                                );
                            }
                            let mut list = items.borrow_mut();
                            let id = NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed);
                            list.push_front(Entry {
                                source,
                                started,
                                disk: DiskCheck::default(),
                                last_progress: Cell::new(None),
                                pending: Cell::new(None),
                                id,
                                op,
                                extract,
                                recorded_at,
                            });
                            if list.len() > 30
                                && let Some(i) = list.iter().rposition(|e| {
                                    !matches!(e.status(), "Downloading" | "Paused" | "Extracting")
                                })
                            {
                                list.remove(i);
                            }
                            send(
                                &proxy,
                                "downloadStarted",
                                &serde_json::json!([source, private, id, name, total]).to_string(),
                            );
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
        }
        Ok(())
    }
    pub fn update(&self, ui: &WebView, action: &str) -> Result<()> {
        self.release_finished();
        if action == "clear" {
            self.items
                .borrow_mut()
                .retain(|e| matches!(e.status(), "Downloading" | "Paused" | "Extracting"));
        }
        if let Some(id) = action.strip_prefix("forget:") {
            let id: u64 = id.parse()?;
            self.items.borrow_mut().retain(|e| {
                e.id != id
                    || matches!(e.status(), "Downloading" | "Paused" | "Extracting")
                    || e.summary()["resume"] == true
            });
        }
        let items = self.items.borrow();
        if let Some((cmd, s)) = action.split_once(':').filter(|(cmd, _)| *cmd != "forget") {
            let id: u64 = s.parse()?;
            let e = items
                .iter()
                .find(|item| item.id == id)
                .ok_or("Download no longer available.")?;
            unsafe {
                match cmd {
                    "copy" | "name" => {
                        let text = if cmd == "copy" {
                            let mut raw = PWSTR::null();
                            e.op.Uri(&mut raw)?;
                            let uri = webview2_com::take_pwstr(raw);
                            if !crate::privacy::is_web(&uri) {
                                return Err("No shareable web link for this download.".into());
                            }
                            uri
                        } else {
                            e.path()?.file_name().unwrap_or_default().to_string_lossy().into_owned()
                        };
                        if !crate::privacy::copy_to_clipboard(&text) {
                            return Err("Could not copy to the clipboard.".into());
                        }
                    }
                    "cancel" | "pause" | "resume" => e.control(cmd)?,
                    "show" => {
                        let extracted = match &*e.extract.lock().unwrap() {
                            ExtractState::Extracted(dir) => Some(dir.clone()),
                            _ => None,
                        };
                        if let Some(dir) = extracted {
                            if !dir.is_absolute() || !dir.is_dir() {
                                return Err("Extracted folder moved or deleted.".into());
                            }
                            std::process::Command::new("explorer.exe").arg(dir).spawn()?;
                        } else if matches!(e.status(), "Complete" | "Saved on disk" | "Extract failed") {
                            let file = e.path()?;
                            if !file.is_absolute() || !file.is_file() {
                                return Err("File moved or deleted.".into());
                            }
                            std::process::Command::new("explorer.exe")
                                .arg("/select,")
                                .arg(file)
                                .spawn()?;
                        } else {
                            return Err("Download action unavailable.".into());
                        }
                    }
                    _ => return Err("Download action unavailable.".into()),
                }
            }
        }
        let rows = items.iter().map(Entry::summary).collect::<Vec<_>>();
        ui.evaluate_script(&format!(
            "updateDownloads({})",
            serde_json::to_string(&rows)?
        ))?;
        Ok(())
    }
}

#[cfg(test)]
pub fn verify(web: &WebView, ui: &WebView, proxy: Proxy, root: &std::path::Path) -> Result<()> {
    let downloads = Downloads::default();
    let path = root.join("naut-test.txt");
    test_destination(web, &path)?;
    downloads.observe(web, proxy, 1, false, None, None, Protection::new(true))?;
    web.evaluate_script(r#"(()=>{const a=document.createElement('a');a.download='naut-test.txt';a.href=URL.createObjectURL(new Blob(['sample'],{type:'text/plain'}));document.body.append(a);a.click()})()"#)?;
    for _ in 0..100 {
        let (tx, rx) = std::sync::mpsc::channel();
        web.evaluate_script_with_callback("1", move |_| {
            let _ = tx.send(());
        })?;
        webview2_com::wait_with_pump(rx)?;
        if downloads
            .items
            .borrow()
            .front()
            .is_some_and(|e| e.status() == "Complete")
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let id = downloads.items.borrow()[0].id;
    for cmd in ["cancel", "pause", "resume"] {
        downloads.update(ui, &format!("{cmd}:{id}"))?;
    }
    assert_eq!(std::fs::read_to_string(&path)?, "sample");
    ui.evaluate_script("toggleDownloads()")?;
    downloads.update(ui, "")?;
    let (tx, rx) = std::sync::mpsc::channel();
    ui.evaluate_script_with_callback(
        "document.querySelector('.downloadInfo')?.innerText",
        move |s| {
            let _ = tx.send(s);
        },
    )?;
    let text = webview2_com::wait_with_pump(rx)?;
    assert!(
        text.contains("naut-test.txt") && text.contains("Complete"),
        "{text}"
    );
    let old = now_secs().saturating_sub(crate::privacy::AUTO_CLEAR_SECS + 5);
    downloads.items.borrow()[0]
        .recorded_at
        .store(old, Ordering::Relaxed);
    assert!(downloads.prune_older_than(now_secs(), crate::privacy::AUTO_CLEAR_SECS));
    assert!(downloads.items.borrow().is_empty());
    downloads.update(ui, "clear")?;
    Ok(())
}

#[cfg(test)]
pub fn test_destination(web: &WebView, path: &std::path::Path) -> Result<()> {
    let target = windows::core::HSTRING::from(path);
    unsafe {
        let mut token = 0;
        web.webview()
            .cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        a.SetResultFilePath(&target)?;
                        a.SetHandled(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
    }
    Ok(())
}
