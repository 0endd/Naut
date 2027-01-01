use crate::*;
use serde::Deserialize;
mod events;
mod network;

pub(super) struct Session {
    source: u64,
    pub(super) token: u64,
    network: Option<network::Monitor>,
    events: events::Events,
}

pub(super) const PANEL: &str = "naut-developer-tools";

impl Browser {
    pub fn toggle_inspector(&mut self) -> Result<()> {
        if self.inspector.is_some()
            && self
                .extension_panel
                .as_ref()
                .is_some_and(|(id, _)| id == PANEL)
        {
            self.close_inspector();
            return Ok(());
        }
        if self.page().is_none() || self.is_page_fullscreen() {
            return Err("Open a normal web tab to use Developer Tools.".into());
        }
        self.counter += 1;
        let token = self.counter;
        let source = self.tabs[self.active].id;
        let events = events::Events::new(self.page().unwrap(), self.proxy.clone(), token)?;
        let proxy = self.proxy.clone();
        let first = std::cell::Cell::new(true);
        let view = WebViewBuilder::new()
            .with_environment(self.ui.environment())
            .with_profile_name("Controls")
            .with_incognito(true)
            .with_focused(false)
            .with_visible(false)
            .with_devtools(false)
            .with_browser_accelerator_keys(false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_navigation_handler(move |url| {
                first.replace(false) && (url == "about:blank" || url.starts_with("data:text/html"))
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                if let Ok((action, value)) =
                    serde_json::from_str::<(String, String)>(request.body())
                    && matches!(
                        action.as_str(),
                        "rpc" | "eval" | "close" | "resize" | "network"
                    )
                    && value.len() <= if action == "rpc" { 540_000 } else { 16_384 }
                {
                    let _ = proxy.send_event(Msg::InspectorAction(token, action, value));
                }
            })
            .with_html(inspector_html())
            .build_as_child(&self.window)?;
        shortcuts(&view, self.proxy.clone(), ShortcutTarget::Window(self.window.id()), self.bindings.clone())?;
        if self.prefs.saver {
            let _ = view.set_memory_usage_level(wry::MemoryUsageLevel::Low);
        }
        self.inspector = Some(Session {
            events,
            source,
            token,
            network: None,
        });
        self.panel.clear();
        self.extension_panel = Some((PANEL.into(), view));
        self.layout();
        if let Some((_, view)) = &self.extension_panel {
            let _ = view.focus();
        }
        Ok(())
    }

    pub fn clear_extension_panel(&mut self) {
        self.inspector = None;
        self.extension_panel = None;
    }

    pub fn close_inspector(&mut self) {
        if self
            .extension_panel
            .as_ref()
            .is_some_and(|(id, _)| id == PANEL)
        {
            self.clear_extension_panel();
            self.layout();
            self.focus();
        }
    }

    fn inspector_is_open(&self, token: u64) -> bool {
        self.prefs.devtools
            && self
                .inspector
                .as_ref()
                .is_some_and(|s| s.source == self.tabs[self.active].id && s.token == token)
            && self
                .extension_panel
                .as_ref()
                .is_some_and(|(id, _)| id == PANEL)
    }

    pub fn inspector_action(&mut self, token: u64, action: &str, value: String) -> Result<()> {
        if !self.inspector_is_open(token) {
            return Ok(());
        }
        if action == "close" {
            self.close_inspector();
            return Ok(());
        }
        if action == "resize" {
            if let Ok(height) = value.parse::<u32>() {
                let height = height.clamp(120, 1000);
                if self.inspector_height != height {
                    self.inspector_height = height;
                    self.layout();
                }
            }
            return Ok(());
        }
        let Some(page) = self.tabs[self.active].page.as_ref() else {
            return Ok(());
        };
        let proxy = self.proxy.clone();
        match action {
            "network" => {
                let monitor = match value.as_str() {
                    "start" => match network::Monitor::attach(page, proxy, token) {
                        Ok(monitor) => Some(monitor),
                        Err(_) => {
                            self.inspector_report(
                                token,
                                "network-error",
                                "Cannot monitor this page.".into(),
                            );
                            return Ok(());
                        }
                    },
                    "stop" => None,
                    _ => return Ok(()),
                };
                if let Some(session) = &mut self.inspector {
                    session.network = monitor;
                }
                self.inspector_report(token, "network-state", value);
            }
            "rpc" => {
                let request: InspectorRequest = serde_json::from_str(&value)?;
                let (method, mut params) = request.command.protocol();
                if method == "Storage.getUsageAndQuota" {
                    let url = url::Url::parse(&page.url()?)?;
                    if !matches!(url.scheme(), "http" | "https") {
                        self.inspector_report(token,"rpc",json!({"id":request.id,"error":"Open an HTTP or HTTPS page to inspect storage."}).to_string());
                        return Ok(());
                    }
                    params["origin"] = url.origin().ascii_serialization().into();
                }
                if let Some(disable) = match method {
                    "DOM.enable" => Some("DOM.disable"),
                    "CSS.enable" => Some("CSS.disable"),
                    "Debugger.enable" => Some("Debugger.disable"),
                    "Runtime.enable" => Some("Runtime.disable"),
                    "Performance.enable" => Some("Performance.disable"),
                    "Overlay.enable" => Some("Overlay.disable"),
                    _ => None,
                } {
                    self.inspector
                        .as_mut()
                        .unwrap()
                        .events
                        .domains
                        .insert(disable);
                }
                let id = request.id;
                let args = windows::core::HSTRING::from(params.to_string());
                unsafe {
                    page.webview().CallDevToolsProtocolMethod(
                        &windows::core::HSTRING::from(method),
                        &args,
                        &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                            Box::new(move |status, response| {
                                let reply = if status.is_err() {
                                    json!({"id": id, "error": "The page could not complete this inspection request."})
                                } else if response.len() > 1_500_000 {
                                    json!({"id": id, "error": "This part of the page contains too much data to display."})
                                } else {
                                    match serde_json::from_str::<serde_json::Value>(&response) {
                                        Ok(result) => json!({"id": id, "result": result}),
                                        Err(_) => json!({"id": id, "error": "The page returned an unreadable response."}),
                                    }
                                };
                                let _ = proxy.send_event(Msg::InspectorReport(token, "rpc", reply.to_string()));
                                Ok(())
                            }),
                        ),
                    )?;
                }
            }
            "eval" => {
                self.inspector
                    .as_mut()
                    .unwrap()
                    .events
                    .domains
                    .insert("Runtime.releaseObjectGroup");
                let params = windows::core::HSTRING::from(
                    json!({
                        "expression": value,
                        "objectGroup":"naut-console",
                        "returnByValue": false,
                        "generatePreview": true,
                        "silent": true,
                        "allowUnsafeEvalBlockedByCSP": false
                    })
                    .to_string(),
                );
                unsafe {
                    page.webview().CallDevToolsProtocolMethod(
                        windows::core::w!("Runtime.evaluate"),
                        &params,
                        &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                            Box::new(move |status, response| {
                                let text = if status.is_err() {
                                    "The page could not evaluate that expression.".into()
                                } else {
                                    let result: serde_json::Value =
                                        serde_json::from_str(&response).unwrap_or_default();
                                    result
                                        .pointer("/exceptionDetails/exception/description")
                                        .or_else(|| result.pointer("/result/description"))
                                        .and_then(|v| v.as_str())
                                        .map(str::to_owned)
                                        .or_else(|| {
                                            result.pointer("/result/value").map(|v| v.to_string())
                                        })
                                        .unwrap_or_else(|| "undefined".into())
                                };
                                let _ = proxy.send_event(Msg::InspectorReport(
                                    token,
                                    "console",
                                    text.chars().take(8192).collect(),
                                ));
                                Ok(())
                            }),
                        ),
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn refresh_inspector_document(&self) {
        if let Some(session) = &self.inspector
            && self.inspector_is_open(session.token)
            && let Some((_, view)) = &self.extension_panel
        {
            let _ = view.evaluate_script("window.refreshInspector?.()");
        }
    }

    pub fn flush_inspector(&self, token: u64) {
        if self.inspector_is_open(token)
            && let Some(session) = &self.inspector
            && let Some((_, view)) = &self.extension_panel
        {
            if let Some(monitor) = &session.network {
                let batch = monitor.drain();
                if !batch.is_empty() {
                    let _ =
                        view.evaluate_script(&format!("window.receiveNetwork({})", json!(batch)));
                }
            }
            let batch = session.events.monitor.drain();
            if !batch.is_empty() {
                let _ = view.evaluate_script(&format!("window.receiveTools({})", json!(batch)));
            }
        }
    }

    pub fn inspector_report(&self, token: u64, kind: &'static str, value: String) {
        if self.inspector_is_open(token)
            && let Some((_, view)) = &self.extension_panel
        {
            let _ =
                view.evaluate_script(&format!("window.report({},{})", json!(kind), json!(value)));
        }
    }
}

fn inspector_html() -> String {
    include_str!("inspector.html")
        .replace("/* INSPECTOR_STYLE */", include_str!("inspector.css"))
        .replace("/* INSPECTOR_SCRIPT */", include_str!("inspector_ui.js"))
        .replace("/* NETWORK_SCRIPT */", include_str!("inspector/network.js"))
        .replace("/* TOOLS_SCRIPT */", include_str!("inspector/tools.js"))
        .replace("/* TOOLS_STYLE */", include_str!("inspector/tools.css"))
}

#[derive(Deserialize)]
struct InspectorRequest {
    id: u32,
    #[serde(flatten)]
    command: InspectorCommand,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum InspectorCommand {
    OverlayEnable,
    Inspect {
        enabled: bool,
    },
    RuntimeEnable,
    ClearConsole,
    DebugEnable,
    Script {
        script: String,
    },
    Pause,
    Resume,
    StepOver,
    StepInto,
    StepOut,
    Break {
        script: String,
        line: u32,
        column: u32,
    },
    RemoveBreak {
        breakpoint: String,
    },
    Sheet {
        sheet: String,
    },
    EditSheet {
        sheet: String,
        text: String,
    },
    PerformanceEnable,
    PerformanceDisable,
    Metrics,
    Heap,
    Counters,
    Collect,
    Storage,
    Frames,
    Accessibility,
    DomEnable,
    CssEnable,
    Document,
    Children {
        node: u32,
    },
    Frontend {
        node: u32,
    },
    Styles {
        node: u32,
    },
    Computed {
        node: u32,
    },
    BoxModel {
        node: u32,
    },
    Search {
        query: String,
    },
    SearchResults {
        search: String,
        count: u32,
    },
    EndSearch {
        search: String,
    },
    Describe {
        node: u32,
    },
}

impl InspectorCommand {
    fn protocol(self) -> (&'static str, serde_json::Value) {
        match self {
            Self::OverlayEnable => ("Overlay.enable", json!({})),
            Self::Inspect { enabled } => (
                "Overlay.setInspectMode",
                json!({"mode":if enabled{"searchForNode"}else{"none"},"highlightConfig":{"showInfo":true,"showStyles":true,"contentColor":{"r":55,"g":150,"b":255,"a":0.35},"paddingColor":{"r":120,"g":210,"b":100,"a":0.4},"marginColor":{"r":255,"g":185,"b":90,"a":0.35}}}),
            ),
            Self::RuntimeEnable => ("Runtime.enable", json!({})),
            Self::ClearConsole => (
                "Runtime.releaseObjectGroup",
                json!({"objectGroup":"naut-console"}),
            ),
            Self::DebugEnable => ("Debugger.enable", json!({"maxScriptsCacheSize":2000000})),
            Self::Script { script } => ("Debugger.getScriptSource", json!({"scriptId":script})),
            Self::Pause => ("Debugger.pause", json!({})),
            Self::Resume => ("Debugger.resume", json!({})),
            Self::StepOver => ("Debugger.stepOver", json!({})),
            Self::StepInto => ("Debugger.stepInto", json!({})),
            Self::StepOut => ("Debugger.stepOut", json!({})),
            Self::Break {
                script,
                line,
                column,
            } => (
                "Debugger.setBreakpoint",
                json!({"location":{"scriptId":script,"lineNumber":line,"columnNumber":column}}),
            ),
            Self::RemoveBreak { breakpoint } => (
                "Debugger.removeBreakpoint",
                json!({"breakpointId":breakpoint}),
            ),
            Self::Sheet { sheet } => ("CSS.getStyleSheetText", json!({"styleSheetId":sheet})),
            Self::EditSheet { sheet, text } => (
                "CSS.setStyleSheetText",
                json!({"styleSheetId":sheet,"text":text}),
            ),
            Self::PerformanceEnable => ("Performance.enable", json!({})),
            Self::PerformanceDisable => ("Performance.disable", json!({})),
            Self::Metrics => ("Performance.getMetrics", json!({})),
            Self::Heap => ("Runtime.getHeapUsage", json!({})),
            Self::Counters => ("Memory.getDOMCounters", json!({})),
            Self::Collect => ("HeapProfiler.collectGarbage", json!({})),
            Self::Storage => ("Storage.getUsageAndQuota", json!({})),
            Self::Frames => ("Page.getFrameTree", json!({})),
            Self::Accessibility => ("Accessibility.getFullAXTree", json!({"depth":5})),
            Self::DomEnable => ("DOM.enable", json!({})),
            Self::CssEnable => ("CSS.enable", json!({})),
            Self::Document => ("DOM.getDocument", json!({"depth": 1})),
            Self::Children { node } => (
                "DOM.describeNode",
                json!({"backendNodeId": node, "depth": 1}),
            ),
            Self::Frontend { node } => (
                "DOM.pushNodesByBackendIdsToFrontend",
                json!({"backendNodeIds": [node]}),
            ),
            Self::Styles { node } => ("CSS.getMatchedStylesForNode", json!({"nodeId": node})),
            Self::Computed { node } => ("CSS.getComputedStyleForNode", json!({"nodeId": node})),
            Self::BoxModel { node } => ("DOM.getBoxModel", json!({"backendNodeId": node})),
            Self::Search { query } => (
                "DOM.performSearch",
                json!({"query": query.chars().take(250).collect::<String>()}),
            ),
            Self::SearchResults { search, count } => (
                "DOM.getSearchResults",
                json!({"searchId": search, "fromIndex": 0, "toIndex": count.min(30)}),
            ),
            Self::EndSearch { search } => ("DOM.discardSearchResults", json!({"searchId": search})),
            Self::Describe { node } => ("DOM.describeNode", json!({"nodeId": node})),
        }
    }
}
