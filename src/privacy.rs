use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use url::Url;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::{Interface, w},
};
use wry::{WebView, WebViewExtWindows};

pub fn protected(hwnd: HWND) -> bool {
    let mut value = 0;
    unsafe {
        GetWindowDisplayAffinity(hwnd, &mut value).is_ok() && value == WDA_EXCLUDEFROMCAPTURE.0
    }
}

pub fn capture(hwnd: HWND, on: bool) -> bool {
    let flag = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    unsafe { SetWindowDisplayAffinity(hwnd, flag).is_ok() && protected(hwnd) == on }
}

pub fn is_web(s: &str) -> bool {
    web_url(s).is_some()
}

pub fn web_url(s: &str) -> Option<Url> {
    Url::parse(s).ok().filter(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

fn is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

pub fn resolve(input: &str, engine: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.chars().any(char::is_control) {
        return None;
    }
    // Only a real scheme at the start counts. A search or a query string can
    // contain another address.
    let explicit = s.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    let candidate = if explicit {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    if let Ok(url) = Url::parse(&candidate) {
        let host = url.host_str().unwrap_or_default();
        if is_web(&candidate)
            && (explicit || host == "localhost" || host.contains('.') || host.starts_with('['))
        {
            return Some(url.into());
        }
    }
    if explicit
        || s.starts_with("//")
        || s.split_once(':').is_some_and(|(prefix, _)| {
            [
                "javascript",
                "data",
                "file",
                "about",
                "edge",
                "blob",
                "vbscript",
                "view-source",
            ]
            .iter()
            .any(|p| prefix.eq_ignore_ascii_case(p))
        })
    {
        return None;
    }
    let (base, key) = match engine {
        "Brave" => ("https://search.brave.com/search", "q"),
        "Google" => ("https://www.google.com/search", "q"),
        "Bing" => ("https://www.bing.com/search", "q"),
        "Startpage" => ("https://www.startpage.com/sp/search", "query"),
        "Wikipedia" => ("https://en.wikipedia.org/w/index.php", "search"),
        _ => ("https://duckduckgo.com/", "q"),
    };
    let mut url = Url::parse(base).unwrap();
    url.query_pairs_mut().append_pair(key, s);
    Some(url.into())
}

#[derive(Default, Clone)]
pub struct Policy {
    ask: Arc<AtomicBool>,
    camera: Arc<AtomicBool>,
    microphone: Arc<AtomicBool>,
    pub https: Arc<AtomicBool>,
    pub extensions: Arc<Mutex<Vec<String>>>,
}
impl Policy {
    pub fn apply(&self, prefs: &crate::settings::Settings) {
        self.ask.store(prefs.ask, Ordering::Relaxed);
        self.camera.store(prefs.camera_prompt, Ordering::Relaxed);
        self.microphone
            .store(prefs.microphone_prompt, Ordering::Relaxed);
        self.https.store(prefs.https, Ordering::Relaxed);
    }
    pub fn prompts(&self, kind: COREWEBVIEW2_PERMISSION_KIND) -> bool {
        match kind {
            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => &self.microphone,
            COREWEBVIEW2_PERMISSION_KIND_CAMERA => &self.camera,
            _ => &self.ask,
        }
        .load(Ordering::Relaxed)
    }
    pub fn install_permissions(
        &self,
        page: &WebView,
        denied: Option<Arc<std::sync::atomic::AtomicU64>>,
        prompt: impl Fn(crate::devices::Request) + 'static,
    ) -> crate::Result<()> {
        let policy = self.clone();
        let mut token = 0;
        unsafe {
            page.webview().add_PermissionRequested(
                &webview2_com::PermissionRequestedEventHandler::create(Box::new(
                    move |sender, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                        args.PermissionKind(&mut kind)?;
                        if policy.prompts(kind)
                            && matches!(
                                kind,
                                COREWEBVIEW2_PERMISSION_KIND_CAMERA
                                    | COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                            )
                        {
                            // Fail closed even when the runtime cannot issue transient grants.
                            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                            let Ok(v3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()
                            else {
                                return Ok(());
                            };
                            v3.SetSavesInProfile(false)?;
                            let mut raw = windows::core::PWSTR::null();
                            args.Uri(&mut raw)?;
                            let uri = webview2_com::take_pwstr(raw);
                            let Some(sender) = sender else { return Ok(()) };
                            let mut top = windows::core::PWSTR::null();
                            sender.Source(&mut top)?;
                            let top = webview2_com::take_pwstr(top);
                            if let (Some(origin), Some(top_origin)) =
                                (crate::icons::origin(&uri), crate::icons::origin(&top))
                            {
                                prompt(crate::devices::Request::new(
                                    args.clone(),
                                    kind,
                                    origin,
                                    top_origin,
                                )?);
                            }
                        } else if !policy.prompts(kind) {
                            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                            // A global block must not become a remembered site denial.
                            if let Ok(v3) =
                                args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()
                            {
                                v3.SetSavesInProfile(false)?;
                            }
                            if let Some(n) = &denied {
                                n.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
        }
        Ok(())
    }
    pub fn set_extensions(&self, ids: Vec<String>) {
        if let Ok(mut list) = self.extensions.lock() {
            *list = ids;
        }
    }
    pub fn is_allowed_extension(&self, url: &str) -> bool {
        let Some(rest) = url.strip_prefix("chrome-extension://") else {
            return false;
        };
        let Some(host) = rest.split('/').next() else {
            return false;
        };
        self.extensions
            .lock()
            .is_ok_and(|list| list.iter().any(|id| id == host))
    }
    pub fn allows(&self, url: &str) -> bool {
        if self.is_allowed_extension(url) {
            return true;
        }
        web_url(url).is_some_and(|u| {
            !self.https.load(Ordering::Relaxed) || u.scheme() == "https" || is_loopback(&u)
        })
    }
}
pub fn reset_device(
    page: &WebView,
    origin: &str,
    device: &str,
    proxy: crate::tearoff::Replies,
) -> crate::Result<()> {
    if crate::icons::origin(origin).as_deref() != Some(origin) {
        return Err("Invalid site address.".into());
    }
    let kind = match device {
        "Camera" => COREWEBVIEW2_PERMISSION_KIND_CAMERA,
        "Microphone" => COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        _ => return Err("Unknown device.".into()),
    };
    unsafe {
        let profile = page
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile4>()?;
        profile.SetPermissionState(
            kind,
            &windows::core::HSTRING::from(origin),
            COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
            &webview2_com::SetPermissionStateCompletedHandler::create(Box::new(move |result| {
                let _ = proxy.send_event(crate::Msg::DeviceReset(result.is_ok()));
                Ok(())
            })),
        )?;
    }
    Ok(())
}

#[cfg(test)]
pub const AUTO_CLEAR_SECS: u64 = 2 * 24 * 60 * 60;

pub fn days_to_secs(days: u16) -> u64 {
    (days as u64) * 24 * 60 * 60
}

fn is_tracking_param(host: &str, key: &str, value: &str) -> bool {
    let lower;
    let k = if key.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = key.to_ascii_lowercase();
        lower.as_str()
    } else {
        key
    };
    if k.starts_with("utm_") {
        return true;
    }
    if matches!(
        k,
        "fbclid"
            | "gclid"
            | "gbraid"
            | "wbraid"
            | "dclid"
            | "msclkid"
            | "twclid"
            | "ttclid"
            | "yclid"
            | "mc_cid"
            | "mc_eid"
            | "igshid"
            | "igsh"
            | "_hsenc"
            | "_hsmi"
            | "mkt_tok"
            | "oly_enc_id"
            | "oly_anon_id"
            | "vero_id"
            | "nr_email_referer"
            | "_openstat"
            | "wickedid"
            | "rb_clickid"
            | "s_cid"
            | "spm"
    ) {
        return true;
    }
    let h = host.trim_start_matches("www.").trim_start_matches("m.");
    if h == "youtube.com" || h == "youtu.be" || h == "music.youtube.com" {
        if matches!(k, "si" | "pp") {
            return true;
        }
        if k == "feature" && matches!(value, "shared" | "share") {
            return true;
        }
    }
    if h == "open.spotify.com" && k == "si" {
        return true;
    }
    if (h == "x.com" || h == "twitter.com") && matches!(k, "ref_src" | "ref_url") {
        return true;
    }
    false
}

// Called on already validated web URLs. Keep ordinary links byte-for-byte
// intact and allocate a replacement query only when a tracker was found.
pub fn remove_tracking(url: &mut Url) -> bool {
    let Some(query) = url.query() else { return false };
    let host = url.host_str().unwrap_or("");
    if is_loopback(url) || !url.query_pairs().any(|(k,v)| is_tracking_param(host, &k, &v)) {
        return false;
    }
    let mut kept = url::form_urlencoded::Serializer::new(String::with_capacity(query.len()));
    for (key, value) in url.query_pairs() {
        if !is_tracking_param(host, &key, &value) {
            kept.append_pair(&key, &value);
        }
    }
    let kept = kept.finish();
    url.set_query((!kept.is_empty()).then_some(&kept));
    true
}

pub fn cleaned_link(raw: &str) -> Option<Url> {
    if !raw.contains('?') { return None }
    let mut url = web_url(raw)?;
    remove_tracking(&mut url).then_some(url)
}

pub fn clean_path_suffix(raw: &str) -> Option<String> {
    let url = cleaned_link(raw)?;
    Some(url[url::Position::BeforePath..].to_owned())
}

pub fn copy_to_clipboard(owner: HWND, text: &str) -> bool {
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        // Prepare first so allocation failure never clears the old contents.
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            return false;
        };
        let ptr = GlobalLock(hmem);
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
            let _ = GlobalUnlock(hmem);
            // Another app may briefly have the clipboard open. Always supply
            // an owner, and bound the wait on the window thread.
            for delay in [0, 2, 4, 8] {
                if delay != 0 {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
                if OpenClipboard(Some(owner)).is_ok() {
                    let ok = EmptyClipboard().is_ok()
                        && SetClipboardData(13, Some(HANDLE(hmem.0))).is_ok();
                    let _ = CloseClipboard();
                    if ok {
                        return true; // Windows now owns the allocation.
                    }
                    break;
                }
            }
        }
        let _ = GlobalFree(Some(hmem));
        false
    }
}

pub fn clear_old_browsing_data(
    page: &WebView,
    download_days: u16,
    history_days: u16,
) -> crate::Result<()> {
    if download_days == 0 && history_days == 0 {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    unsafe {
        let profile = page
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?;
        if download_days > 0 {
            let cutoff = now.saturating_sub(days_to_secs(download_days)) as f64;
            if cutoff > 0.0 {
                profile.ClearBrowsingDataInTimeRange(
                    COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY,
                    0.0,
                    cutoff,
                    &webview2_com::ClearBrowsingDataCompletedHandler::create(Box::new(|_| Ok(()))),
                )?;
            }
        }
        if history_days > 0 {
            let cutoff = now.saturating_sub(days_to_secs(history_days)) as f64;
            if cutoff > 0.0 {
                profile.ClearBrowsingDataInTimeRange(
                    COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
                    0.0,
                    cutoff,
                    &webview2_com::ClearBrowsingDataCompletedHandler::create(Box::new(|_| Ok(()))),
                )?;
            }
        }
    }
    Ok(())
}

pub fn tracking(page: &WebView, strict: bool) -> crate::Result<()> {
    unsafe {
        let profile = page
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile3>()?;
        let target = if strict {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
        } else {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
        };
        profile.SetPreferredTrackingPreventionLevel(target)?;
        let mut actual = COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE;
        profile.PreferredTrackingPreventionLevel(&mut actual)?;
        if actual != target {
            return Err("Tracking prevention change was rejected.".into());
        }
    }
    Ok(())
}
pub fn configure(page: &WebView, enabled: bool) -> crate::Result<()> {
    unsafe {
        let core = page.webview();
        let settings = core.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        let settings = settings.cast::<ICoreWebView2Settings4>()?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)?;
        // Queue Network.enable on the ordered CDP pipe without blocking on a separate pump.
        core.CallDevToolsProtocolMethod(
            // Naut only needs headers and block notifications. Do not retain response bodies.
            w!("Network.enable"),
            w!(r#"{"maxTotalBufferSize":0,"maxResourceBufferSize":0,"maxPostDataSize":0}"#),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )?;
    }
    if enabled {
        signals(page, true)?;
    }
    Ok(())
}

// Set the headers once in WebView2's network stack without blocking the UI thread.
pub fn signals(page: &WebView, on: bool) -> crate::Result<()> {
    let headers = if on {
        w!(r#"{"headers":{"Sec-GPC":"1","DNT":"1"}}"#)
    } else {
        w!(r#"{"headers":{}}"#)
    };
    unsafe {
        page.webview().CallDevToolsProtocolMethod(
            w!("Network.setExtraHTTPHeaders"),
            headers,
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )?;
    }
    Ok(())
}

// Scoped to a site WebView. Media queries let sites use their own theme;
// Chromium's darkening algorithm handles pages with a light-only palette.
pub fn dark(page: &WebView, on: bool) -> crate::Result<()> {
    let core = page.webview();
    for (method, params) in [
        (
            w!("Emulation.setEmulatedMedia"),
            if on {
                w!(r#"{"features":[{"name":"prefers-color-scheme","value":"dark"}]}"#)
            } else {
                w!(r#"{"features":[]}"#)
            },
        ),
        (
            w!("Emulation.setAutoDarkModeOverride"),
            if on {
                w!(r#"{"enabled":true}"#)
            } else {
                w!("{}")
            },
        ),
    ] {
        unsafe {
            core.CallDevToolsProtocolMethod(
                method,
                params,
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn resolve(input: &str) -> Option<String> {
        super::resolve(input, "DuckDuckGo")
    }
    #[test]
    fn addresses() {
        assert_eq!(
            resolve(" example.org/a b ").unwrap(),
            "https://example.org/a%20b"
        );
        assert_eq!(
            resolve("localhost:8080").unwrap(),
            "https://localhost:8080/"
        );
        assert_eq!(resolve("http://[::1]:8000").unwrap(), "http://[::1]:8000/");
        assert_eq!(
            resolve("example.org/login?next=https://example.com/a").unwrap(),
            "https://example.org/login?next=https://example.com/a"
        );
    }
    #[test]
    fn search() {
        assert_eq!(
            resolve("dogs & cats?").unwrap(),
            "https://duckduckgo.com/?q=dogs+%26+cats%3F"
        );
        assert!(
            resolve("site:example.org test")
                .unwrap()
                .contains("?q=site%3A")
        );
        assert_eq!(
            resolve("what does http:// mean").unwrap(),
            "https://duckduckgo.com/?q=what+does+http%3A%2F%2F+mean"
        );
    }
    #[test]
    fn schemes() {
        for s in [
            "javascript:alert(1)",
            "data:text/html,a",
            "file:///C:/test",
            "https://test:pass@example.org",
            "edge://settings",
            "view-source:https://example.org",
        ] {
            assert!(!is_web(s));
            assert!(resolve(s).is_none());
        }
    }
    #[test]
    fn search_engines() {
        assert_eq!(
            super::resolve("a & b", "Wikipedia").unwrap(),
            "https://en.wikipedia.org/w/index.php?search=a+%26+b"
        );
    }
    #[test]
    fn https_only() {
        let p = Policy::default();
        p.https.store(true, Ordering::Relaxed);
        assert!(!p.allows("http://example.org"));
        assert!(p.allows("https://example.org"));
        assert!(p.allows("http://localhost:1455/auth/callback"));
        assert!(p.allows("http://127.0.0.1:1455/auth/callback"));
        assert!(p.allows("http://[::1]:1455/auth/callback"));
    }
    #[test]
    fn strips_tracking_parameters_without_breaking_oauth_or_real_queries() {
        fn strip_tracking(raw: &str) -> String {
            cleaned_link(raw).map(String::from).unwrap_or_else(|| raw.to_owned())
        }
        assert_eq!(clean_path_suffix("https://example.org/a?UTM_Source=x&v=1&v=2&q=a%2Bb#section"), Some("/a?v=1&v=2&q=a%2Bb#section".into()));
        assert!(cleaned_link("https://example.org/no-query").is_none());
        assert!(cleaned_link("https://user@example.org/?fbclid=x").is_none());
        assert_eq!(
            strip_tracking("https://example.org/post?id=42&utm_source=twitter&fbclid=abc#top"),
            "https://example.org/post?id=42#top"
        );
        assert_eq!(
            strip_tracking("https://youtu.be/dQw4w9WgXcQ?si=abcdef&t=43"),
            "https://youtu.be/dQw4w9WgXcQ?t=43"
        );
        assert_eq!(
            strip_tracking("https://open.spotify.com/track/123?si=xyz"),
            "https://open.spotify.com/track/123"
        );
        // Never touch loopback OAuth callbacks or real non-tracking URLs
        let oauth = "http://localhost:1455/auth/callback?code=abc&state=123&utm_source=keep";
        assert_eq!(strip_tracking(oauth), oauth);
        let normal = "https://example.org/search?q=rust+browser&page=2";
        assert_eq!(strip_tracking(normal), normal);
        assert_eq!(
            clean_path_suffix("https://example.org/watch?v=1&utm_medium=share#t"),
            Some("/watch?v=1#t".into())
        );
        assert_eq!(clean_path_suffix(normal), None);
    }
}
