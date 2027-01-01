//! Websites stay in Naut. Only an explicit browser command may request a Windows handoff.
use crate::Result;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::ICoreWebView2_18, LaunchingExternalUriSchemeEventHandler,
    NavigationStartingEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::{ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PWSTR, w},
};
use winreg::{RegKey, enums::HKEY_CLASSES_ROOT};
use wry::{WebView, WebViewExtWindows};

pub fn site_navigation(policy: &crate::privacy::Policy, private: bool, url: &str) -> bool {
    let target = url.strip_prefix("blob:").unwrap_or(url);
    url == "about:blank"
        || (policy.allows(target) && !(private && policy.is_allowed_extension(target)))
}

// Wry's URL-only navigation callback omits WebView2's user gesture flag.
pub fn install_navigation(
    view: &WebView,
    policy: crate::privacy::Policy,
    private: bool,
    id: u64,
    proxy: crate::Proxy,
) -> Result<()> {
    unsafe {
        let mut token = 0;
        // Catch embedded frames and redirects at the runtime handoff, too.
        if let Ok(core) = view.webview().cast::<ICoreWebView2_18>() {
            core.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args { args.SetCancel(true)?; }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        view.webview().add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                if let Err(err) = args.Uri(&mut uri) {
                    args.SetCancel(true)?;
                    return Err(err);
                }
                let url = take_pwstr(uri);
                if site_navigation(&policy, private, &url) {
                    // ContentLoading arrives after the server responds. Show
                    // the normal loading indicator during the initial wait too.
                    let mut clicked = windows::core::BOOL::default();
                    let mut redirected = windows::core::BOOL::default();
                    if (url.starts_with("https://") || url.starts_with("http://"))
                        && args.IsUserInitiated(&mut clicked).is_ok() && clicked.as_bool()
                        && args.IsRedirected(&mut redirected).is_ok() && !redirected.as_bool()
                    {
                        let _ = proxy.send_event(crate::Msg::LinkStart(id));
                    }
                    return Ok(());
                }
                args.SetCancel(true)?;
                if url.starts_with("http://") {
                    crate::send(&proxy, "httpblocked", "");
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

const BLOCKED_SCHEMES: [&str; 20] = [
    "http",
    "https",
    "javascript",
    "data",
    "file",
    "about",
    "edge",
    "chrome",
    "chrome-extension",
    "blob",
    "vbscript",
    "jscript",
    "naut",
    "view-source",
    "res",
    "mhtml",
    "mk",
    "ms-msdt",
    "search-ms",
    "ms-cxh",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub scheme: String,
    pub app_name: String,
    pub preview: String,
    pub url: String,
}

pub fn extract_scheme(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 8192 || trimmed.chars().any(char::is_control) {
        return None;
    }
    let (scheme, rest) = trimmed.split_once(':')?;
    if scheme.is_empty() || scheme.len() > 48 || rest.is_empty() {
        return None;
    }
    let mut chars = scheme.chars();
    if !chars.next()?.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let lower = scheme.to_ascii_lowercase();
    if BLOCKED_SCHEMES.contains(&lower.as_str()) {
        return None;
    }
    Some(lower)
}

fn is_registered_protocol(scheme: &str) -> bool {
    let root = RegKey::predef(HKEY_CLASSES_ROOT);
    let Ok(key) = root.open_subkey(scheme) else {
        return false;
    };
    key.get_raw_value("URL Protocol").is_ok()
}

fn friendly_app_name(scheme: &str) -> String {
    let assoc = HSTRING::from(scheme);
    let mut len = 0u32;
    let queried = unsafe {
        let _ = AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            &assoc,
            w!("open"),
            None,
            &mut len,
        );
        if len > 1 && len <= 260 {
            let mut buf = vec![0u16; len as usize];
            if AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_FRIENDLYAPPNAME,
                &assoc,
                w!("open"),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
            .is_ok()
            {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                Some(String::from_utf16_lossy(&buf[..end]).trim().to_owned())
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some(name) = queried.filter(|s| !s.is_empty()) {
        return name;
    }
    if let Ok(key) = RegKey::predef(HKEY_CLASSES_ROOT).open_subkey(scheme)
        && let Ok(raw) = key.get_value::<String, _>("")
    {
        let cleaned = raw.trim().strip_prefix("URL:").unwrap_or(raw.trim()).trim();
        if !cleaned.is_empty() && cleaned.len() <= 64 {
            return cleaned.to_owned();
        }
    }
    format!("{scheme}:")
}

pub fn preview_url(url: &str) -> String {
    let trimmed = url.trim();
    let mut out: String = trimmed.chars().take(96).collect();
    if trimmed.chars().count() > 96 {
        out.push('…');
    }
    out
}

pub fn lookup(url: &str) -> Option<Candidate> {
    let scheme = extract_scheme(url)?;
    if !is_registered_protocol(&scheme) {
        return None;
    }
    let app_name = friendly_app_name(&scheme);
    Some(Candidate {
        scheme,
        app_name,
        preview: preview_url(url),
        url: url.trim().to_owned(),
    })
}

pub fn open(hwnd: HWND, url: &str) -> Result<()> {
    let candidate = lookup(url).ok_or("Unsupported or unregistered external link.")?;
    let target = HSTRING::from(candidate.url);
    let result =
        unsafe { ShellExecuteW(Some(hwnd), w!("open"), &target, None, None, SW_SHOWNORMAL) };
    if result.0 as usize <= 32 {
        return Err(format!("Could not open {}.", candidate.app_name).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_cannot_dispatch_app_links_even_with_a_click() {
        let policy = crate::privacy::Policy::default();
        for private in [true, false] {
            for target in ["codex://threads/new", "mailto:test@example.org", "steam://run/730",
                           "custom-app:action", "blob:custom-app:action", "file:///C:/"] {
                assert!(!site_navigation(&policy, private, target), "{target}");
            }
            for target in ["https://example.org/", "blob:https://example.org/test", "about:blank"] {
                assert!(site_navigation(&policy, private, target), "{target}");
            }
        }
    }

    #[test]
    fn rejects_internal_and_unsafe_schemes() {
        for bad in [
            "https://example.com",
            "http://localhost:1455",
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///C:/Windows/win.ini",
            "about:blank",
            "chrome-extension://abc/x.html",
            "ms-msdt:/id",
            "search-ms:query=test",
            "steam://run/730\nnewline",
            "no-scheme-at-all",
            "123bad://foo",
        ] {
            assert!(
                extract_scheme(bad).is_none(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn accepts_valid_external_protocol_schemes() {
        assert_eq!(extract_scheme("steam://run/730").as_deref(), Some("steam"));
        assert_eq!(
            extract_scheme("MAGNET:?xt=urn:btih:12345").as_deref(),
            Some("magnet")
        );
        assert_eq!(
            extract_scheme("roblox-player:1+launchmode:play").as_deref(),
            Some("roblox-player")
        );
        assert_eq!(
            extract_scheme("mailto:hello@example.com").as_deref(),
            Some("mailto")
        );
    }

    #[test]
    fn looks_up_registered_windows_protocol_and_truncates_preview() {
        let long = format!("magnet:?xt=urn:btih:{}", "a".repeat(120));
        let prev = preview_url(&long);
        assert!(prev.ends_with('…'));
        assert!(prev.chars().count() == 97);
        // mailto is registered on Windows systems by default.
        if is_registered_protocol("mailto") {
            let c = lookup("mailto:test@example.com").expect("mailto candidate");
            assert_eq!(c.scheme, "mailto");
            assert!(!c.app_name.is_empty());
        }
    }
}
