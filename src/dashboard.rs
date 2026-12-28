//! Aggregate blocked requests in memory. Read regular profile metadata only
//! while the dashboard is open. Never request cookie values or log URLs.
use crate::{Msg, Result, icons};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    GetCookiesCompletedHandler, GetNonDefaultPermissionSettingsCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR, w};
use wry::{WebView, WebViewExtWindows};

#[derive(Default, Clone)]
pub struct Counts {
    blocked: Arc<AtomicU64>,
    pub denied: Arc<AtomicU64>,
}
fn blocked(raw: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    matches!(
        v["errorText"].as_str(),
        Some("net::ERR_BLOCKED_BY_CLIENT" | "net::ERR_BLOCKED_BY_ADMINISTRATOR")
    ) || matches!(
        v["blockedReason"].as_str(),
        Some("subresource-filter" | "inspector" | "mixed-content")
    )
}
impl Counts {
    pub fn observe(&self, page: &WebView) -> Result<()> {
        let count = self.blocked.clone();
        unsafe {
            let receiver = page
                .webview()
                .GetDevToolsProtocolEventReceiver(w!("Network.loadingFailed"))?;
            let mut token = 0;
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut raw = PWSTR::null();
                        args.ParameterObjectAsJson(&mut raw)?;
                        if blocked(&take_pwstr(raw)) {
                            count.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
    pub fn snapshot(&self) -> Value {
        json!({"blocked":self.blocked.load(Ordering::Relaxed),"denied":self.denied.load(Ordering::Relaxed)})
    }
}
fn permission(kind: COREWEBVIEW2_PERMISSION_KIND) -> &'static str {
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => "Camera",
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "Microphone",
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "Location",
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "Clipboard",
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "Notifications",
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => "File access",
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => "Local fonts",
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => "Autoplay",
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => "Multiple downloads",
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "Window management",
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => "Sensors",
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => "MIDI",
        _ => "Other",
    }
}
fn cookie_counts(list: ICoreWebView2CookieList) -> windows::core::Result<Value> {
    let mut counts = BTreeMap::<String, u32>::new();
    unsafe {
        let mut n = 0;
        list.Count(&mut n)?;
        for i in 0..n {
            let mut raw = PWSTR::null();
            list.GetValueAtIndex(i)?.Domain(&mut raw)?;
            *counts
                .entry(take_pwstr(raw).trim_start_matches('.').to_lowercase())
                .or_default() += 1;
        }
        let mut rows = counts.into_iter().collect::<Vec<_>>();
        rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        Ok(json!({"total":n,"rows":rows}))
    }
}
fn permissions(list: ICoreWebView2PermissionSettingCollectionView) -> windows::core::Result<Value> {
    let mut rows = vec![];
    unsafe {
        let mut n = 0;
        list.Count(&mut n)?;
        for i in 0..n {
            let item = list.GetValueAtIndex(i)?;
            let mut raw = PWSTR::null();
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            let mut state = COREWEBVIEW2_PERMISSION_STATE_DEFAULT;
            item.PermissionKind(&mut kind)?;
            item.PermissionState(&mut state)?;
            item.PermissionOrigin(&mut raw)?;
            if let Some(site) = icons::origin(&take_pwstr(raw)) {
                rows.push(json!([
                    site,
                    permission(kind),
                    if state == COREWEBVIEW2_PERMISSION_STATE_ALLOW {
                        "Allowed"
                    } else {
                        "Denied"
                    }
                ]));
            }
        }
    }
    Ok(json!(rows))
}

pub fn inspect(page: &WebView, proxy: crate::tearoff::Replies, id: u64, origin: Option<String>) {
    let core = page.webview();
    let cookies = proxy.clone();
    let perms = proxy.clone();
    unsafe {
        let query = core
            .cast::<ICoreWebView2_2>()
            .and_then(|v| v.CookieManager())
            .and_then(|manager| {
                manager.GetCookies(
                    w!(""),
                    &GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                        let result = status
                            .ok()
                            .and(list)
                            .and_then(|l| cookie_counts(l).ok())
                            .unwrap_or(Value::Null);
                        let _ = cookies.send_event(Msg::Privacy(id, "cookies", result));
                        Ok(())
                    })),
                )
            });
        if query.is_err() {
            let _ = proxy.send_event(Msg::Privacy(id, "cookies", Value::Null));
        }
        let query = core
            .cast::<ICoreWebView2_13>()
            .and_then(|v| v.Profile())
            .and_then(|p| p.cast::<ICoreWebView2Profile4>())
            .and_then(|profile| {
                profile.GetNonDefaultPermissionSettings(
                    &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
                        move |status, list| {
                            let result = status
                                .ok()
                                .and(list)
                                .and_then(|l| permissions(l).ok())
                                .unwrap_or(Value::Null);
                            let _ = perms.send_event(Msg::Privacy(id, "permissions", result));
                            Ok(())
                        },
                    )),
                )
            });
        if query.is_err() {
            let _ = proxy.send_event(Msg::Privacy(id, "permissions", Value::Null));
        }
        if let Some(site) = origin {
            let args = HSTRING::from(json!({"origin":site}).to_string());
            let storage = proxy.clone();
            if core
                .CallDevToolsProtocolMethod(
                    w!("Storage.getUsageAndQuota"),
                    &args,
                    &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        move |status, text| {
                            let usage = status
                                .ok()
                                .and_then(|_| serde_json::from_str::<Value>(&text).ok())
                                .and_then(|v| v["usage"].as_f64());
                            let _ =
                                storage.send_event(Msg::Privacy(id, "usage", json!([site, usage])));
                            Ok(())
                        },
                    )),
                )
                .is_err()
            {
                let _ = proxy.send_event(Msg::Privacy(id, "usage", Value::Null));
            }
        } else {
            let _ = proxy.send_event(Msg::Privacy(id, "usage", Value::Null));
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn counts_only_explicit_blocks() {
        assert!(super::blocked(
            r#"{"errorText":"net::ERR_BLOCKED_BY_CLIENT"}"#
        ));
        assert!(super::blocked(r#"{"blockedReason":"subresource-filter"}"#));
        assert!(!super::blocked(
            r#"{"errorText":"net::ERR_ABORTED","canceled":true}"#
        ));
        assert!(!super::blocked(
            r#"{"errorText":"net::ERR_NAME_NOT_RESOLVED"}"#
        ));
    }
}
