use crate::{Msg, Proxy, Result};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use webview2_com::{
    DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::ICoreWebView2DevToolsProtocolEventReceiver, take_pwstr,
};
use windows::core::{HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

const MAX_BATCH: usize = 512;
const EVENTS: &[&str] = &[
    "requestWillBeSent",
    "responseReceived",
    "requestServedFromCache",
    "loadingFinished",
    "loadingFailed",
    "webSocketCreated",
    "webSocketWillSendHandshakeRequest",
    "webSocketHandshakeResponseReceived",
    "webSocketFrameError",
    "webSocketClosed",
];

#[derive(Default)]
pub(super) struct Monitor {
    subscriptions: Vec<(ICoreWebView2DevToolsProtocolEventReceiver, i64)>,
    pending: Rc<RefCell<VecDeque<Value>>>,
}

impl Monitor {
    pub(super) fn attach(page: &WebView, proxy: Proxy, session: u64) -> Result<Self> {
        Self::listen(page, proxy, session, EVENTS, "Network.", metadata)
    }

    pub(super) fn listen(
        page: &WebView,
        proxy: Proxy,
        session: u64,
        events: &'static [&'static str],
        prefix: &str,
        parse: fn(&str, &str) -> Option<Value>,
    ) -> Result<Self> {
        // privacy::configure already enabled Network with body buffering off.
        // Only detach our own subscriptions, leaving the privacy counters intact.
        let mut monitor = Self::default();
        let core = page.webview();
        for &name in events {
            let method = HSTRING::from(format!("{prefix}{name}"));
            let queue = monitor.pending.clone();
            let proxy = proxy.clone();
            let mut token = 0;
            unsafe {
                let receiver = core.GetDevToolsProtocolEventReceiver(&method)?;
                receiver.add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            let mut raw = PWSTR::null();
                            args.ParameterObjectAsJson(&mut raw)?;
                            if let Some(event) = parse(name, &take_pwstr(raw)) {
                                let mut pending = queue.borrow_mut();
                                let wake = pending.is_empty();
                                if pending.len() == MAX_BATCH {
                                    pending.pop_front();
                                }
                                pending.push_back(event);
                                drop(pending);
                                if wake {
                                    let _ = proxy.send_event(Msg::InspectorNetwork(session));
                                }
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                monitor.subscriptions.push((receiver, token));
            }
        }
        Ok(monitor)
    }

    pub(super) fn drain(&self) -> VecDeque<Value> {
        std::mem::take(&mut *self.pending.borrow_mut())
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        for (receiver, token) in self.subscriptions.drain(..) {
            unsafe {
                let _ = receiver.remove_DevToolsProtocolEventReceived(token);
            }
        }
    }
}

fn display_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http" | "ws" | "wss") {
        return None;
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_fragment(None);
    if url.query().is_some() {
        let keys: Vec<_> = url
            .query_pairs()
            .take(32)
            .map(|(k, _)| k.into_owned())
            .collect();
        let mut query = url.query_pairs_mut();
        query.clear();
        for key in keys {
            query.append_pair(&key, "...");
        }
    }
    Some(url.as_str().chars().take(2048).collect())
}

fn short(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(128)
        .collect()
}

// Never forward the raw event. It may include cookies, credentials and POST data.
fn metadata(name: &str, raw: &str) -> Option<Value> {
    if raw.len() > 512 * 1024 {
        return None;
    }
    let e: Value = serde_json::from_str(raw).ok()?;
    let id = e["requestId"].as_str()?;
    if id.len() > 128 {
        return None;
    }
    let mut item = json!({"id":id, "event":name, "time":e["timestamp"].as_f64()});
    match name {
        "requestWillBeSent" | "webSocketCreated" => {
            let socket = name == "webSocketCreated";
            let req = if socket { &e } else { &e["request"] };
            item["url"] = display_url(req["url"].as_str()?)?.into();
            item["method"] = if socket {
                "GET".into()
            } else {
                short(&req["method"]).into()
            };
            item["type"] = if socket {
                "WebSocket".into()
            } else {
                short(&e["type"]).into()
            };
            item["cause"] = short(&e["initiator"]["type"]).into();
            if let Some(status) = e["redirectResponse"]["status"].as_u64() {
                item["redirect"] = status.into();
                item["bytes"] = json!(e["redirectResponse"]["encodedDataLength"].as_f64());
            }
        }
        "responseReceived" | "webSocketHandshakeResponseReceived" => {
            let response = &e["response"];
            item["status"] = json!(response["status"].as_u64());
            item["reason"] = short(&response["statusText"]).into();
            item["mime"] = short(&response["mimeType"]).into();
            item["protocol"] = short(&response["protocol"]).into();
            item["type"] = short(&e["type"]).into();
            item["cached"] = (response["fromDiskCache"] == true).into();
            item["worker"] = (response["fromServiceWorker"] == true).into();
        }
        "loadingFinished" => item["bytes"] = json!(e["encodedDataLength"].as_f64()),
        "loadingFailed" | "webSocketFrameError" => {
            item["error"] = short(&e["errorText"]).into();
            item["blocked"] = short(&e["blockedReason"]).into();
        }
        "requestServedFromCache" | "webSocketWillSendHandshakeRequest" | "webSocketClosed" => {}
        _ => return None,
    }
    Some(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_metadata_excludes_secrets() {
        let request = json!({
            "requestId":"7", "timestamp":1.5, "type":"Fetch",
            "request":{"url":"https://user:secret@example.org/api?q=secret&auth=secret#secret",
                "method":"POST", "postData":"secret", "headers":{"Cookie":"secret"}},
            "redirectResponse":{"status":302, "headers":{"Set-Cookie":"secret"}}
        });
        let row = metadata("requestWillBeSent", &request.to_string()).unwrap();
        assert_eq!(row["url"], "https://example.org/api?q=...&auth=...");
        assert_eq!(row["redirect"], 302);
        assert_eq!(row["method"], "POST");
        assert!(!row.to_string().contains("secret"));
        assert!(display_url("data:text/plain,secret").is_none());
        assert!(display_url("file:///C:/secret").is_none());
    }

    #[test]
    fn response_metadata_is_bounded() {
        let response = json!({"requestId":"2", "response":{"status":200, "protocol":"h2",
            "statusText":"a".repeat(1024), "headers":{"Set-Cookie":"secret"}}});
        let row = metadata("responseReceived", &response.to_string()).unwrap();
        assert_eq!(row["protocol"], "h2");
        assert_eq!(row["reason"].as_str().unwrap().len(), 128);
        assert!(!row.to_string().contains("secret"));
        assert!(metadata("loadingFinished", "{}").is_none());
        assert!(metadata("loadingFinished", &" ".repeat(600_000)).is_none());
    }
}
