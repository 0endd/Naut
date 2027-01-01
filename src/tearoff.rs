//! Each top-level window owns its tab strip and WebViews. Keep the profile,
//! bookmark library and site services shared on the existing UI thread.
use super::*;
use std::{cell::Cell, rc::Rc};
use tao::event_loop::EventLoopWindowTarget;

#[derive(Clone)]
pub(crate) struct Replies(pub Proxy, pub Option<tao::window::WindowId>);
impl Replies {
    pub(crate) fn send_event(
        &self,
        msg: Msg,
    ) -> std::result::Result<(), tao::event_loop::EventLoopClosed<Msg>> {
        let msg = match self.1 {
            Some(id) => Msg::InWindow(id, Box::new(msg)),
            None => msg,
        };
        self.0.send_event(msg)
    }
}

pub(super) fn builder(incognito: bool) -> WindowBuilder {
    WindowBuilder::new()
        .with_title(if incognito {
            "Naut · Incognito"
        } else {
            "Naut"
        })
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_visible(false)
        .with_theme(Some(Theme::Dark))
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_taskbar_icon(Icon::from_resource(32512, None).ok())
        .with_inner_size(LogicalSize::new(1220., 810.))
        .with_min_inner_size(LogicalSize::new(700., 490.))
        .with_background_color((18, 17, 29, 255))
}

pub(super) fn controls(
    builder: WebViewBuilder<'_>,
    window: &Window,
    native: bool,
    proxy: &Proxy,
    bindings: &bindings::Bindings,
    icon_source: icons::SharedIcons,
    media_root: PathBuf,
    media: std::sync::Arc<std::sync::Mutex<desktop::Desktop>>,
) -> Result<(WebView, Rc<Cell<bool>>)> {
    let id = window.id();
    let ipc = proxy.clone();
    let allow_ui_load = std::rc::Rc::new(std::cell::Cell::new(true));
    let allow_nav = allow_ui_load.clone();
    let ui = builder
        .with_initialization_script(if native {
            "window.nautNative=true"
        } else {
            "void 0"
        })
        .with_profile_name("Controls")
        .with_browser_extensions_enabled(true)
        .with_incognito(true)
        .with_devtools(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(true)
        .with_background_color((18, 17, 29, 255))
        .with_navigation_handler(move |s| {
            allow_nav.replace(false) && (s == "about:blank" || s.starts_with("data:text/html"))
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok((action, arg)) = serde_json::from_str::<(String, String)>(req.body()) {
                let _ = ipc.send_event(Msg::InWindow(id, Box::new(Msg::Command(action, arg))));
            }
        })
        .with_asynchronous_custom_protocol("naut".into(), move |_, request, reply| {
            if request.uri().path() == icons::ICON_PATH {
                let response = icons::response(&icon_source.read().unwrap(), request.uri());
                reply.respond(response);
                return;
            }
            desktop::respond(media_root.clone(), media.clone(), request, reply)
        })
        .with_html(ui_html())
        .build_as_child(window)?;
    unsafe {
        let settings = ui.webview().Settings()?;
        settings.SetIsZoomControlEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings5>()?
            .SetIsPinchZoomEnabled(false)?;
        ui.controller()
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        let ui_crash_proxy = proxy.clone();
        let mut crash_token = 0;
        let _ = ui.webview().add_ProcessFailed(
            &webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    if args.ProcessFailedKind(&mut kind).is_ok()
                        && matches!(
                            kind,
                            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                                | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                                | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                        )
                    {
                        let _ =
                            ui_crash_proxy.send_event(Msg::InWindow(id, Box::new(Msg::UiCrashed)));
                    }
                }
                Ok(())
            })),
            &mut crash_token,
        );
    }
    controls::install_edit_menu(&ui)?;
    shortcuts(&ui, proxy.clone(), ShortcutTarget::Window(id), bindings.clone())?;
    Ok((ui, allow_ui_load))
}

// Park only the per-window fields between event callbacks. No tab, history
// buffer or user data is cloned when switching the event recipient.
macro_rules! frame_state {
    ($($name:ident : $ty:ty),* $(,)?) => {
        pub(super) struct Frame {$(pub(super) $name:$ty,)*}
        impl Frame {
            fn exchange(&mut self, app:&mut Browser){
                $(std::mem::swap(&mut self.$name,&mut app.$name);)*
            }
        }
    };
}

frame_state! {
    tabs: Vec<Tab>,
    active: usize,
    closed: Vec<ClosedTab>,
    prepared: Option<Tab>,
    prepare_at: Option<Instant>,
    listening: listening::Listening,
    player: Option<player::Player>,
    probe: Option<(u64, u64)>,
    dock_anchor: [f64; 2],
    dock_width: f64,
    panel: String,
    muted: bool,
    video_poll_at: Option<Instant>,
    recovery: recovery::Recovery,
    min_probe: Option<(u64, u64)>,
    video_cache_low: Option<u64>,
    downloads_open: bool,
    extension_panel: Option<(String, WebView)>,
    inspector: Option<inspector::Session>,
    inspector_height: u32,
    init_error: String,
    warning: String,
    desktop_request: u64,
    desktop: std::sync::Arc<std::sync::Mutex<desktop::Desktop>>,
    pending: import::PendingImport,
    import_status: String,
    detected: Vec<detection::Source>,
    scan_id: u64,
    login_exports: Vec<detection::LoginExport>,
    painting: std::cell::RefCell<controls::Frame>,
    setting_index: settings_search::Index,
    menu_holes: std::cell::RefCell<Vec<[i32; 4]>>,
    clipped: std::cell::Cell<bool>,
    ui_low: std::cell::Cell<bool>,
    deferred_icons: std::cell::RefCell<std::collections::HashSet<String>>,
    native: Option<native_bar::Host>,
    ui: WebView,
    window: std::rc::Rc<Window>,
    allow_ui_load: std::rc::Rc<std::cell::Cell<bool>>,
    ui_ready: bool,
    page_fullscreen: Option<u64>,
    user_fullscreen: bool,
    pending_protocol: Option<(u64, u64, String)>,
    memory_watch_at: Option<Instant>,
    resident_trim_at: Option<Instant>,
    resize_check_at: Option<Instant>,
    startup_cleanup: Option<Instant>,
    unloaded_origin: Option<(bool, url::Origin)>,
    last_shared_cleanup: Option<Instant>,
    last_resident_trim: Option<Instant>,
    startup: bool,
}

impl Browser {
    pub(super) fn replies(&self) -> Replies {
        Replies(self.proxy.clone(), Some(self.window.id()))
    }
    pub(super) fn each_frame(
        &mut self,
        mut apply: impl FnMut(&mut Browser) -> Result<()>,
    ) -> Result<()> {
        apply(self)?;
        for i in 0..self.windows.len() {
            self.switch_frame(i);
            let result = apply(self);
            self.switch_frame(i);
            result?;
        }
        Ok(())
    }
    pub(super) fn prepare_preferences(&mut self, prefs: &Settings) -> Result<()> {
        self.end_native();
        let current = self.active;
        if prefs.zoom != self.prefs.zoom {
            for (i, t) in self.tabs.iter_mut().enumerate() {
                t.zoom = prefs.zoom;
                t.pending_zoom = i != current && t.reduced && t.page.is_some();
                if t.pending_zoom { continue; }
                if let Some(page) = &t.page {
                    page.zoom(prefs.zoom as f64 / 100.)?;
                }
            }
        }
        if (self.prefs.saver && !prefs.saver) || (self.prefs.unload_idle && !prefs.unload_idle) {
            for tab in &mut self.tabs {
                tab.idle_unload_at = None;
                tab.suspend_after = None;
            }
        }
        if self.prefs.saver != prefs.saver || self.prefs.signals != prefs.signals {
            for (i, t) in self.tabs.iter_mut().enumerate() {
                if let Some(p) = &t.page {
                    if self.prefs.saver != prefs.saver && (i != current || t.music_site()) {
                        if i == current {
                            let level = if prefs.saver && t.playing {
                                wry::MemoryUsageLevel::Low
                            } else {
                                wry::MemoryUsageLevel::Normal
                            };
                            let _ = p.set_memory_usage_level(level);
                        } else if prefs.saver {
                            t.sleep_at = Some(Instant::now() + MEMORY_DELAY);
                        } else {
                            t.sleep_at = None;
                            if t.reduced {
                                wake(p);
                                t.reduced = false;
                            }
                        }
                    }
                    if self.prefs.signals != prefs.signals {
                        privacy::signals(p, prefs.signals)?;
                    }
                }
            }
        }
        if !prefs.prewarm()
            || prefs.zoom != self.prefs.zoom
            || prefs.signals != self.prefs.signals
            || prefs.save_previews != self.prefs.save_previews
            || prefs.prepare_input != self.prefs.prepare_input
            || prefs.saver != self.prefs.saver
        {
            self.prepare_at = None;
            self.prepared = None;
            for t in &mut self.tabs {
                if t.url.is_empty() {
                    t.page = None;
                    t.warm_until = None;
                    t.reduced = false;
                }
            }
        }
        let was_recovery = self.prefs.recover_tabs || self.prefs.startup_restore;
        let now_recovery = prefs.recover_tabs || prefs.startup_restore;
        if was_recovery != now_recovery && !self.incognito {
            self.recovery.configure(now_recovery)?;
        }
        if !prefs.devtools && self.prefs.devtools {
            self.close_inspector();
        }
        if self.prefs.saver && !prefs.saver {
            for t in &mut self.tabs { t.apply_display_changes(); }
        }
        if self.prefs.dark_sites != prefs.dark_sites {
            for (i, tab) in self.tabs.iter_mut().enumerate() {
                if i != current && tab.reduced && tab.page.is_some() {
                    tab.pending_dark = Some(prefs.dark_sites);
                    continue;
                }
                tab.pending_dark = None;
                if let Some(view) = &tab.page {
                    privacy::dark(view, prefs.dark_sites)?
                }
            }
            self.prepared = None;
        }
        if let Some(player) = &self.player
            && player::theme(&self.prefs) != player::theme(prefs)
        {
            player::update_theme(&player.view, prefs)?;
        }
        Ok(())
    }
    pub(super) fn refresh_preferences(
        &mut self,
        saver_changed: bool,
        master_changed: bool,
        stop_auto: bool,
        reborder: bool,
        resized: bool,
        tint: bool,
    ) {
        self.update_video_cache(Instant::now());
        self.schedule_prewarm(Duration::from_millis(800));
        if saver_changed {
            let now = Instant::now();
            self.resident_trim_at = None;
            self.unloaded_origin = None;
            self.schedule_resident_trim(now);
        }
        if self.prefs.resume_video && !self.incognito {
            self.schedule_video_poll();
        } else {
            self.video_poll_at = None;
        }
        if !self.prefs.minimise_pip {
            self.min_probe = None;
            if self
                .player
                .as_ref()
                .is_some_and(|p| p.auto && !p.is_docked())
            {
                self.end_player()
            }
        }
        self.sync_ui_memory();
        if master_changed {
            for t in &self.tabs {
                let _ = t.adjust_volume(self.muted, self.prefs.master_volume);
            }
        }
        if stop_auto {
            self.cancel_probe();
            if self.player.as_ref().is_some_and(player::Player::is_docked) {
                self.end_player();
            }
        }
        if reborder {
            self.sync_border();
        }
        if resized {
            self.layout();
        }
        if tint {
            self.sample_colour();
        }
    }
    pub(super) fn recipient(&self, event: &Event<'_, Msg>) -> Option<usize> {
        if self.windows.is_empty() {
            return None;
        }
        let source = match event {
            Event::WindowEvent { window_id, .. } => {
                return self.windows.iter().position(|w| {
                    w.window.id() == *window_id
                        || w.player
                            .as_ref()
                            .and_then(|p| p.window())
                            .is_some_and(|win| win.id() == *window_id)
                });
            }
            Event::UserEvent(msg) => match msg {
                Msg::InWindow(id, _) => {
                    return self.windows.iter().position(|w| w.window.id() == *id);
                }
                Msg::Player(serial, _) => {
                    return self
                        .windows
                        .iter()
                        .position(|w| w.player.as_ref().is_some_and(|p| p.serial == *serial));
                }
                Msg::InspectorAction(token, ..)
                | Msg::InspectorNetwork(token)
                | Msg::InspectorReport(token, ..) => {
                    return self
                        .windows
                        .iter()
                        .position(|w| w.inspector.as_ref().is_some_and(|p| p.token == *token));
                }
                Msg::StoreReady(_) => self.store_install.as_ref()?.0,
                Msg::DevicePrompt => self.devices.first_tab()?,
                Msg::StoreRequest(id, _)
                | Msg::Icon(id, ..)
                | Msg::Shortcut(id, _)
                | Msg::Colour(id, ..)
                | Msg::PipProbe(id, ..)
                | Msg::MinVideo(id, ..)
                | Msg::LinkStart(id)
                | Msg::PageExited(id, _)
                | Msg::PageStalled(id, _)
                | Msg::PageResponded(id, _)
                | Msg::Document(id)
                | Msg::Audio(id, _)
                | Msg::FullScreen(id, _)
                | Msg::Listening(id, _)
                | Msg::MediaResult(id, _)
                | Msg::VideoActivity(id)
                | Msg::IdleCheck(id, ..)
                | Msg::NewWindow(id)
                | Msg::Changed(id, _)
                | Msg::HistoryButtons(id)
                | Msg::Title(id, _)
                | Msg::Loading(id, _) => *id,
                _ => return None,
            },
            _ => return None,
        };
        let owner = self
            .popups
            .pages()
            .find(|p| p.id == source)
            .and_then(|p| p.opener)
            .unwrap_or(source);
        self.windows
            .iter()
            .position(|w| w.tabs.iter().any(|t| t.id == owner))
    }

    // Move any hidden profile controllers before their parent HWND goes away.
    pub(super) fn close_frame(&mut self, keep: usize) -> Result<()> {
        let dest = self.windows[keep].window.hwnd() as isize;
        let old = self.hwnd();
        let mut anchors = vec![self.blocker.anchor()];
        if let Some(p) = &self.private {
            anchors.push(p.blocker.anchor())
        }
        for anchor in anchors {
            if unsafe { GetParent(anchor.hwnd()) }.ok() == Some(old) {
                anchor.reparent(dest)?;
            }
        }
        self.capture_all_video_progress_sync();
        self.recovery.save(&self.tabs, self.active, true)?;
        self.end_player();
        self.close_inspector();
        self.end_native();
        for tab in &self.tabs {
            self.tor_scripts.remove(&tab.id);
        }
        resize::detach(old);
        self.window.set_visible(false);
        let mut next = self.windows.remove(keep);
        next.exchange(self);
        drop(next);
        self.layout();
        self.activate_window();
        Ok(())
    }
    pub(super) fn background_all(&mut self) -> ControlFlow {
        let mut next = self.check_background();
        for i in 0..self.windows.len() {
            self.switch_frame(i);
            if self
                .player
                .as_ref()
                .and_then(|p| p.deadline)
                .is_some_and(|at| at <= Instant::now())
            {
                self.end_player();
                self.render();
            }
            if let ControlFlow::WaitUntil(t) = self.check_background() {
                if !matches!(next,ControlFlow::WaitUntil(old) if old<=t) {
                    next = ControlFlow::WaitUntil(t)
                }
            }
            self.switch_frame(i);
        }
        next
    }

    pub(super) fn switch_frame(&mut self, index: usize) {
        let mut list = std::mem::take(&mut self.windows);
        list[index].exchange(self);
        self.windows = list;
    }
    pub(super) fn window_command(&self, action: &str, arg: &str) {
        let _ = self.proxy.send_event(Msg::InWindow(
            self.window.id(),
            Box::new(Msg::Command(action.into(), arg.into())),
        ));
    }

    // Both tab strips use the visible top-level HWND. Looking at the real
    // window under the cursor handles overlapping windows and mixed DPI.
    pub(super) fn drop_window(&self) -> Option<usize> {
        let mut point = windows::Win32::Foundation::POINT::default();
        let root = unsafe {
            GetCursorPos(&mut point).ok()?;
            GetAncestor(WindowFromPoint(point), GA_ROOT)
        };
        self.windows.iter().position(|w| {
            HWND(w.window.hwnd() as _) == root && !w.window.is_minimized()
        })
    }

    pub(super) fn merge_tab(&mut self, id: u64, dest: usize) -> Result<bool> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Ok(false) };
        let target = self.windows[dest].window.clone();
        let hwnd = HWND(target.hwnd() as _);
        if privacy::protected(self.hwnd()) && !privacy::protected(hwnd) {
            return Err("Enable capture protection in the destination window first.".into());
        }
        self.end_native();
        let tab = self.take_for_window(index, &target)?;
        let empty = self.tabs.is_empty();
        if empty {
            // close_frame can fail while saving. Leave a valid empty window
            // in that case and keep the already transferred tab in its owner.
            let blank = self.new_tab(self.incognito);
            self.tabs.push(blank);
        }
        self.select_tab(self.active, false);
        self.recovery.schedule();
        self.switch_frame(dest);
        let next = self.tabs.len();
        if let Err(e) = tab.adjust_volume(self.muted, self.prefs.master_volume) {
            self.warning = format!("Could not apply window volume. {e}");
        }
        self.tabs.push(tab);
        self.select_tab(next, false);
        self.schedule_resize_check();
        self.schedule_video_poll();
        self.recovery.schedule();
        self.activate_window();
        self.focus();
        self.switch_frame(dest);
        Ok(empty)
    }

    pub(super) fn detach_tab(
        &mut self,
        target: &EventLoopWindowTarget<Msg>,
        id: u64,
    ) -> Result<()> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(());
        };
        if self.tabs.len() < 2 || self.tray.is_some() {
            return Ok(());
        }
        self.end_native();
        let data = self.path.parent().ok_or("Missing profile directory")?;
        let mut recovery = recovery::Recovery::new(data);
        if !self.incognito && (self.prefs.recover_tabs || self.prefs.startup_restore) {
            recovery.configure(true)?
        }
        let window = Rc::new(builder(self.incognito).build(target)?);
        let hwnd = HWND(window.hwnd() as _);
        frame_style(hwnd, &self.prefs);
        if privacy::protected(self.hwnd()) && !privacy::capture(hwnd, true) {
            return Err("Could not keep capture protection in the new window.".into());
        }
        let desktop = std::sync::Arc::new(std::sync::Mutex::new(desktop::Desktop::default()));
        let native = self.native.as_ref().and_then(|_| native_bar::Host::new(hwnd));
        let (ui, allow_ui_load) = controls(
            WebViewBuilder::new().with_environment(self.ui.environment()),
            &window,
            native.is_some(),
            &self.proxy,
            &self.bindings,
            self.icons.clone(),
            data.to_owned(),
            desktop.clone(),
        )?;
        unsafe {
            ui.webview()
                .cast::<ICoreWebView2_8>()?
                .SetIsMuted(self.muted)?;
        }
        let mut frame = Frame {
            tabs: Vec::new(),
            active: Default::default(),
            closed: Default::default(),
            prepared: Default::default(),
            prepare_at: Default::default(),
            listening: Default::default(),
            player: Default::default(),
            probe: Default::default(),
            dock_anchor: [1., 1.],
            dock_width: 384.,
            panel: Default::default(),
            muted: self.muted,
            video_poll_at: Default::default(),
            recovery: recovery,
            min_probe: Default::default(),
            video_cache_low: Default::default(),
            downloads_open: Default::default(),
            extension_panel: Default::default(),
            inspector: Default::default(),
            inspector_height: 320,
            init_error: Default::default(),
            warning: Default::default(),
            desktop_request: 0,
            desktop,
            pending: Default::default(),
            import_status: String::new(),
            detected: Vec::new(),
            scan_id: 0,
            login_exports: Vec::new(),
            painting: Default::default(),
            setting_index: Default::default(),
            menu_holes: Default::default(),
            clipped: Default::default(),
            ui_low: Default::default(),
            deferred_icons: Default::default(),
            native,
            ui: ui,
            window: window,
            allow_ui_load: allow_ui_load,
            ui_ready: Default::default(),
            page_fullscreen: Default::default(),
            user_fullscreen: Default::default(),
            pending_protocol: Default::default(),
            memory_watch_at: Default::default(),
            resident_trim_at: Default::default(),
            resize_check_at: None,
            startup_cleanup: Default::default(),
            unloaded_origin: Default::default(),
            last_shared_cleanup: Default::default(),
            last_resident_trim: Default::default(),
            startup: Default::default(),
        };
        position(&frame.window, &self.window);
        let tab = self.take_for_window(index, &frame.window)?;
        frame.tabs.push(tab);
        self.windows.push(frame);
        let child = self.windows.len() - 1;
        self.select_tab(self.active, false);
        self.recovery.schedule();
        self.render();
        self.switch_frame(child);
        resize::install(hwnd, Some(self.proxy.clone()));
        self.sync_border();
        self.layout();
        self.window.set_visible(true);
        self.schedule_resize_check();
        self.window.set_focus();
        self.recovery.schedule();
        self.switch_frame(child);
        Ok(())
    }
    fn take_for_window(&mut self, index: usize, target: &Window) -> Result<Tab> {
        let id = self.tabs[index].id;
        if self.player.as_ref().is_some_and(|p| p.source == id) {
            self.end_player()
        }
        if self.probe.is_some_and(|(tab, _)| tab == id) {
            self.probe = None
        }
        if self.min_probe.is_some_and(|(tab, _)| tab == id) {
            self.min_probe = None
        }
        if self.page_fullscreen == Some(id) {
            self.exit_page_fullscreen(true);
        }
        if self.active == index {
            self.close_inspector()
        }
        // Wry reparents the existing child HWND. Never reload a URL or move
        // the tab out of its source vector until this operation succeeds.
        // A deferred link is routed by its opener's tab ID. Its hidden
        // controller must follow that tab before the old frame can close.
        let children = self.popups.pages().filter(|t| t.opener == Some(id));
        let mut transferred = Vec::new();
        for tab in children.chain(std::iter::once(&self.tabs[index])) {
            let Some(page) = &tab.page else { continue };
            if let Err(error) = move_page(page, target) {
                for child in transferred {
                    let _ = move_page(child, &self.window);
                }
                return Err(error);
            }
            if tab.id != id {
                transferred.push(page);
            }
        }
        if self.active == index {
            self.clipped.set(false);
            self.menu_holes.borrow_mut().clear();
        }
        let tab = extract_tab(&mut self.tabs, &mut self.active, index);
        if self.video_cache_low == Some(id) {
            self.video_cache_low = None;
            if let Some(page) = &tab.page {
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
            }
        }
        Ok(tab)
    }
}

fn extract_tab(tabs: &mut Vec<Tab>, active: &mut usize, index: usize) -> Tab {
    let mut tab = tabs.remove(index);
    *active = if index < *active { *active - 1 } else { (*active).min(tabs.len().saturating_sub(1)) };
    tab.opener = None;
    tab.sleep_at = None;
    tab.suspend_after = None;
    tab.resume_foreground();
    tab.last_active = Instant::now();
    tab
}

#[test]
fn transfer_preserves_identity_and_handles_last_tab() {
    let mut tabs = vec![Tab::new(7), Tab::new(9)];
    let mut active = 1;
    tabs[0].private = true;
    tabs[0].opener = Some(9);
    tabs[0].idle_unload_at = Some(Instant::now());
    let moved = extract_tab(&mut tabs, &mut active, 0);
    assert!(moved.private && moved.id == 7 && moved.idle_unload_at.is_none() && moved.opener.is_none());
    assert_eq!(tabs[active].id, 9);
    assert_eq!(extract_tab(&mut tabs, &mut active, 0).id, 9);
    assert!(tabs.is_empty() && active == 0);
}

pub(super) fn move_page(page: &WebView, target: &Window) -> Result<()> {
    page.reparent(target.hwnd() as isize)?;
    unsafe {
        // SetParent transfers the HWND's region too. It belongs to the
        // previous window's menu and would otherwise clip every future size.
        let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(page.hwnd(), None, true);
        let _ = page.controller().NotifyParentWindowPositionChanged();
    }
    Ok(())
}

fn position(window: &Window, source: &Window) {
    let mut pt = windows::Win32::Foundation::POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return;
    }
    let Some(monitor) = source
        .available_monitors()
        .find(|m| {
            let p = m.position();
            let size = m.size();
            pt.x >= p.x
                && pt.y >= p.y
                && pt.x < p.x + size.width as i32
                && pt.y < p.y + size.height as i32
        })
        .or_else(|| source.current_monitor())
    else {
        return;
    };
    let origin = monitor.position();
    let screen = monitor.size();
    let scale = monitor.scale_factor();
    let size = source.inner_size();
    let w = size.width.min(screen.width * 9 / 10);
    let h = size.height.min(screen.height * 9 / 10);
    let x = (pt.x - (120. * scale) as i32).clamp(origin.x, origin.x + (screen.width - w) as i32);
    let y = (pt.y - (18. * scale) as i32).clamp(origin.y, origin.y + (screen.height - h) as i32);
    window.set_outer_position(PhysicalPosition::new(x, y));
    window.set_inner_size(PhysicalSize::new(w, h));
}
