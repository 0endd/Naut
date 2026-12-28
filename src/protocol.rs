//! Validate and prompt before handing non-HTTP(S) protocol links to external Windows apps.
use crate::Result;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::ICoreWebView2, NavigationStartingEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::{ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PWSTR, w},
};
use winreg::{RegKey, enums::HKEY_CLASSES_ROOT};
use wry::{WebView, WebViewExtWindows};

// Login has already completed. Discard the page's automatic new-thread
// request without launching anything. Explicit clicks still use the prompt.
fn login_reopen(source: &str, target: &str, clicked: bool) -> bool {
    if clicked || target != "codex://threads/new" {
        return false;
    }
    crate::privacy::web_url(source).is_some_and(|page| {
        page.scheme() == "https"
            && page.host_str() == Some("chatgpt.com")
            && page.port().is_none()
            && page.path().trim_end_matches('/') == "/codex/open-app"
            && page
                .query_pairs()
                .any(|(k, v)| k == "source" && v == "login")
    })
}

pub fn ignore_reopen(
    sender: Option<&ICoreWebView2>,
    target: &str,
    user_initiated: impl FnOnce(&mut windows::core::BOOL) -> windows::core::Result<()>,
) -> bool {
    if target != "codex://threads/new" {
        return false;
    }
    let Some(view) = sender else { return false };
    let mut source = PWSTR::null();
    let mut clicked = windows::core::BOOL::default();
    if user_initiated(&mut clicked).is_err() || unsafe { view.Source(&mut source) }.is_err() {
        return false;
    }
    login_reopen(&take_pwstr(source), target, clicked.as_bool())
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
        view.webview().add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                if let Err(err) = args.Uri(&mut uri) {
                    args.SetCancel(true)?;
                    return Err(err);
                }
                let url = take_pwstr(uri);
                if private && policy.is_allowed_extension(&url) {
                    return args.SetCancel(true);
                }
                if policy.allows(&url)
                    || url == "about:blank"
                    || url
                        .strip_prefix("blob:")
                        .is_some_and(|inner| policy.allows(inner))
                {
                    return Ok(());
                }
                args.SetCancel(true)?;
                if url.starts_with("http://") {
                    crate::send(&proxy, "httpblocked", "");
                } else if extract_scheme(&url).is_some()
                    && !ignore_reopen(sender.as_ref(), &url, |value| args.IsUserInitiated(value))
                {
                    let _ = proxy.send_event(crate::Msg::ExternalProtocol(id, url));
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
    fn suppresses_only_automatic_login_reopen() {
        let page = "https://chatgpt.com/codex/open-app?source=login&app_brand=chatgpt";
        let target = "codex://threads/new";
        assert!(login_reopen(page, target, false));
        assert!(login_reopen(
            "https://chatgpt.com/codex/open-app/?app_brand=chatgpt&source=login",
            target,
            false
        ));
        assert!(!login_reopen(page, target, true));
        for other in [
            "http://chatgpt.com/codex/open-app?source=login",
            "https://chatgpt.com.example.org/codex/open-app?source=login",
            "https://chatgpt.com@other.example/codex/open-app?source=login",
            "https://chatgpt.com:8443/codex/open-app?source=login",
            "https://chatgpt.com/codex/open-app?source=button",
            "https://chatgpt.com/other?source=login",
            "about:blank",
        ] {
            assert!(!login_reopen(other, target, false));
        }
        for link in [
            "codex://threads/new?test=1",
            "codex://threads/1",
            "mailto:test@example.org",
            "steam://run/730",
        ] {
            assert!(!login_reopen(page, link, false));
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
