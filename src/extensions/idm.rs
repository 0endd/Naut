//! Hand off downloads over 500 MB (and user-selected links) to the installed IDM app.
//! The legacy IDM Chromium extension is explicitly kept disabled so it cannot hijack smaller downloads.
use super::*;

pub const MIN_SIZE_MB: u64 = 500;
pub const MIN_SIZE_BYTES: u64 = MIN_SIZE_MB * 1024 * 1024;

// Known IDM Chromium extension IDs, retained only so we can disable any copy
// that was previously persisted inside a SavedProfile.
const LEGACY_IDS: [&str; 2] = [
    "ngpampappnmepgilojfohadhhmbhlaek",
    "llbjbkhnmlidjebalopleeepgdfgcpec",
];

fn install_dir() -> Option<PathBuf> {
    if let Ok(key) =
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\DownloadManager")
        && let Ok(raw) = key.get_value::<String, _>("ExePath")
    {
        let exe = PathBuf::from(raw);
        if exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("idman.exe"))
            && exe.is_file()
            && let Some(dir) = exe.parent()
        {
            return Some(dir.to_owned());
        }
    }
    ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("Internet Download Manager"))
        .find(|dir| dir.join("IDMan.exe").is_file())
}

pub fn is_idm(id: &str) -> bool {
    LEGACY_IDS.contains(&id)
}

pub fn should_use_idm(enabled: bool, url: &str, total_bytes: i64, min_bytes: u64) -> bool {
    enabled
        && crate::privacy::is_web(url)
        && (min_bytes == 0 || (total_bytes > 0 && (total_bytes as u64) > min_bytes))
}

#[derive(Clone)]
pub struct Handoff {
    active: std::rc::Rc<std::cell::Cell<bool>>,
    exe: Option<PathBuf>,
    min_bytes: std::rc::Rc<std::cell::Cell<u64>>,
}

impl Handoff {
    pub fn try_intercept(&self, url: &str, total_bytes: i64) -> bool {
        if !should_use_idm(self.active.get(), url, total_bytes, self.min_bytes.get()) {
            return false;
        }
        // IDM connects by itself and would reveal the real address.
        if crate::tor::direct_traffic_blocked() {
            return false;
        }
        let Some(exe) = &self.exe else {
            return false;
        };
        if !exe.is_file() {
            return false;
        }
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        std::process::Command::new(exe)
            .arg("/d")
            .arg(parsed.as_str())
            .spawn()
            .is_ok()
    }
}

pub struct Module {
    handle: Option<(ICoreWebView2BrowserExtension, String)>,
    active: std::rc::Rc<std::cell::Cell<bool>>,
    min_bytes: std::rc::Rc<std::cell::Cell<u64>>,
    directory: Option<PathBuf>,
}

impl Default for Module {
    fn default() -> Self {
        Self {
            handle: None,
            active: std::rc::Rc::new(std::cell::Cell::new(false)),
            min_bytes: std::rc::Rc::new(std::cell::Cell::new(MIN_SIZE_BYTES)),
            directory: None,
        }
    }
}

impl Module {
    pub fn attach(&mut self, ext: ICoreWebView2BrowserExtension, id: String) {
        let _ = set_ext_enabled(&ext, false);
        self.handle = Some((ext, id));
    }

    pub fn available(&self) -> bool {
        self.directory.is_some()
    }
    pub fn enabled(&self) -> bool {
        self.active.get()
    }
    pub fn set_min_mb(&self, mb: u32) {
        self.min_bytes.set((mb as u64) * 1024 * 1024);
    }
    pub fn runtime_id(&self) -> Option<String> {
        None
    }
    pub fn handoff(&self) -> Handoff {
        Handoff {
            active: self.active.clone(),
            exe: self.directory.as_ref().map(|d| d.join("IDMan.exe")),
            min_bytes: self.min_bytes.clone(),
        }
    }

    pub fn start(&mut self, page: &WebView, root: &Path, enabled: bool, min_mb: u32) -> Result<()> {
        self.directory = install_dir();
        self.set_min_mb(min_mb);
        self.set(page, root, enabled && self.available())
    }

    pub fn set(&mut self, _page: &WebView, _root: &Path, enable: bool) -> Result<()> {
        if let Some((ext, _)) = &self.handle {
            let _ = set_ext_enabled(ext, false);
        }
        if enable && !self.available() {
            return Err("Install IDM first.".into());
        }
        self.active.set(enable && self.available());
        Ok(())
    }

    pub fn observe_links(&self, page: &WebView, proxy: crate::Proxy) -> Result<()> {
        if !self.available() {
            return Ok(());
        }
        let active = self.active.clone();
        let env = page.environment().cast::<ICoreWebView2Environment9>()?;
        let mut token = 0;
        unsafe {
            page.webview()
                .cast::<ICoreWebView2_11>()?
                .add_ContextMenuRequested(
                    &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(
                        move |_, args| {
                            let Some(args) = args.filter(|_| active.get()) else {
                                return Ok(());
                            };
                            let target = args.ContextMenuTarget()?;
                            let mut linked = windows::core::BOOL::default();
                            target.HasLinkUri(&mut linked)?;
                            if !linked.as_bool() {
                                return Ok(());
                            }
                            let mut raw = windows::core::PWSTR::null();
                            target.LinkUri(&mut raw)?;
                            let url = webview2_com::take_pwstr(raw);
                            if !crate::privacy::is_web(&url) {
                                return Ok(());
                            }
                            let items = args.MenuItems()?;
                            let mut count = 0;
                            items.Count(&mut count)?;
                            for i in 0..count {
                                let mut label = windows::core::PWSTR::null();
                                if items.GetValueAtIndex(i)?.Label(&mut label).is_ok()
                                    && webview2_com::take_pwstr(label).contains("IDM")
                                {
                                    return Ok(());
                                }
                            }
                            let cmd = env.CreateContextMenuItem(
                                windows::core::w!("Download with IDM"),
                                None,
                                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                            )?;
                            let proxy = proxy.clone();
                            let mut token = 0;
                            cmd.add_CustomItemSelected(
                                &webview2_com::CustomItemSelectedEventHandler::create(Box::new(
                                    move |_, _| {
                                        crate::send(&proxy, "idmDownload", &url);
                                        Ok(())
                                    },
                                )),
                                &mut token,
                            )?;
                            items.InsertValueAtIndex(count, &cmd)
                        },
                    )),
                    &mut token,
                )?;
        }
        Ok(())
    }

    pub fn download(&self, url: &str) -> Result<()> {
        if !self.enabled() || !crate::privacy::is_web(url) {
            return Err("IDM needs an HTTP or HTTPS link.".into());
        }
        let url = url::Url::parse(url)?;
        let exe = self
            .directory
            .as_ref()
            .ok_or("IDM unavailable.")?
            .join("IDMan.exe");
        // A user-selected link only. Preserve IDM's confirmation dialog.
        std::process::Command::new(exe)
            .arg("/d")
            .arg(url.as_str())
            .spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::{
        event_loop::EventLoopBuilder, platform::windows::EventLoopBuilderExtWindows,
        window::WindowBuilder,
    };
    use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows};

    #[test]
    fn only_uses_idm_strictly_over_threshold_for_web_urls() {
        let url = "https://example.org/archive.zip";
        assert!(!should_use_idm(true, url, 0, MIN_SIZE_BYTES));
        assert!(!should_use_idm(true, url, -1, MIN_SIZE_BYTES));
        assert!(!should_use_idm(true, url, 1024, MIN_SIZE_BYTES));
        assert!(!should_use_idm(
            true,
            url,
            (499 * 1024 * 1024) as i64,
            MIN_SIZE_BYTES
        ));
        assert!(!should_use_idm(true, url, MIN_SIZE_BYTES as i64, MIN_SIZE_BYTES));
        assert!(should_use_idm(
            true,
            url,
            (MIN_SIZE_BYTES + 1) as i64,
            MIN_SIZE_BYTES
        ));
        assert!(should_use_idm(
            true,
            url,
            2i64 * 1024 * 1024 * 1024,
            MIN_SIZE_BYTES
        ));
        // 0 MB limit means "All downloads" (including unknown sizes).
        assert!(should_use_idm(true, url, 0, 0));
        assert!(should_use_idm(true, url, 1024, 0));
        assert!(!should_use_idm(false, url, 1024, 0));
        assert!(!should_use_idm(
            false,
            url,
            2i64 * 1024 * 1024 * 1024,
            MIN_SIZE_BYTES
        ));
        for non_web in [
            "blob:https://example.com/1",
            "file:///C:/a.bin",
            "data:application/octet-stream,abc",
        ] {
            assert!(!should_use_idm(
                true,
                non_web,
                2i64 * 1024 * 1024 * 1024,
                MIN_SIZE_BYTES
            ));
        }
    }

    #[test]
    fn handoff_falls_back_when_idm_missing() {
        let two_gb = 2i64 * 1024 * 1024 * 1024;
        let active = std::rc::Rc::new(std::cell::Cell::new(true));
        let min_bytes = std::rc::Rc::new(std::cell::Cell::new(MIN_SIZE_BYTES));
        let none = Handoff {
            active: active.clone(),
            exe: None,
            min_bytes: min_bytes.clone(),
        };
        assert!(!none.try_intercept("https://example.org/file.iso", two_gb));
        let missing = Handoff {
            active,
            exe: Some(PathBuf::from(r"C:\nonexistent\IDMan.exe")),
            min_bytes,
        };
        assert!(!missing.try_intercept("https://example.org/file.iso", two_gb));
    }

    #[test]
    #[ignore = "Requires a local IDM installation and WebView2"]
    fn idm_local_profile() -> Result<()> {
        let _dir = install_dir().ok_or("IDM is not installed")?;
        let root = tempfile::tempdir()?;
        let events = EventLoopBuilder::<crate::Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new().with_visible(false).build(&events)?;
        let mut ctx = WebContext::new(Some(root.path().join("Runtime")));
        let page = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_browser_extensions_enabled(true)
            .with_profile_name("Sites")
            .with_visible(false)
            .build_as_child(&window)?;
        let mut manager = Manager::load(root.path());
        manager.idm.start(&page, root.path(), true, 500)?;
        assert!(manager.idm.enabled());
        assert!(manager.runtime_ids().is_empty());
        manager.idm.observe_links(&page, events.create_proxy())?;
        manager.idm.set(&page, root.path(), false)?;
        assert!(!manager.idm.enabled());
        assert!(manager.runtime_ids().is_empty());
        assert!(manager.idm.download("https://example.invalid/").is_err());
        let mut reopened = Manager::load(root.path());
        reopened.start(&page, true);
        reopened.idm.start(&page, root.path(), true, 500)?;
        assert!(reopened.runtime_ids().is_empty());
        assert!(reopened.idm.download("file:///invalid").is_err());
        Ok(())
    }
}
