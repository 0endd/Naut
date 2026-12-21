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

struct Entry {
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
    fn status(&self) -> &'static str {
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
        unsafe {
            if self.op.State(&mut state).is_err() {
                return "Stopped";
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
                return "Downloading";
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
        serde_json::json!({"id":self.id,"name":name,"status":self.status(),"total":total,"bytes":bytes,"resume":resumable.as_bool()})
    }
}

#[derive(Default)]
pub struct Downloads {
    items: Rc<RefCell<VecDeque<Entry>>>,
}

impl Downloads {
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
                            let id = list.front().map_or(1, |x| x.id + 1);
                            list.push_front(Entry {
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
        if action == "clear" {
            self.items
                .borrow_mut()
                .retain(|e| matches!(e.status(), "Downloading" | "Paused" | "Extracting"));
        }
        let items = self.items.borrow();
        if let Some((cmd, s)) = action.split_once(':') {
            let id: u64 = s.parse()?;
            let e = items
                .iter()
                .find(|item| item.id == id)
                .ok_or("Download no longer available.")?;
            unsafe {
                match cmd {
                    "cancel" => e.op.Cancel()?,
                    "pause" => e.op.Pause()?,
                    "resume" => e.op.Resume()?,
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
                        } else if matches!(e.status(), "Complete" | "Extract failed") {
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
