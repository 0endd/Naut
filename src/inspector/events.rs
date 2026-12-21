use super::*;
use serde_json::Value;

const EVENTS: &[&str] = &[
    "Debugger.scriptParsed",
    "Debugger.paused",
    "Debugger.resumed",
    "Runtime.executionContextsCleared",
    "CSS.styleSheetAdded",
    "CSS.styleSheetRemoved",
    "Overlay.inspectNodeRequested",
    "Overlay.inspectModeCanceled",
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
];

pub(super) struct Events {
    pub monitor: network::Monitor,
    core: ICoreWebView2,
    pub domains: std::collections::HashSet<&'static str>,
}

impl Events {
    pub fn new(page: &WebView, proxy: Proxy, token: u64) -> Result<Self> {
        Ok(Self {
            monitor: network::Monitor::listen(page, proxy, token, EVENTS, "", parse)?,
            core: page.webview(),
            domains: Default::default(),
        })
    }
}

// No instrumentation or paused scripts should survive closing the dock.
impl Drop for Events {
    fn drop(&mut self) {
        for method in [
            "Debugger.disable",
            "Overlay.disable",
            "Performance.disable",
            "CSS.disable",
            "DOM.disable",
            "Runtime.disable",
            "Runtime.releaseObjectGroup",
        ] {
            if !self.domains.contains(method) {
                continue;
            }
            let args = if method == "Runtime.releaseObjectGroup" {
                r#"{"objectGroup":"naut-console"}"#
            } else {
                "{}"
            };
            unsafe {
                let _ = self.core.CallDevToolsProtocolMethod(
                    &HSTRING::from(method),
                    &HSTRING::from(args),
                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        |_, _| Ok(()),
                    )),
                );
            }
        }
    }
}

fn parse(name: &str, raw: &str) -> Option<Value> {
    if raw.len() > 1_500_000 {
        return None;
    }
    let data: Value = serde_json::from_str(raw).ok()?;
    let short = |v: &Value| {
        v.as_str()
            .unwrap_or_default()
            .chars()
            .take(512)
            .collect::<String>()
    };
    let event = match name {
        "Debugger.scriptParsed" => {
            let url = short(&data["url"]);
            if !matches!(url.split(':').next(), Some("http" | "https")) {
                return None;
            }
            json!({"id":short(&data["scriptId"]), "url":url.split(['?','#']).next(), "line":data["startLine"].as_u64(), "column":data["startColumn"].as_u64(),"length":data["length"].as_u64()})
        }
        "Debugger.paused" => {
            let stack=data["callFrames"].as_array()?.iter().take(30).map(|f|json!({
                "function":short(&f["functionName"]), "id":short(&f["location"]["scriptId"]),
                "line":f["location"]["lineNumber"].as_u64()
            })).collect::<Vec<_>>();
            json!({"stack":stack,"reason":short(&data["reason"])})
        }
        "CSS.styleSheetAdded" => {
            let h = &data["header"];
            if !matches!(h["origin"].as_str(), Some("regular" | "inspector")) {
                return None;
            }
            json!({"id":short(&h["styleSheetId"]), "url":short(&h["sourceURL"]).split(['?','#']).next(),
                "inline":h["isInline"].as_bool(),"line":h["startLine"].as_u64(),"length":h["length"].as_u64()})
        }
        "CSS.styleSheetRemoved" => json!({"id":short(&data["styleSheetId"])}),
        "Overlay.inspectNodeRequested" => json!({"node":data["backendNodeId"].as_u64()}),
        "Runtime.consoleAPICalled" => {
            let text = data["args"]
                .as_array()?
                .iter()
                .take(8)
                .map(|a| {
                    if a["value"].is_string() {
                        short(&a["value"])
                    } else if a.get("value").is_some() {
                        a["value"].to_string().chars().take(512).collect()
                    } else {
                        short(&a["description"])
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            json!({"level":short(&data["type"]),"text":text})
        }
        "Runtime.exceptionThrown" => {
            let error = &data["exceptionDetails"];
            let desc = short(&error["exception"]["description"]);
            json!({"level":"error","text":if desc.is_empty(){short(&error["text"])}else{desc}})
        }
        "Debugger.resumed" | "Runtime.executionContextsCleared" | "Overlay.inspectModeCanceled" => {
            json!({})
        }
        _ => return None,
    };
    Some(json!([name, event]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_limits() {
        assert!(
            parse(
                "Debugger.scriptParsed",
                r#"{"url":"chrome-extension://x/script.js"}"#
            )
            .is_none()
        );
        let msg = parse(
            "Debugger.scriptParsed",
            r#"{"url":"https://example.org/app.js?private","scriptId":"7"}"#,
        )
        .unwrap();
        assert_eq!(msg[1]["url"], "https://example.org/app.js");
        assert!(
            parse(
                "Debugger.paused",
                r#"{"callFrames":[{"scopeChain":[{"private":"hidden"}]}]}"#
            )
            .unwrap()
            .to_string()
            .find("private")
            .is_none()
        );
    }
}
