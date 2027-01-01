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
    BytesReceivedChangedEventHandler, DownloadStartingEventHandler,
    IsDefaultDownloadDialogOpenChangedEventHandler, Microsoft::Web::WebView2::Win32::*,
    StateChangedEventHandler,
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

/// Suppress WebView2's built-in Edge download flyout and disable SmartScreen
/// reputation prompts that stall or delete files behind that hidden dialog.
/// Naut manages download protection and download UI itself.
pub fn configure_downloads(page: &WebView) {
    unsafe {
        if let Ok(settings) = page.webview().Settings()
            && let Ok(reputation) = settings.cast::<ICoreWebView2Settings8>()
        {
            let _ = reputation.SetIsReputationCheckingRequired(false);
        }
    }
    suppress_default_dialog(page);
}

pub fn suppress_default_dialog(page: &WebView) {
    unsafe {
        if let Ok(wv9) = page.webview().cast::<ICoreWebView2_9>() {
            let _ = wv9.CloseDefaultDownloadDialog();
            let mut token = 0;
            let _ = wv9.add_IsDefaultDownloadDialogOpenChanged(
                &IsDefaultDownloadDialogOpenChangedEventHandler::create(Box::new(
                    move |sender, _| {
                        if let Some(view) = sender
                            && let Ok(wv9) = view.cast::<ICoreWebView2_9>()
                        {
                            let mut open = windows::core::BOOL::default();
                            if wv9.IsDefaultDownloadDialogOpen(&mut open).is_ok()
                                && open.as_bool()
                            {
                                let _ = wv9.CloseDefaultDownloadDialog();
                            }
                        }
                        Ok(())
                    },
                )),
                &mut token,
            );
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn display_name(file_path: &str, uri: &str) -> String {
    let from_path = PathBuf::from(file_path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if !from_path.is_empty() {
        return from_path;
    }
    if let Ok(parsed) = url::Url::parse(uri)
        && let Some(seg) = parsed.path_segments().and_then(|mut s| s.rfind(|p| !p.is_empty()))
    {
        return seg.to_owned();
    }
    String::from("Download")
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

// Popup and fast downloads can lose WebView2's BytesReceivedChanged / StateChanged
// notifications even after the runtime commits the final file to disk.
// Never infer completion from COM byte count alone; confirm on disk instead.
#[derive(Default)]
struct DiskCheck {
    next: Cell<Option<std::time::Instant>>,
    candidate: Cell<Option<(u64, SystemTime)>>,
    saved: Cell<bool>,
    confirmed_bytes: Cell<u64>,
}

impl DiskCheck {
    fn confirmed(&self, path: &std::path::Path, expected: u64, started: SystemTime) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        if !path.is_absolute()
            || path.to_string_lossy().starts_with(r"\\")
            || path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("crdownload"))
        {
            return false;
        }
        // When Content-Length is unknown (expected == 0), also ensure no matching
        // .crdownload temporary file is still sitting alongside the target.
        if expected == 0 {
            let mut cr = path.as_os_str().to_os_string();
            cr.push(".crdownload");
            if std::path::Path::new(&cr).exists() {
                self.candidate.set(None);
                return false;
            }
        }
        let stamp = (|| {
            let meta = path.symlink_metadata().ok()?;
            let len = meta.len();
            if !meta.is_file()
                || (expected > 0 && len != expected)
                || (expected == 0 && len == 0)
                || meta.created().ok()?.max(meta.modified().ok()?) < started
            {
                return None;
            }
            // Deny sharing only during this read-only check. Active writers,
            // scanners and pending renames must finish first.
            let file = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(path)
                .ok()?;
            let meta = file.metadata().ok()?;
            let len = meta.len();
            if (expected > 0 && len != expected) || (expected == 0 && len == 0) {
                return None;
            }
            Some((len, meta.modified().ok()?))
        })();
        let stable = self.candidate.replace(stamp) == stamp && stamp.is_some();
        if stable && let Some((len, _)) = stamp {
            self.confirmed_bytes.set(len);
        }
        self.saved.set(stable);
        stable
    }
}

fn live_disk_bytes(path: &std::path::Path, started: SystemTime) -> u64 {
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return 0;
    }
    let cutoff = started
        .checked_sub(std::time::Duration::from_secs(2))
        .unwrap_or(UNIX_EPOCH);
    let mut cr = path.as_os_str().to_os_string();
    cr.push(".crdownload");
    for candidate in [path, std::path::Path::new(&cr)] {
        if let Ok(meta) = candidate.symlink_metadata()
            && meta.is_file()
            && meta
                .created()
                .ok()
                .into_iter()
                .chain(meta.modified().ok())
                .max()
                .is_some_and(|t| t >= cutoff)
        {
            return meta.len();
        }
    }
    0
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
    assert_eq!(check.confirmed_bytes.get(), 3);
    // Also verify unknown Content-Length (expected == 0) waits for .crdownload removal.
    let unknown = DiskCheck::default();
    let cr = temp.path().join("example.zip.crdownload");
    std::fs::write(&cr, b"ab")?;
    assert!(!unknown.confirmed(&path, 0, started));
    assert!(!unknown.confirmed(&path, 0, started));
    std::fs::remove_file(&cr)?;
    assert!(!unknown.confirmed(&path, 0, started));
    assert!(unknown.confirmed(&path, 0, started));
    assert_eq!(unknown.confirmed_bytes.get(), 3);
    Ok(())
}

struct Transfer {
    // Dropping an earlier WebView2 operation during a retry can stop state
    // notifications for its replacement. Release these handles on completion.
    earlier: RefCell<Vec<ICoreWebView2DownloadOperation>>,
    started: SystemTime,
    fallback_path: PathBuf,
    initial_total: i64,
    disk: DiskCheck,
    pending: Cell<Option<(std::time::Instant, &'static str)>>,
    op: ICoreWebView2DownloadOperation,
    extract: Arc<Mutex<ExtractState>>,
    extract_triggered: Arc<AtomicBool>,
    winrar: Option<crate::winrar::AutoExtract>,
    protection: Protection,
    notify: Proxy,
}

enum EntryKind {
    Transfer(Box<Transfer>),
    Blocked,
    SentToIdm { total: i64 },
}

struct Entry {
    source: u64,
    id: u64,
    fallback_name: String,
    uri: String,
    kind: EntryKind,
    recorded_at: Arc<AtomicU64>,
}

// Interrupted is not necessarily terminal. Only ask WebView2 about resume
// support for failures, never for every completed item in the toolbar path.
fn keep_transfer(status: &str, can_resume: impl FnOnce() -> bool) -> bool {
    match status {
        "Downloading" | "Paused" | "Extracting" => true,
        "Interrupted" | "Network error" => can_resume(),
        _ => false,
    }
}

#[test]
fn clearing_history_keeps_resumable_transfers_only() {
    for status in ["Network error", "Interrupted"] {
        assert!(keep_transfer(status, || true));
        assert!(!keep_transfer(status, || false));
    }
    for status in ["Downloading", "Paused", "Extracting"] {
        assert!(keep_transfer(status, || unreachable!()));
    }
    for status in ["Complete", "Saved on disk", "Blocked", "Cancelled", "Stopped", "Extract failed"] {
        assert!(!keep_transfer(status, || unreachable!()));
    }
}

impl Entry {
    fn can_resume(&self, status: &str) -> bool {
        if !matches!(status, "Paused" | "Interrupted" | "Network error") {
            return false;
        }
        let Some(t) = self.transfer() else { return false };
        let mut flag = windows::core::BOOL::default();
        unsafe { t.op.CanResume(&mut flag) }.is_ok() && flag.as_bool()
    }
    fn unfinished(&self) -> bool {
        let status = self.status();
        keep_transfer(status, || self.can_resume(status))
    }
    fn transfer(&self) -> Option<&Transfer> {
        match &self.kind {
            EntryKind::Transfer(t) => Some(t),
            _ => None,
        }
    }
    fn path(&self) -> Result<PathBuf> {
        let Some(t) = self.transfer() else {
            return Err("Download has no local file.".into());
        };
        let mut path = PWSTR::null();
        if unsafe { t.op.ResultFilePath(&mut path) }.is_ok() {
            let live = PathBuf::from(webview2_com::take_pwstr(path));
            if !live.as_os_str().is_empty() {
                return Ok(live);
            }
        }
        if !t.fallback_path.as_os_str().is_empty() {
            return Ok(t.fallback_path.clone());
        }
        Err("Download path unavailable.".into())
    }
    fn maybe_start_extract(&self, archive: PathBuf) {
        let Some(t) = self.transfer() else {
            return;
        };
        if t.protection.enabled() || t.extract_triggered.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some((backend, dest, delete_after)) = t.winrar.as_ref().and_then(|w| w.plan(&archive))
        else {
            return;
        };
        *t.extract.lock().unwrap() = ExtractState::Extracting;
        let _ = t.notify.send_event(Msg::DownloadUpdated);
        let out_state = t.extract.clone();
        let done_stamp = self.recorded_at.clone();
        let done_notify = t.notify.clone();
        std::thread::spawn(move || {
            let result = crate::winrar::extract(&backend, &archive, &dest, delete_after);
            *out_state.lock().unwrap() = match result {
                Ok(folder) => ExtractState::Extracted(folder),
                Err(_) => ExtractState::Failed,
            };
            done_stamp.store(now_secs(), Ordering::Relaxed);
            let _ = done_notify.send_event(Msg::DownloadUpdated);
        });
    }
    fn saved_on_disk(&self) -> bool {
        let Some(t) = self.transfer() else {
            return false;
        };
        if t.disk.saved.get() {
            return true;
        }
        let now = std::time::Instant::now();
        if t.disk.next.get().is_some_and(|at| now < at) {
            return false;
        }
        t.disk
            .next
            .set(Some(now + std::time::Duration::from_millis(350)));
        let mut total = t.initial_total;
        unsafe {
            let mut live_total = 0i64;
            if t.op.TotalBytesToReceive(&mut live_total).is_ok() && live_total > 0 {
                total = live_total;
            }
        }
        let expected = total.max(0) as u64;
        let cutoff = t
            .started
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap_or(UNIX_EPOCH);
        let Ok(path) = self.path() else {
            return false;
        };
        if t.disk.confirmed(&path, expected, cutoff) {
            self.recorded_at.store(now_secs(), Ordering::Relaxed);
            self.maybe_start_extract(path);
            return true;
        }
        false
    }
    fn status(&self) -> &'static str {
        let t = match &self.kind {
            EntryKind::Transfer(t) => t,
            EntryKind::Blocked => return "Blocked",
            EntryKind::SentToIdm { .. } => return "Sent to IDM",
        };
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
        let extract_or = |fallback: &'static str| match *t.extract.lock().unwrap() {
            ExtractState::Extracting => "Extracting",
            ExtractState::Extracted(_) => "Extracted",
            ExtractState::Failed => "Extract failed",
            ExtractState::Idle => fallback,
        };
        unsafe {
            if t.op.State(&mut state).is_err() {
                t.earlier.borrow_mut().clear();
                return if t.disk.saved.get() {
                    extract_or("Saved on disk")
                } else {
                    "Stopped"
                };
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                t.earlier.borrow_mut().clear();
                return extract_or("Complete");
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                return if self.saved_on_disk() {
                    t.earlier.borrow_mut().clear();
                    extract_or("Saved on disk")
                } else {
                    "Downloading"
                };
            }
            if t.op.InterruptReason(&mut reason).is_ok() {
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                    t.earlier.borrow_mut().clear();
                    return "Cancelled";
                }
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
                    return "Paused";
                }
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_BLOCKED_BY_POLICY
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_SECURITY_CHECK_FAILED
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_MALICIOUS
                {
                    t.earlier.borrow_mut().clear();
                    return "Blocked";
                }
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_TIMEOUT
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_DISCONNECTED
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_SERVER_DOWN
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_INVALID_REQUEST
                {
                    return "Network error";
                }
            }
        }
        "Interrupted"
    }
    fn pending_action(&self, status: &str) -> Option<&'static str> {
        let t = self.transfer()?;
        let (at, label) = t.pending.get()?;
        if at.elapsed().as_secs() < 2 && matches!(status, "Downloading" | "Paused") {
            return Some(label);
        }
        t.pending.set(None);
        None
    }
    fn control(&self, cmd: &str) -> Result<()> {
        let Some(t) = self.transfer() else {
            return Ok(());
        };
        let status = self.status();
        if self.pending_action(status).is_some() {
            return Ok(());
        }
        let resume = self.can_resume(status);
        let (result, label) = unsafe {
            match cmd {
                "cancel" if status == "Downloading" || status == "Paused" || resume => {
                    (t.op.Cancel(), "Cancelling")
                }
                "pause" if status == "Downloading" => (t.op.Pause(), "Pausing"),
                "resume" if resume => (t.op.Resume(), "Resuming"),
                _ => return Ok(()),
            }
        };
        let accepted = transfer_result(result)?;
        if self.status() == status {
            t.pending.set(Some((
                std::time::Instant::now(),
                if accepted { label } else { "Updating status" },
            )));
        }
        Ok(())
    }
    fn name(&self) -> String {
        if let Ok(path) = self.path() {
            let live = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if !live.is_empty() {
                return live;
            }
        }
        self.fallback_name.clone()
    }
    fn uri(&self) -> Result<String> {
        if let Some(t) = self.transfer() {
            let mut raw = PWSTR::null();
            if unsafe { t.op.Uri(&mut raw) }.is_ok() {
                let live = webview2_com::take_pwstr(raw);
                if !live.is_empty() {
                    return Ok(live);
                }
            }
        }
        Ok(self.uri.clone())
    }
    fn progress(&self, status: &str, include_resume: bool) -> (i64, i64, bool) {
        match &self.kind {
            EntryKind::Transfer(t) => {
                let (mut total, mut bytes) = (t.initial_total, 0i64);
                unsafe {
                    let mut live_total = 0i64;
                    if t.op.TotalBytesToReceive(&mut live_total).is_ok() && live_total > 0 {
                        total = live_total;
                    }
                    let _ = t.op.BytesReceived(&mut bytes);
                }
                if t.disk.saved.get() {
                    let saved = t.disk.confirmed_bytes.get() as i64;
                    bytes = bytes.max(saved);
                    if total <= 0 && saved > 0 {
                        total = saved;
                    }
                } else if status == "Downloading"
                    && let Ok(path) = self.path()
                {
                    let disk_len = live_disk_bytes(&path, t.started) as i64;
                    if disk_len > bytes {
                        bytes = if total > 0 {
                            disk_len.min(total)
                        } else {
                            disk_len
                        };
                    }
                }
                (total, bytes, include_resume && self.can_resume(status))
            }
            EntryKind::Blocked => (0, 0, false),
            EntryKind::SentToIdm { total } => (*total, (*total).max(0), false),
        }
    }
    fn summary(&self) -> serde_json::Value {
        let name = self.name();
        let status = self.status();
        let (total, bytes, resumable) = self.progress(status,true);
        serde_json::json!({
            "id": self.id,
            "name": name,
            "status": status,
            "pending": self.pending_action(status),
            "total": total,
            "bytes": bytes,
            "resume": resumable
        })
    }
}

// Only the open downloads menu needs file names, actions and completed rows.
// The toolbar receives one value: null for idle, -1 for an unknown duration
// or a fraction in the same range the existing SVG ring uses.
#[derive(Default)]
struct Ring {
    active: bool,
    extracting: bool,
    bytes: u128,
    total: u128,
}
impl Ring {
    fn add(&mut self, status:&str, total:i64, bytes:i64) {
        if !matches!(status,"Downloading"|"Extracting") {return}
        self.active=true;
        self.extracting|=status=="Extracting";
        if total>0 {
            self.total+=total as u128;
            self.bytes+=bytes.clamp(0,total) as u128;
        }
    }
    fn fraction(&self)->Option<f64>{
        self.active.then(||if self.extracting||self.total==0{-1.0}
            else{(self.bytes as f64/self.total as f64).clamp(0.03,1.0)})
    }
}
#[test]
fn native_ring_uses_only_live_transfers(){
    let mut ring=Ring::default();
    ring.add("Complete",500,500);
    ring.add("Paused",500,250);
    assert_eq!(ring.fraction(),None);
    ring.add("Downloading",-1,123);
    assert_eq!(ring.fraction(),Some(-1.0));
    ring.add("Downloading",1000,0);
    assert_eq!(ring.fraction(),Some(0.03));
    ring.add("Downloading",1000,3000);
    assert_eq!(ring.fraction(),Some(0.5));
    ring.add("Extracting",1,1);
    assert_eq!(ring.fraction(),Some(-1.0));
}

#[derive(Default)]
pub struct Downloads {
    // The WebView owns the lifetime of popup-initiated transfer callbacks.
    hosts: RefCell<Vec<(u64, WebView)>>,
    items: Rc<RefCell<VecDeque<Entry>>>,
}

impl Downloads {
    pub fn transferring(&self, source: u64) -> bool {
        self.items.borrow().iter().any(|e| {
            if e.source != source { return false; }
            let status = e.status();
            status != "Extracting" && keep_transfer(status, || e.can_resume(status))
        })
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
        self.items.borrow().iter().any(Entry::unfinished)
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
        suppress_default_dialog(page);
        let weak = Rc::downgrade(&self.items);
        let mut token = 0;
        unsafe {
            page.webview()
                .cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        // Always suppress WebView2's built-in grey Edge download popup;
                        // Naut's own Downloads menu is the single download UI.
                        args.SetHandled(true)?;
                        let Some(items) = weak.upgrade() else {
                            return Ok(());
                        };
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
                        // This download can only fail, so install through Naut instead.
                        if let Some(id) = crate::extensions::store::disabled_install(&uri) {
                            args.SetCancel(true)?;
                            let _ = proxy.send_event(Msg::StoreRequest(source, id));
                            return Ok(());
                        }
                        let mut raw_path = PWSTR::null();
                        let file_path = if args.ResultFilePath(&mut raw_path).is_ok() {
                            webview2_com::take_pwstr(raw_path)
                        } else if op.ResultFilePath(&mut raw_path).is_ok() {
                            webview2_com::take_pwstr(raw_path)
                        } else {
                            String::new()
                        };
                        let name = display_name(&file_path, &uri);
                        let push_entry = |list: &mut VecDeque<Entry>, entry: Entry| {
                            list.push_front(entry);
                            if list.len() > 30
                                && let Some(i) = list.iter().rposition(|e| !e.unfinished())
                            {
                                list.remove(i);
                            }
                        };
                        if protection.enabled() {
                            let mut raw = PWSTR::null();
                            let mime = if op.MimeType(&mut raw).is_ok() {
                                webview2_com::take_pwstr(raw)
                            } else {
                                String::new()
                            };
                            if risky_download(&name, &mime) {
                                args.SetCancel(true)?;
                                let id = NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed);
                                push_entry(
                                    &mut items.borrow_mut(),
                                    Entry {
                                        source,
                                        id,
                                        fallback_name: name.clone(),
                                        uri,
                                        kind: EntryKind::Blocked,
                                        recorded_at: Arc::new(AtomicU64::new(now_secs())),
                                    },
                                );
                                let _ = proxy.send_event(Msg::DownloadBlocked);
                                send(
                                    &proxy,
                                    "downloadStarted",
                                    &serde_json::json!([source, private, id, name, total])
                                        .to_string(),
                                );
                                return Ok(());
                            }
                        } else if idm.as_ref().is_some_and(|idm| idm.try_intercept(&uri, total)) {
                            args.SetCancel(true)?;
                            let id = NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed);
                            push_entry(
                                &mut items.borrow_mut(),
                                Entry {
                                    source,
                                    id,
                                    fallback_name: name.clone(),
                                    uri,
                                    kind: EntryKind::SentToIdm { total },
                                    recorded_at: Arc::new(AtomicU64::new(now_secs())),
                                },
                            );
                            send(
                                &proxy,
                                "downloadStarted",
                                &serde_json::json!([source, private, id, name, total]).to_string(),
                            );
                            return Ok(());
                        }
                        // A retry can supply a new operation while the previous
                        // one still reports Downloading. Keep the row, replace
                        // its controls, and never merge by URL or filename alone.
                        let destination = PathBuf::from(&file_path);
                        let retry = items.borrow().iter().find_map(|entry| {
                            let previous = entry.transfer()?;
                            if entry.source != source || entry.uri != uri || uri.is_empty()
                                || !destination.is_absolute()
                                || previous.fallback_path != destination
                                || entry.path().ok().as_ref() != Some(&destination)
                            {
                                return None;
                            }
                            let status = entry.status();
                            if status == "Extracting" || !keep_transfer(status, || entry.can_resume(status)) {
                                return None;
                            }
                            Some((entry.id, previous.started, previous.extract_triggered.clone()))
                        });
                        let extract = Arc::new(Mutex::new(ExtractState::Idle));
                        let replacing = retry.is_some();
                        let (id, started, extract_triggered) = retry.unwrap_or_else(|| (
                            NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed),
                            started,
                            Arc::new(AtomicBool::new(false)),
                        ));
                        let recorded_at = Arc::new(AtomicU64::new(now_secs()));
                        {
                            let notify_bytes = proxy.clone();
                            let last_notify = Arc::new(AtomicU64::new(0));
                            let mut bytes_token = 0;
                            let _ = op.add_BytesReceivedChanged(
                                &BytesReceivedChangedEventHandler::create(Box::new(move |_, _| {
                                    let now = now_ms();
                                    let prev = last_notify.load(Ordering::Relaxed);
                                    if now.saturating_sub(prev) >= 200
                                        && last_notify
                                            .compare_exchange(
                                                prev,
                                                now,
                                                Ordering::Relaxed,
                                                Ordering::Relaxed,
                                            )
                                            .is_ok()
                                    {
                                        let _ = notify_bytes.send_event(Msg::DownloadUpdated);
                                    }
                                    Ok(())
                                })),
                                &mut bytes_token,
                            );
                        }
                        {
                            let winrar = winrar.clone();
                            let extract_state = extract.clone();
                            let stamped = recorded_at.clone();
                            let notify = proxy.clone();
                            let protection = protection.clone();
                            let triggered = extract_triggered.clone();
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
                                        let Some(winrar) =
                                            winrar.as_ref().filter(|_| !protection.enabled())
                                        else {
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
                                        *extract_state.lock().unwrap() = ExtractState::Extracting;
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
                                            let _ = done_notify.send_event(Msg::DownloadUpdated);
                                        });
                                        Ok(())
                                    },
                                )),
                                &mut state_token,
                            );
                        }
                        let entry = Entry {
                            source,
                            id,
                            fallback_name: name.clone(),
                            uri,
                            kind: EntryKind::Transfer(Box::new(Transfer {
                                earlier: RefCell::new(Vec::new()),
                                started,
                                fallback_path: destination,
                                initial_total: total,
                                disk: DiskCheck::default(),
                                pending: Cell::new(None),
                                op,
                                extract,
                                extract_triggered,
                                winrar: winrar.clone(),
                                protection: protection.clone(),
                                notify: proxy.clone(),
                            })),
                            recorded_at,
                        };
                        if replacing && let Some(old) = items.borrow_mut().iter_mut().find(|row| row.id == id) {
                            if let (Some(prior), Some(next)) = (old.transfer(), entry.transfer()) {
                                let mut ops = prior.earlier.take();
                                ops.push(prior.op.clone());
                                next.earlier.replace(ops);
                            }
                            *old = entry;
                            let _ = proxy.send_event(Msg::DownloadUpdated);
                            return Ok(());
                        }
                        push_entry(&mut items.borrow_mut(), entry);
                        send(
                            &proxy,
                            "downloadStarted",
                            &serde_json::json!([source, private, id, name, total]).to_string(),
                        );
                        Ok(())
                    })),
                    &mut token,
                )?;
        }
        Ok(())
    }
    pub fn update_ring(&self, ui:&WebView)->Result<()> {
        let mut ring=Ring::default();
        for e in self.items.borrow().iter(){
            let status=e.status();
            if matches!(status,"Downloading"|"Extracting"){
                let (total,bytes,_)=e.progress(status,false);
                ring.add(status,total,bytes);
            }
        }
        ui.evaluate_script(&format!("updateDownloadRing({})",serde_json::to_string(&ring.fraction())?))?;
        Ok(())
    }
    pub fn update(&self, ui: &WebView, action: &str) -> Result<()> {
        self.release_finished();
        if action == "clear" {
            self.items
                .borrow_mut()
                .retain(Entry::unfinished);
        }
        if let Some(id) = action.strip_prefix("forget:") {
            let id: u64 = id.parse()?;
            self.items.borrow_mut().retain(|e| e.id != id || e.unfinished());
        }
        if let Some(id) = action.strip_prefix("delete:") {
            let id: u64 = id.parse()?;
            let target = {
                let items = self.items.borrow();
                let e = items
                    .iter()
                    .find(|item| item.id == id)
                    .ok_or("Download no longer available.")?;
                if !matches!(
                    e.status(),
                    "Complete" | "Saved on disk" | "Extracted" | "Extract failed"
                ) {
                    return Err("Only finished downloads can be deleted.".into());
                }
                e.path()?
            };
            if !target.is_absolute() || target.to_string_lossy().starts_with(r"\\") {
                return Err("Could not delete this download path.".into());
            }
            if target.is_file() {
                std::fs::remove_file(&target)
                    .map_err(|_| "Could not delete file (it may be open in another app).")?;
            }
            self.items.borrow_mut().retain(|e| e.id != id);
        }
        let items = self.items.borrow();
        if let Some((cmd, s)) = action
            .split_once(':')
            .filter(|(cmd, _)| !matches!(*cmd, "forget" | "delete"))
        {
            let id: u64 = s.parse()?;
            let e = items
                .iter()
                .find(|item| item.id == id)
                .ok_or("Download no longer available.")?;
            match cmd {
                "copy" | "name" => {
                    let text = if cmd == "copy" {
                        let uri = e.uri()?;
                        if !crate::privacy::is_web(&uri) {
                            return Err("No shareable web link for this download.".into());
                        }
                        uri
                    } else {
                        e.name()
                    };
                    if !crate::privacy::copy_to_clipboard(ui.hwnd(), &text) {
                        return Err("Could not copy to the clipboard.".into());
                    }
                }
                "cancel" | "pause" | "resume" => e.control(cmd)?,
                "show" => {
                    let extracted = e.transfer().and_then(|t| match &*t.extract.lock().unwrap() {
                        ExtractState::Extracted(dir) => Some(dir.clone()),
                        _ => None,
                    });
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
        let rows = items.iter().map(Entry::summary).collect::<Vec<_>>();
        let mut ring=Ring::default();
        for row in &rows {
            ring.add(row["status"].as_str().unwrap_or(""),row["total"].as_i64().unwrap_or(0),
                     row["bytes"].as_i64().unwrap_or(0));
        }
        ui.evaluate_script(&format!(
            "updateDownloads({},{})",
            serde_json::to_string(&rows)?,serde_json::to_string(&ring.fraction())?
        ))?;
        Ok(())
    }
}

#[cfg(test)]
pub fn verify(web: &WebView, ui: &WebView, proxy: Proxy, root: &std::path::Path) -> Result<()> {
    let downloads = Downloads::default();
    let path = root.join("naut-test.txt");
    // Redirect downloads into `root` while preserving their filename, without
    // setting `Handled` so `Downloads::observe` itself is tested for hiding
    // WebView2's built-in download dialog.
    let dir = root.to_path_buf();
    unsafe {
        let mut token = 0;
        web.webview()
            .cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut raw = PWSTR::null();
                        let name = if a.ResultFilePath(&mut raw).is_ok() {
                            PathBuf::from(webview2_com::take_pwstr(raw))
                                .file_name()
                                .map(|n| n.to_os_string())
                        } else {
                            None
                        };
                        let dest = dir.join(name.unwrap_or_else(|| "naut-test.txt".into()));
                        a.SetResultFilePath(&windows::core::HSTRING::from(dest.as_path()))?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
    }
    downloads.observe(web, proxy, 1, false, None, None, Protection::new(true))?;
    // Verify observe() itself sets args.Handled(true) (not test_destination).
    let handled_by_observe = Arc::new(AtomicBool::new(false));
    {
        let flag = handled_by_observe.clone();
        let mut token = 0;
        unsafe {
            web.webview().cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut handled = windows::core::BOOL::default();
                        if a.Handled(&mut handled).is_ok() && handled.as_bool() {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
    }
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
    assert!(
        handled_by_observe.load(Ordering::Relaxed),
        "Downloads::observe must set args.SetHandled(true) to hide the default WebView2 download dialog"
    );
    unsafe {
        let mut dialog_open = windows::core::BOOL::default();
        if let Ok(wv9) = web.webview().cast::<ICoreWebView2_9>()
            && wv9.IsDefaultDownloadDialogOpen(&mut dialog_open).is_ok()
        {
            assert!(
                !dialog_open.as_bool(),
                "WebView2 default download dialog must stay closed"
            );
        }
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
    // Verify the Delete file button removes the downloaded file from disk and from the list.
    downloads.update(ui, &format!("delete:{id}"))?;
    assert!(!path.exists(), "delete action must remove downloaded file from disk");
    assert!(
        downloads.items.borrow().iter().all(|e| e.id != id),
        "delete action must remove entry from downloads list"
    );
    // Also verify a risky download is cancelled without opening the default dialog
    // and still appears cleanly in Naut's own Downloads menu as Blocked.
    // Navigate to a fresh document so Chromium's per-document multi-download throttle
    // allows a second programmatic download.
    let before_count = downloads.items.borrow().len();
    unsafe {
        web.webview().NavigateToString(windows::core::w!(
            r#"<!doctype html><script>window.onload=()=>{const a=document.createElement('a');a.download='risky.exe';a.href=URL.createObjectURL(new Blob(['mz'],{type:'application/x-msdownload'}));document.body.append(a);a.click()}</script>"#
        ))?;
    }
    for _ in 0..80 {
        let (tx, rx) = std::sync::mpsc::channel();
        web.evaluate_script_with_callback("1", move |_| {
            let _ = tx.send(());
        })?;
        webview2_com::wait_with_pump(rx)?;
        if downloads.items.borrow().len() > before_count {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert_eq!(
        downloads.items.borrow().front().map(|e| e.status()),
        Some("Blocked"),
        "risky download must be recorded as Blocked in Naut's Downloads menu"
    );
    assert!(
        !root.join("risky.exe").exists(),
        "blocked risky download must not be written to disk"
    );
    unsafe {
        let mut dialog_open = windows::core::BOOL::default();
        if let Ok(wv9) = web.webview().cast::<ICoreWebView2_9>()
            && wv9.IsDefaultDownloadDialogOpen(&mut dialog_open).is_ok()
        {
            assert!(
                !dialog_open.as_bool(),
                "WebView2 default download dialog must stay closed for blocked downloads"
            );
        }
    }
    // Resizing the hidden test window can dismiss popups asynchronously.
    ui.evaluate_script("if(!document.querySelector('#downloadsMenu'))toggleDownloads()")?;
    downloads.update(ui, "")?;
    let (tx, rx) = std::sync::mpsc::channel();
    ui.evaluate_script_with_callback(
        "document.querySelector('.downloadInfo')?.innerText",
        move |s| {
            let _ = tx.send(s);
        },
    )?;
    let blocked_text = webview2_com::wait_with_pump(rx)?;
    assert!(
        blocked_text.contains("Blocked"),
        "blocked download row missing: {blocked_text}"
    );
    let old = now_secs().saturating_sub(crate::privacy::AUTO_CLEAR_SECS + 5);
    for entry in downloads.items.borrow().iter() {
        entry.recorded_at.store(old, Ordering::Relaxed);
    }
    assert!(downloads.prune_older_than(now_secs(), crate::privacy::AUTO_CLEAR_SECS));
    assert!(downloads.items.borrow().is_empty());
    downloads.update(ui, "clear")?;
    let (tx, rx) = std::sync::mpsc::channel();
    ui.evaluate_script_with_callback(
        "document.querySelector('#downloadsMenu .emptyMenu')?.innerText || ''",
        move |s| {
            let _ = tx.send(s);
        },
    )?;
    let empty_text = webview2_com::wait_with_pump(rx)?;
    assert!(
        empty_text.contains("No downloads in this window"),
        "clearing downloads must restore empty state: {empty_text}"
    );
    ui.evaluate_script("closeMenu()")?;
    Ok(())
}

#[cfg(test)]
pub fn verify_popup_redirect(
    ui: &WebView,
    parent: &tao::window::Window,
    proxy: Proxy,
    root: &std::path::Path,
) -> Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    use wry::{WebViewBuilder, WebViewBuilderExtWindows};

    let server = TcpListener::bind("127.0.0.1:0")?;
    server.set_nonblocking(true)?;
    let addr = server.local_addr()?;
    let payload = vec![b'A'; 512 * 1024];
    let expected_len = payload.len();
    let srv = std::thread::spawn(move || {
        let mut served_file = false;
        for _ in 0..250 {
            if let Ok((mut stream, _)) = server.accept() {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.starts_with("GET /redirect ") {
                    let resp = format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/fast.exe\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else if req.starts_with("GET /fast.exe ") {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"fast.exe\"\r\nContent-Length: {expected_len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&payload);
                    served_file = true;
                    break;
                }
            } else {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        served_file
    });

    let (ready, loaded) = std::sync::mpsc::channel();
    let host = WebViewBuilder::new()
        .with_environment(ui.environment())
        .with_incognito(true)
        .with_visible(false)
        .with_ipc_handler(move |_| { let _ = ready.send(()); })
        .with_html("<!doctype html><body>host<script>window.ipc.postMessage('ready')</script></body>")
        .build_as_child(parent)?;
    // Execute the click in the loaded document, never in the initial about:blank.
    webview2_com::wait_with_pump(loaded)?;
    let popups = crate::popups::Popups::default();
    popups.observe(&host, 1, proxy.clone(), Default::default())?;

    let pump = || -> Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        ui.evaluate_script_with_callback("1", move |_| {
            let _ = tx.send(());
        })?;
        webview2_com::wait_with_pump(rx)?;
        std::thread::sleep(std::time::Duration::from_millis(25));
        Ok(())
    };

    // Open a target="_blank" link that 302-redirects to a fast .exe download (like GitHub raw)
    host.evaluate_script(&format!(
        r#"(()=>{{const a=document.createElement('a');a.href='http://{addr}/redirect';a.target='_blank';document.body.append(a);a.click()}})()"#
    ))?;

    let mut request = None;
    for _ in 0..100 {
        pump()?;
        if let Some(r) = popups.take_request_for_test() {
            request = Some(r);
            break;
        }
    }
    let request = request.ok_or("popup request did not arrive")?;
    let child = WebViewBuilder::new()
        .with_environment(ui.environment())
        .with_incognito(true)
        .with_visible(false)
        .build_as_child(parent)?;
    configure_downloads(&child);
    let target = root.join("fast.exe");
    test_destination(&child, &target)?;
    let list = Downloads::default();
    list.observe(&child, proxy, 2, false, None, None, Protection::new(false))?;
    request.attach(&child)?;
    drop(request);

    let mut finished_summary = None;
    for _ in 0..160 {
        pump()?;
        if let Some(entry) = list.items.borrow().front() {
            let summary = entry.summary();
            let status = summary["status"].as_str().unwrap_or("");
            if matches!(status, "Complete" | "Saved on disk") {
                finished_summary = Some(summary);
                break;
            }
        }
    }
    let served = srv.join().unwrap_or(false);
    assert!(served, "test HTTP server never served /fast.exe");
    let summary = finished_summary.ok_or("fast popup redirect download stayed stuck")?;
    assert_eq!(
        summary["bytes"].as_i64(),
        Some(expected_len as i64),
        "completed popup download must report full bytes: {summary}"
    );
    assert_eq!(std::fs::metadata(&target)?.len() as usize, expected_len);
    Ok(())
}

#[test]
#[ignore = "interrupt and resume a loopback download in a disposable WebView2 profile"]
fn interrupted_transfer_survives_clear() -> Result<()> {
    use std::{io::{Read, Write}, net::TcpListener, time::{Duration, Instant}};
    use tao::{event_loop::EventLoopBuilder, platform::windows::EventLoopBuilderExtWindows, window::WindowBuilder};
    use wry::{WebContext, WebViewBuilder};
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("resume.txt");
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let mut ctx = WebContext::new(Some(temp.path().join("Runtime")));
    let web = WebViewBuilder::new_with_web_context(&mut ctx).with_visible(false).build_as_child(&parent)?;
    test_destination(&web, &target)?;
    let list = Downloads::default();
    list.observe(&web, events.create_proxy(), 1, false, None, None, Protection::new(true))?;
    let server = TcpListener::bind("127.0.0.1:0")?;
    server.set_nonblocking(true)?;
    let addr = server.local_addr()?;
    let allow_finish = Arc::new(AtomicBool::new(false));
    let ready = allow_finish.clone();
    const SIZE: usize = 512 * 1024;
    let worker = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(20);
        let content = vec![b'Q'; SIZE];
        while Instant::now() < until {
            let Ok((mut socket, _)) = server.accept() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            let _ = socket.set_nonblocking(false);
            let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buffer = [0; 4096];
            let n = socket.read(&mut buffer).unwrap_or(0);
            let headers = String::from_utf8_lossy(&buffer[..n]).to_ascii_lowercase();
            if !headers.starts_with("get /resume.txt ") { continue; }
            let start = headers.lines().find_map(|line| line.strip_prefix("range: bytes="))
                .and_then(|v| v.split_once('-')?.0.parse::<usize>().ok()).unwrap_or(0);
            if start >= SIZE { continue; }
            let finish = ready.load(Ordering::Relaxed);
            let response = if start == 0 { "200 OK".into() } else {
                format!("206 Partial Content\r\nContent-Range: bytes {start}-{}/{SIZE}", SIZE - 1)
            };
            let _ = write!(socket, "HTTP/1.1 {response}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"test\"\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=\"resume.txt\"\r\nConnection: close\r\n\r\n", SIZE - start);
            let end = if finish { SIZE } else { (start + 32768).min(SIZE - 1) };
            if socket.write_all(&content[start..end]).is_ok() && finish { return Some(start); }
        }
        None
    });
    web.load_url(&format!("http://{addr}/resume.txt"))?;
    let mut resumed = false;
    let mut original_id = None;
    let until = Instant::now() + Duration::from_secs(18);
    while Instant::now() < until {
        let (tx, rx) = std::sync::mpsc::channel();
        web.evaluate_script_with_callback("1", move |_| { let _ = tx.send(()); })?;
        webview2_com::wait_with_pump(rx)?;
        let summary = list.items.borrow().front().map(Entry::summary);
        if let Some(row) = summary {
            assert_eq!(*original_id.get_or_insert(row["id"].as_u64().unwrap()), row["id"]);
            if !resumed && row["resume"] == true {
                list.update(&web, "clear")?;
                assert!(list.transferring(1) && list.busy());
                let rows: Vec<_> = list.items.borrow().iter().map(Entry::summary).collect();
                assert_eq!(rows.len(), 1, "unexpected attempts {rows:?}");
                allow_finish.store(true, Ordering::Relaxed);
                list.update(&web, &format!("resume:{}", row["id"]))?;
                resumed = true;
            } else if resumed && row["status"] == "Complete" {
                assert!(worker.join().unwrap().is_some_and(|start| start > 0));
                assert_eq!(list.items.borrow().len(), 1);
                assert!(list.items.borrow()[0].transfer().unwrap().earlier.borrow().is_empty());
                assert_eq!(std::fs::read(&target)?, vec![b'Q'; SIZE]);
                list.update(&web, "clear")?;
                assert!(list.items.borrow().is_empty());
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(35));
    }
    Err(format!("Download failed to resume: {:?}", list.items.borrow().front().map(Entry::summary)).into())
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
                    }
                    Ok(())
                })),
                &mut token,
            )?;
    }
    Ok(())
}
