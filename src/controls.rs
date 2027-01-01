//! Keep the controls view in sync without re-sending preferences on every tab event.
use super::*;

// Preserve the toolbar's own right-click actions. In editable fields use
// WebView2's native editing commands, which support paste and undo directly.
pub fn install_edit_menu(ui: &WebView) -> Result<()> {
    unsafe {
        let mut token = 0;
        ui.webview()
            .cast::<ICoreWebView2_11>()?
            .add_ContextMenuRequested(
                &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        let mut editable = windows::core::BOOL::default();
                        args.ContextMenuTarget()?.IsEditable(&mut editable)?;
                        if !editable.as_bool() {
                            args.SetHandled(true)?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Configuration<'a> {
    extension_panel: Option<&'a str>,
    video: u64,
    picture: u64,
    sound: u64,
    processing: bool,
    saved_profile: bool,
    incognito: bool,
    idm_available: bool,
    idm_enabled: bool,
    winrar_available: bool,
    extractor_name: Option<&'a str>,
    ubo: bool,
    maximized: bool,
    muted: bool,
    stream: bool,
    panel: &'a str,
    tor: crate::tor::Info,
    update: crate::updater::Info,
    sessions: serde_json::Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity<'a> {
    active: usize,
    floating: bool,
    bar: bool,
    page_zoom: Option<u16>,
    login_origin: Option<String>,
    recent_revision: u64,
    star: bool,
    preview: [usize; 5],
    status: &'a str,
    import_notes: &'a [String],
    app_bound_cookies: usize,
    needs_import_password: bool,
    login_count: usize,
    revision: u64,
    counts: [usize; 3],
    warning: &'a str,
    bookmark_undo: Option<(u64, &'static str)>,
    back: bool,
    forward: bool,
}

// Only keep the fields painted by the toolbar. Never hold a page or a WebView
// alive just to compare the previous frame. Text is copied only on a change.
#[derive(Debug, Serialize)]
struct PaintedTab {
    private: bool,
    id: u64,
    title: String,
    url: String,
    loading: bool,
    playing: bool,
    has_media: bool,
    colour: Option<String>,
    volume: u8,
    unloaded: bool,
    crashed: bool,
}

impl From<&Tab> for PaintedTab {
    fn from(t: &Tab) -> Self {
        Self {
            private: t.private,
            id: t.id,
            title: t.title.clone(),
            url: t.url.clone(),
            loading: t.loading,
            playing: t.playing,
            has_media: t.has_media,
            colour: t.colour.clone(),
            volume: t.volume,
            unloaded: t.unloaded,
            crashed: t.crashed,
        }
    }
}

impl PaintedTab {
    fn matches(&self, t: &Tab) -> bool {
        self.id == t.id
            && self.private == t.private
            && self.loading == t.loading
            && self.playing == t.playing
            && self.has_media == t.has_media
            && self.volume == t.volume
            && self.unloaded == t.unloaded
            && self.crashed == t.crashed
            && self.colour == t.colour
            && self.title == t.title
            && self.url == t.url
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum TabChanges<'a> {
    Replace(&'a [Tab]),
    Edit(Vec<(usize, &'a Tab)>),
}

impl<'a> TabChanges<'a> {
    fn between(old: &[PaintedTab], tabs: &'a [Tab]) -> Self {
        if old.len() != tabs.len() {
            return Self::Replace(tabs);
        }
        let mut edits = Vec::new();
        for (index, (prev, tab)) in old.iter().zip(tabs).enumerate() {
            if prev.id != tab.id {
                return Self::Replace(tabs);
            }
            if !prev.matches(tab) {
                edits.push((index, tab));
            }
        }
        Self::Edit(edits)
    }
    fn commit(self, old: &mut Vec<PaintedTab>) {
        match self {
            Self::Replace(tabs) => *old = tabs.iter().map(PaintedTab::from).collect(),
            Self::Edit(edits) => {
                for (index, t) in edits {
                    old[index] = t.into();
                }
            }
        }
    }
}

// Compare the actual wire data. No manual dirty bits for settings or extensions.
// Always commit a frame after WebView2 accepts the update, never before.
#[derive(Default)]
pub struct Frame {
    prefs: String,
    extensions: String,
    configuration: String,
    activity: String,
    tabs: Vec<PaintedTab>,
}
impl Frame {
    pub fn clear(&mut self) {
        self.prefs.clear();
        self.extensions.clear();
        self.configuration.clear();
        self.activity.clear();
        self.tabs.clear();
    }
    #[cfg(test)]
    fn script(&self, previous: &Self, changes: &TabChanges<'_>, active: usize) -> Option<String> {
        self.script_with_settings(previous, changes, active, None)
    }
    fn script_with_settings(
        &self,
        previous: &Self,
        changes: &TabChanges<'_>,
        active: usize,
        settings: Option<&Settings>,
    ) -> Option<String> {
        let config = !self.configuration.is_empty() && self.configuration != previous.configuration;
        let activity = self.activity != previous.activity;
        let prefs = !self.prefs.is_empty() && self.prefs != previous.prefs;
        let extensions = !self.extensions.is_empty() && self.extensions != previous.extensions;
        let no_edits = matches!(changes, TabChanges::Edit(edits) if edits.is_empty());
        if !config && !activity && !prefs && !extensions {
            if no_edits {
                return None;
            }
            // Only the strip depends on inactive tabs, except for the close-to-tray
            // action, which depends on whether any non-private tab is open.
            if let TabChanges::Edit(edits) = changes
                && edits
                    .iter()
                    .all(|(i, t)| *i != active && previous.tabs[*i].private == t.private)
            {
                return Some(format!(
                    "window.receiveBackground?.({})",
                    serde_json::to_string(edits).expect("serializable tab changes")
                ));
            }
        }
        // Keep the derived layout out of preferences written back to disk.
        let with_menus = settings.filter(|_| prefs).map(|p| {
            format!(
                "Object.defineProperty({},'menus',{{value:{}}})",
                self.prefs,
                serde_json::to_string(&menu_plan::plan(p)).expect("menu plan")
            )
        });
        // Send large lists only when changed. The UI can use object identity
        // rather than re-serializing the extensions on every settings update.
        Some(format!(
            "window.receiveFrame?.({},{},{},{}{})",
            if config { &self.configuration } else { "null" },
            if activity { &self.activity } else { "null" },
            if prefs {
                with_menus.as_deref().unwrap_or(&self.prefs)
            } else {
                "null"
            },
            if extensions { &self.extensions } else { "null" },
            if no_edits {
                String::new()
            } else {
                format!(
                    ",{}",
                    serde_json::to_string(changes).expect("serializable tab changes")
                )
            }
        ))
    }
}

impl Browser {
    pub fn resume_controls(&self) {
        self.end_native();
        // A focus change is common between the address bar and a page. Only
        // wake a suspended view, and keep its cached memory level in sync.
        if is_suspended(&self.ui) {
            wake(&self.ui);
            self.ui_low.set(false);
        }
        self.sync_ui_memory();
    }

    fn serialize_configuration(&self) -> String {
        let config = Configuration {
            extension_panel: self.extension_panel.as_ref().map(|(id, _)| id.as_str()),
            video: self.video,
            picture: self.picture,
            sound: self.sound,
            processing: self.processing,
            saved_profile: self.saved_profile,
            incognito: self.incognito,
            idm_available: self.extensions.idm.available(),
            idm_enabled: self.extensions.idm.enabled(),
            winrar_available: self.winrar.available(),
            extractor_name: self.winrar.backend_name(),
            ubo: self.blocker_enabled(),
            maximized: crate::resize::maximized(self.hwnd()),
            muted: self.muted,
            stream: privacy::protected(self.hwnd()),
            panel: &self.panel,
            tor: self.tor.info(),
            update: self.update.clone(),
            sessions: self.recovery.summary(),
        };
        serde_json::to_string(&config).expect("serializable settings")
    }

    fn serialize_activity(&self) -> String {
        let page = self.page();
        let active = &self.tabs[self.active];
        let (back,forward)=if page.is_some(){active.navigation_buttons()}else{(false,false)};
        let activity = Activity {
            active: self.active,
            floating: self.player.is_some(),
            bar: self.toolbar(),
            page_zoom: page.map(|_| active.zoom),
            login_origin: self
                .settings_source()
                .and_then(|tab| icons::origin(&tab.url)),
            recent_revision: self.recent.revision,
            star: self.bookmarks.find(&self.library, &active.url).is_some(),
            preview: self.pending.counts(),
            status: &self.import_status,
            import_notes: &self.pending.notes,
            app_bound_cookies: self.pending.app_bound_cookies,
            needs_import_password: self.pending.needs_password,
            login_count: self.login_count,
            revision: self.revision,
            counts: self.library.counts(),
            warning: &self.warning,
            bookmark_undo: self.bookmark_undo.offer(),
            back,
            forward,
        };
        serde_json::to_string(&activity).expect("serializable tabs")
    }

    pub fn render(&self) {
        self.render_frame(false);
    }

    pub fn render_frame(&self, activity_only: bool) {
        if self.tray.is_some() {
            return;
        }
        if self.native_active() {
            if !self.native_render() {
                self.end_native();
            }
            return;
        }
        if !self.deferred_icons.borrow().is_empty() && !is_suspended(&self.ui) {
            self.flush_deferred_icons();
        }
        let partial = activity_only && !self.painting.borrow().configuration.is_empty();
        let frame = Frame {
            prefs: if partial {
                String::new()
            } else {
                serde_json::to_string(&self.prefs).expect("serializable preferences")
            },
            extensions: if partial {
                String::new()
            } else {
                serde_json::to_string(self.extensions.list()).expect("serializable extensions")
            },
            configuration: if partial {
                // Tab notifications cannot change the user's settings. Skip asking
                // WebView2 about extensions and serializing preferences in this path.
                String::new()
            } else {
                self.serialize_configuration()
            },
            activity: self.serialize_activity(),
            tabs: Vec::new(),
        };
        let changes = TabChanges::between(&self.painting.borrow().tabs, &self.tabs);
        let script = frame.script_with_settings(
            &self.painting.borrow(),
            &changes,
            self.active,
            Some(&self.prefs),
        );
        if let Some(script) = script
            && self.ui.evaluate_script(&script).is_ok()
        {
            let mut previous = self.painting.borrow_mut();
            if !frame.configuration.is_empty() {
                previous.configuration = frame.configuration;
                previous.prefs = frame.prefs;
                previous.extensions = frame.extensions;
            }
            previous.activity = frame.activity;
            changes.commit(&mut previous.tabs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Frame {
        fn without_tabs(&self, old: &Self) -> Option<String> {
            self.script(old, &TabChanges::Edit(vec![]), 0)
        }
    }

    #[test]
    fn tab_frames_preserve_order_and_only_send_visible_changes() {
        let mut frame = Frame::default();
        let mut tabs = vec![Tab::new(10), Tab::new(11), Tab::new(12)];
        let first = TabChanges::between(&frame.tabs, &tabs);
        assert!(matches!(first, TabChanges::Replace(_)));
        first.commit(&mut frame.tabs);
        tabs[1].zoom = 110;
        assert!(
            frame
                .script(&frame, &TabChanges::between(&frame.tabs, &tabs), 0)
                .is_none()
        );
        let t = &mut tabs[1];
        t.url = "https://music.youtube.com/".into();
        t.title = "Music \"live\"".into();
        t.has_media = true;
        t.playing = true;
        t.volume = 49;
        t.colour = Some("#feffff".into());
        let edit = TabChanges::between(&frame.tabs, &tabs);
        assert_eq!(
            serde_json::to_value(&edit).unwrap(),
            serde_json::json!({"edit":[[1,tabs[1]]]})
        );
        let bg = frame.script(&frame, &edit, 0).unwrap();
        assert!(bg.starts_with("window.receiveBackground?.("));
        assert!(
            frame
                .script(&frame, &edit, 1)
                .unwrap()
                .starts_with("window.receiveFrame?.(")
        );
        let next = Frame {
            activity: "{}".into(),
            ..Default::default()
        };
        assert!(
            next.script(&frame, &edit, 0)
                .unwrap()
                .starts_with("window.receiveFrame?.(")
        );
        edit.commit(&mut frame.tabs);
        assert_eq!(
            serde_json::to_value(&frame.tabs).unwrap(),
            serde_json::to_value(&tabs).unwrap()
        );
        tabs[2].private = true;
        tabs[2].unloaded = true;
        let edit = TabChanges::between(&frame.tabs, &tabs);
        assert!(
            frame
                .script(&frame, &edit, 0)
                .unwrap()
                .starts_with("window.receiveFrame?.(")
        );
        edit.commit(&mut frame.tabs);
        tabs.swap(1, 2);
        assert!(matches!(
            TabChanges::between(&frame.tabs, &tabs),
            TabChanges::Replace(_)
        ));
        frame.clear();
        assert!(matches!(
            TabChanges::between(&frame.tabs, &tabs),
            TabChanges::Replace(_)
        ));
    }

    #[test]
    #[ignore = "manual controls bridge benchmark"]
    fn profile_tab_messages() {
        for count in [2, 24, 100] {
            let mut frame = Frame::default();
            let mut tabs: Vec<_> = (1..=count)
                .map(|id| {
                    let mut t = Tab::new(id);
                    t.url = format!("https://site{id}.invalid/");
                    t.title = format!("Example {id}");
                    t
                })
                .collect();
            TabChanges::between(&[], &tabs).commit(&mut frame.tabs);
            tabs[1].title = "Updated title".into();
            let payload = frame
                .script(&frame, &TabChanges::between(&frame.tabs, &tabs), 0)
                .unwrap();
            let old = serde_json::to_string(&tabs).unwrap();
            eprintln!(
                "{count} tabs, full array {} bytes, new background script {} bytes",
                old.len(),
                payload.len()
            );
            assert!(payload.len() < old.len());
        }
    }

    #[test]
    #[ignore = "manual end to end WebView2 tab edit benchmark"]
    fn profile_native_edits() -> Result<()> {
        use tao::platform::windows::EventLoopBuilderExtWindows;
        let events = EventLoopBuilder::<Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        let parent = WindowBuilder::new().with_visible(false).build(&events)?;
        let temp = tempfile::tempdir()?;
        let mut ctx = WebContext::new(Some(temp.path().join("EditBench")));
        let (tx, rx) = std::sync::mpsc::channel();
        let ui = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_visible(false)
            .with_bounds(rect(0, 0, 1200, 760))
            .with_ipc_handler(move |request| {
                if let Ok((op, _)) = serde_json::from_str::<(String, String)>(request.body())
                    && op == "ready"
                {
                    let _ = tx.send(());
                }
            })
            .with_html(ui_html())
            .build_as_child(&parent)?;
        webview2_com::wait_with_pump(rx)?;
        let read_title = || -> Result<String> {
            let (tx, rx) = std::sync::mpsc::channel();
            ui.evaluate_script_with_callback(
                "(()=>{void document.body.offsetWidth;return slots.get(2).querySelector('.tab span').textContent})()",
                move |v| { let _ = tx.send(v); })?;
            Ok(webview2_com::wait_with_pump(rx)?)
        };
        for count in [2, 24] {
            let mut tabs: Vec<_> = (1..=count)
                .map(|id| {
                    let mut t = Tab::new(id);
                    t.url = format!("https://site{id}.invalid/");
                    t.title = format!("Example {id}");
                    t
                })
                .collect();
            let mut prefs = Settings::default();
            prefs.motion = false;
            let state = json!({"prefs":prefs,"bar":true,"active":0,"tabs":tabs,"panel":"","revision":0,
                "muted":true,"counts":[1,0,0],"preview":[0,0,0,0,0],"status":"","stream":true,"ubo":true,"warning":""});
            ui.evaluate_script(&format!("update({state})"))?;
            assert_eq!(read_title()?, r#""Example 2""#);
            let mut frame = Frame::default();
            let mut timings = [Vec::new(), Vec::new()];
            for pass in 0..8 {
                for mode in [pass % 2, 1 - pass % 2] {
                    TabChanges::Replace(&tabs).commit(&mut frame.tabs);
                    let start = Instant::now();
                    for i in 0..100 {
                        tabs[1].title = format!("Track {pass}-{mode}-{i}");
                        if mode == 0 {
                            let all = serde_json::to_string(&tabs)?;
                            ui.evaluate_script(&format!(
                                "window.receiveFrame?.(null,{{\"tabs\":{all}}},null,null)"
                            ))?;
                        } else {
                            let changes = TabChanges::between(&frame.tabs, &tabs);
                            ui.evaluate_script(&frame.script(&frame, &changes, 0).unwrap())?;
                            changes.commit(&mut frame.tabs);
                        }
                    }
                    let title = read_title()?;
                    let elapsed = start.elapsed();
                    assert_eq!(title, serde_json::to_string(&tabs[1].title)?);
                    if pass > 0 {
                        timings[mode].push(elapsed);
                    }
                }
            }
            for run in &mut timings {
                run.sort_unstable();
            }
            eprintln!(
                "{count} tabs, median per 100 background titles incl. WebView2, full {:?}, Rust {:?}",
                timings[0][3], timings[1][3]
            );
        }
        Ok(())
    }

    #[test]
    fn extension_list_is_only_sent_on_change() {
        let mut frame = Frame {
            configuration: r#"{"muted":true}"#.into(),
            prefs: "{}".into(),
            extensions: "[]".into(),
            activity: "{}".into(),
            tabs: Vec::new(),
        };
        let old = Frame {
            extensions: "[]".into(),
            ..Default::default()
        };
        assert_eq!(
            frame.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.({"muted":true},{},{},null)"#
        );
        frame.extensions = "[1]".into();
        assert_eq!(
            frame.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.({"muted":true},{},{},[1])"#
        );
    }

    #[test]
    fn only_changed_parts_cross_the_bridge_and_reset_resends_both() {
        let mut old = Frame {
            configuration: r#"{"prefs":{}}"#.into(),
            activity: r#"{"active":0}"#.into(),
            ..Default::default()
        };
        assert!(old.without_tabs(&old).is_none());
        let mut next = Frame {
            configuration: old.configuration.clone(),
            activity: r#"{"active":1}"#.into(),
            ..Default::default()
        };
        assert_eq!(
            next.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.(null,{"active":1},null,null)"#
        );
        next.configuration.clear();
        assert_eq!(
            next.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.(null,{"active":1},null,null)"#
        );
        next.activity.clone_from(&old.activity);
        assert!(next.without_tabs(&old).is_none());
        next.configuration = r#"{"muted":true}"#.into();
        assert_eq!(
            next.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.({"muted":true},null,null,null)"#
        );
        old.clear();
        assert_eq!(
            next.without_tabs(&old).unwrap(),
            r#"window.receiveFrame?.({"muted":true},{"active":0},null,null)"#
        );
    }
}
