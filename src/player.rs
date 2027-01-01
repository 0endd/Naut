use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use tao::event_loop::EventLoopWindowTarget;
use windows::Win32::Foundation::{POINT, RECT};

pub(super) const AUTO_VIDEO_FINDER: &str = r#"
function findAutoVideo(){
 if(location.hostname==='music.youtube.com'||location.hostname==='open.spotify.com')return null
 const youtube=/^(?:(?:www|m)\.)?youtube\.com$/.test(location.hostname)
 let best=null,area=0
 for(const m of document.getElementsByTagName('video')){
  if(m.paused||m.ended||m.readyState<2||m.mediaKeys||!(m.currentSrc||m.srcObject))continue
  if(m.videoWidth<160||m.videoHeight<90)continue
  if(youtube&&m.muted&&m.closest('ytd-video-preview,ytd-moving-thumbnail-renderer,yt-video-preview-view-model,#inline-preview-player,#video-preview'))continue
  const mutedPlayer=m.muted&&!m.loop&&(m.controls||!!m.closest('.html5-video-player,[data-a-target="video-player"],.video-js,.plyr'))
  if(m.muted&&!mutedPlayer)continue
  if(!m.muted&&!m.volume&&!document[Symbol.for('naut.tabVolume')])continue
  const r=m.getBoundingClientRect()
  if(r.width<200||r.height<112||r.width*r.height<=area)continue
  const st=getComputedStyle(m)
  if(st.display==='none'||st.visibility==='hidden'||!(parseFloat(st.opacity)>0))continue
  best=m
  area=r.width*r.height
 }
 return best
}
"#;

// A single, short-lived permission for this source tab's blank media surface.
// The child is a site webview with no access to the browser controls IPC.
#[derive(Default, Clone)]
pub struct Gate(Rc<RefCell<Option<(u64, ICoreWebView2)>>>);
impl Gate {
    pub fn take(&self, id: u64, url: &str) -> Option<NewWindowResponse> {
        if url != "about:blank" {
            return None;
        }
        let mut slot = self.0.borrow_mut();
        if !slot.as_ref().is_some_and(|(source, _)| *source == id) {
            return None;
        }
        slot.take()
            .map(|(_, webview)| NewWindowResponse::Create { webview })
    }
}
pub struct DockDrag {
    edge: Option<u32>,
    cursor: POINT,
    rect: RECT,
}
fn dock_anchor(pos: [i32; 2], size: [i32; 2], bounds: RECT) -> [f64; 2] {
    let fraction = |position, origin, end, length| {
        let slack = end - origin - length;
        if slack > 0 {
            ((position - origin) as f64 / slack as f64).clamp(0., 1.)
        } else {
            1.
        }
    };
    [
        fraction(pos[0], bounds.left, bounds.right, size[0]),
        fraction(pos[1], bounds.top, bounds.bottom, size[1]),
    ]
}

pub struct DockSnap {
    start: [i32; 2],
    target: [f64; 2],
    started: Instant,
    next_frame: Instant,
}
pub struct Dock {
    pub anchor: [f64; 2],
    pub width: f64,
    pub rect: Cell<[i32; 4]>,
    pub drag: Option<DockDrag>,
    pub snap: Option<DockSnap>,
}
pub enum PlayerHost {
    Window(Window),
    Docked(Dock),
}
pub struct Player {
    pub source: u64,
    pub serial: u64,
    pub view: WebView,
    pub host: PlayerHost,
    pub deadline: Option<Instant>,
    pub auto: bool,
    pub locked: bool,
    float_grab: Option<(POINT, bool)>,
    aspect: Option<f64>,
}
fn floating_window() -> WindowBuilder {
    WindowBuilder::new()
        .with_title("Naut Video")
        .with_decorations(false)
        .with_maximizable(false)
        .with_undecorated_shadow(false)
        .with_visible(false)
        .with_always_on_top(true)
        .with_inner_size(LogicalSize::new(496., 279.))
        .with_min_inner_size(LogicalSize::new(220., 126.))
        .with_theme(Some(Theme::Dark))
        .with_background_color((9, 9, 14, 255))
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_taskbar_icon(Icon::from_resource(32512, None).ok())
}

// Keep the system move loop (and Windows Snap Layouts) out of player drags.
// The cursor and the window rectangle both use physical desktop coordinates.
fn move_float(hwnd: HWND, cursor: POINT, grab: POINT) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(hwnd, None, cursor.x - grab.x, cursor.y - grab.y, 0, 0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)
    }
}
fn aspect(message: &str) -> Option<f64> {
    let (x, y) = message.strip_prefix("aspect:")?.split_once('x')?;
    let (x, y) = (x.parse::<u16>().ok()?, y.parse::<u16>().ok()?);
    let ratio = x as f64 / y as f64;
    (0.2..=6.).contains(&ratio).then_some(ratio)
}
fn resize_edge(name: &str) -> Option<u32> {
    Some(match name {
        "w" => WMSZ_LEFT,
        "e" => WMSZ_RIGHT,
        "n" => WMSZ_TOP,
        "nw" => WMSZ_TOPLEFT,
        "ne" => WMSZ_TOPRIGHT,
        "s" => WMSZ_BOTTOM,
        "sw" => WMSZ_BOTTOMLEFT,
        "se" => WMSZ_BOTTOMRIGHT,
        _ => return None,
    })
}
impl Player {
    pub fn is_docked(&self) -> bool {
        matches!(self.host, PlayerHost::Docked(_))
    }
    pub fn is_open(&self) -> bool {
        self.deadline.is_none()
    }
    pub fn window(&self) -> Option<&Window> {
        match &self.host {
            PlayerHost::Window(w) => Some(w),
            PlayerHost::Docked(_) => None,
        }
    }
    pub fn ratio(&self) -> f64 {
        self.aspect.unwrap_or(16. / 9.)
    }
    pub fn dock_track(&self, scale: f64) -> Option<resize::DockTrack> {
        if !self.is_open() {
            return None;
        }
        let PlayerHost::Docked(d) = &self.host else {
            return None;
        };
        Some(resize::dock_track(
            &self.view,
            d.anchor,
            d.width,
            self.ratio(),
            scale,
        ))
    }
    fn fit_video(&mut self, ratio: f64) -> bool {
        if self.aspect.is_some_and(|old| (old - ratio).abs() < 0.001) {
            return false;
        }
        let had = self.aspect.replace(ratio).is_some();
        let PlayerHost::Window(window) = &self.host else {
            return true;
        };
        let scale = window.scale_factor();
        let (max_w, max_h) = window
            .current_monitor()
            .map(|m| {
                let size = m.size().to_logical::<f64>(scale);
                (size.width * 0.92, size.height * 0.87)
            })
            .unwrap_or((1280., 720.));
        let current = window.inner_size().to_logical::<f64>(scale);
        let width = if had {
            current.width
        } else {
            496_f64.min(496. * ratio)
        };
        let width = width
            .min(max_w)
            .min(max_h * ratio)
            .max(220.)
            .max(126. * ratio);
        resize::video(HWND(window.hwnd() as _), &self.view, ratio, scale);
        window.set_inner_size(LogicalSize::new(width, width / ratio));
        false
    }

    pub fn resize(&self) {
        if let PlayerHost::Window(window) = &self.host {
            let dim = window.inner_size();
            if dim.width > 0 && dim.height > 0 {
                let _ = self.view.set_bounds(rect(0, 0, dim.width, dim.height));
            }
        }
    }
    pub fn protect(&self, on: bool) -> bool {
        match &self.host {
            PlayerHost::Window(window) => privacy::capture(HWND(window.hwnd() as _), on),
            PlayerHost::Docked(_) => true,
        }
    }
}
pub fn theme(prefs: &Settings) -> serde_json::Value {
    let (base, accent) = prefs.theme_colours();
    if prefs.theme == "Custom" {
        json!([base, accent])
    } else {
        json!({"music": [base, accent]})
    }
}
pub fn update_theme(view: &WebView, prefs: &Settings) -> Result<()> {
    view.evaluate_script(&format!(
        "window[Symbol.for('naut.playerTheme')]?.({})",
        theme(prefs)
    ))?;
    Ok(())
}
fn expression(prefs: &Settings, docked: bool) -> String {
    player_script(
        prefs,
        docked,
        include_str!("player.js"),
        include_str!("music.js"),
        include_str!("player.css"),
        include_str!("palette.js"),
    )
}
fn player_script(
    prefs: &Settings,
    docked: bool,
    player: &str,
    panel: &str,
    css: &str,
    palette: &str,
) -> String {
    player
        .replace("MUSIC_PANEL", panel)
        .replace("VIDEO_PREVIEW", include_str!("seek_preview.js"))
        .replace("PLAYER_CSS", &json!(css).to_string())
        .replace("PLAYER_PALETTE", palette)
        .replace("PLAYER_THEME", &theme(prefs).to_string())
        .replace("PLAYER_SAVER", if prefs.saver { "true" } else { "false" })
        .replace("PLAYER_MAX_HEIGHT", &prefs.popout_quality.to_string())
        .replace("PLAYER_MOTION", if prefs.motion { "true" } else { "false" })
        .replace("PLAYER_DOCKED", if docked { "true" } else { "false" })
        .replace("AUTO_VIDEO_FINDER", AUTO_VIDEO_FINDER)
}
#[cfg(test)]
#[path = "player_benchmark.rs"]
mod benchmark;
pub fn probe_video(source: &WebView, done: impl Fn(bool) + Send + 'static) -> Result<()> {
    let script = format!("(()=>{{{AUTO_VIDEO_FINDER}return !!findAutoVideo()}})()");
    source.evaluate_script_with_callback(&script, move |data| {
        done(data.trim() == "true");
    })?;
    Ok(())
}

// Reuse the function installed in the source document. When switching tabs
// a single WebView call handles both picture-in-picture and progress capture.
pub(super) fn switch_media(source: &WebView, save: bool, proxy: Proxy, tab: u64, serial: u64) -> Result<()> {
    let script = if save {
        "window[Symbol.for('naut.switchMedia')]?.(true)"
    } else {
        "window[Symbol.for('naut.switchMedia')]?.(false)"
    };
    source.evaluate_script_with_callback(script, move |raw| {
        let (found, progress) = video_progress::switch_result(&raw, save);
        let _ = proxy.send_event(Msg::PipProbe(tab, serial, found));
        if let Some((url,time,duration,ended)) = progress {
            let _ = proxy.send_event(Msg::VideoProgress(url,time,duration,ended));
        }
    })?;
    Ok(())
}
pub fn start(
    source: &WebView,
    prefs: &Settings,
    done: impl FnOnce(String) + 'static,
) -> Result<()> {
    start_mode(source, prefs, false, done)
}
pub fn start_mode(
    source: &WebView,
    prefs: &Settings,
    docked: bool,
    done: impl FnOnce(String) + 'static,
) -> Result<()> {
    // Runtime.evaluate lets the asynchronous result follow the toolbar gesture.
    let args = HSTRING::from(
        json!({"expression":expression(prefs, docked),"awaitPromise":true,
         "userGesture":true,"returnByValue":true})
        .to_string(),
    );
    unsafe {
        source.webview().CallDevToolsProtocolMethod(
            windows::core::w!("Runtime.evaluate"),
            &args,
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |_, s| {
                    let status = serde_json::from_str::<serde_json::Value>(&s).ok();
                    let result = match status.as_ref().and_then(|v| v["result"]["value"].as_str()) {
                        Some("music") => "music",
                        Some("video") => "video",
                        Some("empty") => "empty",
                        _ => "unsupported",
                    };
                    done(result.into());
                    Ok(())
                },
            )),
        )?;
    }
    Ok(())
}
pub fn surface(
    parent: &Window,
    source: &WebView,
    action: impl Fn(&str) + 'static,
) -> Result<WebView> {
    surface_in(parent, source, true, action)
}
pub fn surface_in(
    parent: &Window,
    source: &WebView,
    visible: bool,
    action: impl Fn(&str) + 'static,
) -> Result<WebView> {
    let mut builder = WebViewBuilder::new()
        .with_environment(source.environment())
        .with_profile_name("Sites")
        .with_visible(visible)
        .with_focused(false)
        .with_devtools(false)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_general_autofill_enabled(false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_navigation_handler(|url| url == "about:blank")
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_background_color((9, 9, 14, 255));
    if !visible {
        builder = builder.with_bounds(rect(0, 0, 1, 1));
    }
    let view = builder.build_as_child(parent)?;
    let music = RefCell::new(music::Music::default());
    // Keep the data channel local to this surface. Use the sender supplied by
    // WebView2 so the callback cannot keep a closed player alive.
    unsafe {
        let mut token = 0;
        view.webview().add_WebMessageReceived(
            &webview2_com::WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let mut raw = windows::core::PWSTR::null();
                if args.TryGetWebMessageAsString(&mut raw).is_err() {
                    return Ok(());
                }
                let raw = webview2_com::take_pwstr(raw);
                let msg = raw.as_str();
                if let Some(reply) = music.borrow_mut().receive(msg) {
                    return sender.PostWebMessageAsJson(&HSTRING::from(reply));
                }
                if aspect(msg).is_some()
                    || msg
                        .strip_prefix("size:")
                        .is_some_and(|s| resize_edge(s).is_some())
                    || msg
                        .strip_prefix("size-start:")
                        .is_some_and(|s| resize_edge(s).is_some())
                    || matches!(
                        msg,
                        "music-layout"
                            | "music-compact"
                            | "music-full"
                            | "return"
                            | "detach"
                            | "lock"
                            | "drag-start"
                            | "drag-move"
                            | "drag-end"
                            | "size-move"
                            | "size-end"
                            | "close"
                    )
                {
                    action(msg)
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(view)
}
impl Browser {
    pub fn content_box(&self) -> [i32; 4] {
        let dim = self.window.inner_size();
        let [x, y, right, bottom] = self.margins();
        [
            x,
            y,
            (dim.width as i32 - right - x).max(1),
            (dim.height as i32 - y - bottom).max(1),
        ]
    }
    pub fn position_docked(&self, holes: &[[i32; 4]]) {
        let Some(p) = &self.player else { return };
        if !p.is_open() {
            return;
        }
        let PlayerHost::Docked(d) = &p.host else {
            return;
        };
        let scale = self.window.scale_factor();
        let r = resize::dock_rect(self.content_box(), scale, d.anchor, d.width, p.ratio());
        d.rect.set(r);
        resize::fit_top(&p.view, self.hwnd(), r);
        resize::apply_round_region(p.view.hwnd(), r[2], r[3], scale, holes, [r[0], r[1]]);
        let _ = p.view.set_visible(true);
    }
    fn end_player_inner(&mut self, keep_source_visible: bool) {
        self.finish_player(keep_source_visible, false);
    }
    pub fn return_to_source(&mut self) {
        // The caller immediately selects the source. Hiding its controller
        // even for one event causes a visibilitychange and a decoder stall.
        self.finish_player(true, true);
    }
    fn finish_player(&mut self, keep_source_visible: bool, returning: bool) {
        self.gate.0.borrow_mut().take();
        if let Some(p) = self.player.take() {
            let was_docked = p.is_docked();
            if p.locked {
                resize::set_lock_hotkey(self.hwnd(), false);
            }
            if let PlayerHost::Window(window) = &p.host {
                let hwnd = HWND(window.hwnd() as _);
                resize::stop_video(hwnd);
                window.set_visible(false);
            } else {
                let _ = p.view.set_visible(false);
            }
            let active_id = self.tabs[self.active].id;
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == p.source) {
                if let Some(page) = &tab.page {
                    let _ = page.evaluate_script("window[Symbol.for('naut.endPlayer')]?.()");
                    if (tab.id != active_id || self.tray.is_some()) && !keep_source_visible {
                        let _ = page.set_visible(false);
                    }
                }
                if (self.prefs.saver || self.tray.is_some())
                    && (tab.id != active_id || self.tray.is_some())
                    && !keep_source_visible
                {
                    tab.sleep_at = Some(Instant::now() + MEMORY_DELAY);
                }
            }
            self.tabs[self.active].sleep_at = None;
            drop(p);
            if was_docked && returning {
                self.update_resize_track();
            } else if was_docked {
                self.layout();
            }
        }
    }
    pub fn toggle_player_lock(&mut self) {
        let hwnd = self.hwnd();
        let Some(p) = self.player.as_mut() else {
            return;
        };
        if !p.is_open() {
            return;
        }
        p.locked = !p.locked;
        p.float_grab = None;
        let locked = p.locked;
        resize::set_lock_hotkey(hwnd, locked);
        let _ = p.view.evaluate_script(if locked {
            "window.__nautLock?.(true)"
        } else {
            "window.__nautLock?.(false)"
        });
    }
    pub fn end_player(&mut self) {
        self.end_player_inner(false);
    }
    pub fn player_action(&mut self, serial: u64, op: &str) -> Result<()> {
        let Some(p) = self.player.as_mut().filter(|p| p.serial == serial) else {
            return Ok(());
        };
        if p.locked && (op.starts_with("drag") || op.starts_with("size-") || op.starts_with("size:")) {
            return Ok(());
        }
        if let PlayerHost::Window(window) = &p.host {
            let hwnd = HWND(window.hwnd() as _);
            match op {
                "drag-start" => {
                    let mut cursor = POINT::default();
                    let mut bounds = RECT::default();
                    p.float_grab = None;
                    unsafe {
                        GetCursorPos(&mut cursor)?;
                        GetWindowRect(hwnd, &mut bounds)?;
                    }
                    resize::cancel_snap(hwnd);
                    p.float_grab = Some((POINT {
                        x: (cursor.x - bounds.left).clamp(0, (bounds.right - bounds.left).max(0)),
                        y: (cursor.y - bounds.top).clamp(0, (bounds.bottom - bounds.top).max(0)),
                    }, false));
                    return Ok(());
                }
                "drag-move" => {
                    if let Some((grab, moved)) = &mut p.float_grab {
                        let mut cursor = POINT::default();
                        unsafe { GetCursorPos(&mut cursor)?; }
                        move_float(hwnd, cursor, *grab)?;
                        *moved = true;
                    }
                    return Ok(());
                }
                "drag-end" => {
                    // A plain click also sends drag-end. Only move after a real drag.
                    if let Some((_, true)) = p.float_grab.take() {
                        resize::snap_float(hwnd, window.scale_factor());
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        if let Some(ratio) = aspect(op) {
            if p.deadline.is_some() || p.aspect.is_some() {
                let relayout = p.fit_video(ratio) && p.is_open();
                if relayout {
                    self.layout();
                }
            }
            return Ok(());
        }
        match op {
            "music" if p.auto => self.end_player(),
            "video" | "music" if p.deadline.is_some() => {
                self.gate.0.borrow_mut().take();
                p.deadline = None;
                let source = p.source;
                if p.is_docked() {
                    if op != "video" || self.tabs[self.active].id == source {
                        self.end_player();
                        return Ok(());
                    }
                    if p.aspect.is_none() {
                        p.aspect = Some(16. / 9.);
                    }
                    let _ = p
                        .view
                        .evaluate_script("document.body.classList.add('open')");
                    self.layout();
                } else {
                    if op == "music" {
                        if let PlayerHost::Window(window) = &p.host {
                            let scale = window.scale_factor();
                            resize::video(HWND(window.hwnd() as _), &p.view, 0., scale);
                            window.set_inner_size(LogicalSize::new(560., 184.));
                            window.set_resizable(false);
                            window.set_title("Naut Music");
                        }
                    } else if p.aspect.is_none() {
                        p.fit_video(16. / 9.);
                    }
                    if let PlayerHost::Window(window) = &p.host {
                        if op=="music" { window.set_min_inner_size(Some(LogicalSize::new(220.,92.))); }
                        p.resize();
                        window.set_visible(true);
                    }
                    p.view
                        .evaluate_script("document.body.classList.add('open')")?;
                }
            }
            "music-layout" if p.aspect.is_some() => {
                if let PlayerHost::Window(window) = &p.host {
                    let scale = window.scale_factor();
                    resize::video(HWND(window.hwnd() as _), &p.view, 0., scale);
                    window.set_min_inner_size(Some(LogicalSize::new(220.,92.)));
                    window.set_inner_size(LogicalSize::new(560., 184.));
                    window.set_resizable(false);
                    window.set_title("Naut Music");
                }
                p.aspect = None;
                p.resize();
            }
            "music-compact" | "music-full" => {
                if let PlayerHost::Window(window) = &p.host {
                    resize::resize_music(window, op == "music-compact");
                }
                p.resize();
            }
            "empty" | "unsupported" => {
                let silent = p.auto;
                self.end_player();
                if !silent {
                    self.warning = if op == "empty" {
                        "Start a video or song in this tab first."
                    } else {
                        "This player can’t share its media. Playback is still in the tab."
                    }
                    .into();
                }
            }
            "close" => self.end_player(),
            "lock" => self.toggle_player_lock(),
            "return" => {
                let source = p.source;
                let floating = !p.is_docked();
                self.return_to_source();
                if floating && self.tray.is_some() {
                    self.restore_window();
                }
                if let Some(i) = self.tabs.iter().position(|t| t.id == source) {
                    if floating {
                        self.window.set_minimized(false);
                        self.window.set_focus();
                    }
                    self.select_tab(i, false);
                }
            }
            "drag-start" => {
                if let PlayerHost::Docked(d) = &mut p.host {
                    d.snap = None;
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                        let [x, y, w, h] = d.rect.get();
                        d.drag = Some(DockDrag {
                            edge: None,
                            cursor: pt,
                            rect: RECT {
                                left: x,
                                top: y,
                                right: x + w,
                                bottom: y + h,
                            },
                        });
                    }
                }
            }
            "drag-move" => {
                let scale = self.window.scale_factor();
                let bounds = resize::dock_bounds(self.content_box(), scale);
                let mut updated = None;
                if let Some(p) = self.player.as_mut()
                    && let PlayerHost::Docked(d) = &mut p.host
                    && let Some(drag) = &d.drag
                    && drag.edge.is_none()
                {
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                        let w = drag.rect.right - drag.rect.left;
                        let h = drag.rect.bottom - drag.rect.top;
                        let max_x = (bounds.right - w).max(bounds.left);
                        let max_y = (bounds.bottom - h).max(bounds.top);
                        let x = (drag.rect.left + pt.x - drag.cursor.x).clamp(bounds.left, max_x);
                        let y = (drag.rect.top + pt.y - drag.cursor.y).clamp(bounds.top, max_y);
                        let slack_x = (max_x - bounds.left).max(0);
                        let slack_y = (max_y - bounds.top).max(0);
                        d.anchor = [
                            if slack_x > 0 {
                                (x - bounds.left) as f64 / slack_x as f64
                            } else {
                                1.
                            },
                            if slack_y > 0 {
                                (y - bounds.top) as f64 / slack_y as f64
                            } else {
                                1.
                            },
                        ];
                        if [x, y, w, h] != d.rect.get() {
                            d.rect.set([x, y, w, h]);
                            resize::move_top(&p.view, x, y);
                            let holes = self.menu_holes.borrow();
                            if !holes.is_empty() {
                                resize::apply_round_region(
                                    p.view.hwnd(),
                                    w,
                                    h,
                                    scale,
                                    &holes,
                                    [x, y],
                                );
                            }
                        }
                        updated = Some(d.anchor);
                    }
                }
                if let Some(anchor) = updated {
                    self.dock_anchor = anchor;
                    self.update_resize_track();
                }
            }
            "drag-end" | "size-end" => {
                let scale = self.window.scale_factor();
                let bounds = resize::dock_bounds(self.content_box(), scale);
                let thresh = resize::dock_threshold(scale);
                let now = Instant::now();
                if let Some(p) = self.player.as_mut()
                    && let PlayerHost::Docked(d) = &mut p.host
                {
                    d.drag = None;
                    let [x, y, w, h] = d.rect.get();
                    let target = resize::dock_target([x, y], [w, h], bounds, thresh);
                    if target != [x, y] {
                        let target = dock_anchor(target, [w, h], bounds);
                        d.snap = Some(DockSnap {
                            start: [x, y],
                            target,
                            started: if self.prefs.motion {
                                now
                            } else {
                                now - Duration::from_millis(155)
                            },
                            next_frame: now,
                        });
                    }
                }
                self.update_resize_track();
            }
            _ if op.starts_with("size-start:") => {
                if let Some(edge) = resize_edge(&op[11..])
                    && let PlayerHost::Docked(d) = &mut p.host
                {
                    d.snap = None;
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                        let [x, y, w, h] = d.rect.get();
                        d.drag = Some(DockDrag {
                            edge: Some(edge),
                            cursor: pt,
                            rect: RECT {
                                left: x,
                                top: y,
                                right: x + w,
                                bottom: y + h,
                            },
                        });
                    }
                }
            }
            "size-move" => {
                let scale = self.window.scale_factor();
                let bounds = resize::dock_bounds(self.content_box(), scale);
                let hwnd = self.hwnd();
                let mut updated = None;
                if let Some(p) = self.player.as_mut() {
                    let ratio = p.ratio();
                    if let PlayerHost::Docked(d) = &mut p.host
                        && let Some(drag) = &d.drag
                        && let Some(edge) = drag.edge
                    {
                        let mut pt = POINT::default();
                        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                            let dx = pt.x - drag.cursor.x;
                            let dy = pt.y - drag.cursor.y;
                            let mut r = drag.rect;
                            if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
                                r.left += dx;
                            }
                            if matches!(edge, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT) {
                                r.right += dx;
                            }
                            if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
                                r.top += dy;
                            }
                            if matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT) {
                                r.bottom += dy;
                            }
                            resize::constrain_in_bounds(&mut r, edge, ratio, scale, bounds);
                            let w = (r.right - r.left).max(1);
                            let h = (r.bottom - r.top).max(1);
                            let slack_x = ((bounds.right - bounds.left) - w).max(0);
                            let slack_y = ((bounds.bottom - bounds.top) - h).max(0);
                            d.width = w as f64 / scale;
                            d.anchor = [
                                if slack_x > 0 {
                                    (r.left - bounds.left) as f64 / slack_x as f64
                                } else {
                                    1.
                                },
                                if slack_y > 0 {
                                    (r.top - bounds.top) as f64 / slack_y as f64
                                } else {
                                    1.
                                },
                            ];
                            d.rect.set([r.left, r.top, w, h]);
                            resize::fit_top(&p.view, hwnd, [r.left, r.top, w, h]);
                            resize::apply_round_region(
                                p.view.hwnd(),
                                w,
                                h,
                                scale,
                                &self.menu_holes.borrow(),
                                [r.left, r.top],
                            );
                            updated = Some((d.anchor, d.width));
                        }
                    }
                }
                if let Some((anchor, width)) = updated {
                    self.dock_anchor = anchor;
                    self.dock_width = width;
                    self.update_resize_track();
                }
            }
            _ if op.starts_with("size:") => {
                if let PlayerHost::Window(window) = &p.host {
                    use ResizeDirection::*;
                    let side = match &op[5..] {
                        "n" => North,
                        "s" => South,
                        "w" => West,
                        "e" => East,
                        "nw" => NorthWest,
                        "ne" => NorthEast,
                        "sw" => SouthWest,
                        "se" => SouthEast,
                        _ => return Ok(()),
                    };
                    let _ = window.drag_resize_window(side);
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn open_floating(
        &mut self,
        target: &EventLoopWindowTarget<Msg>,
        source: u64,
    ) -> Result<()> {
        self.menu_region(&[]);
        self.counter += 1;
        let serial = self.counter;
        let page = self
            .tabs
            .iter()
            .find(|t| t.id == source && !t.url.is_empty())
            .and_then(|t| t.page.as_ref())
            .ok_or("Start a video or song first.")?;
        let window = floating_window().build(target)?;
        let hwnd = HWND(window.hwnd() as _);
        frame_style(hwnd, &self.prefs);
        set_border_colour(
            hwnd,
            self.stream_border_active()
                .then_some(self.prefs.stream_border_colour.as_str()),
        );
        if privacy::protected(self.hwnd()) && !privacy::capture(hwnd, true) {
            return Err("Windows could not apply capture exclusion to the player.".into());
        }
        let proxy = self.proxy.clone();
        let view = surface(&window, page, move |op| {
            let _ = proxy.send_event(Msg::Player(serial, op.into()));
        })?;
        unsafe {
            view.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
        }
        self.gate.0.replace(Some((source, view.webview())));
        let proxy = self.proxy.clone();
        if let Err(e) = start(page, &self.prefs, move |status| {
            let _ = proxy.send_event(Msg::Player(serial, status));
        }) {
            self.gate.0.borrow_mut().take();
            return Err(e);
        }
        self.player = Some(Player {
            source,
            serial,
            view,
            host: PlayerHost::Window(window),
            float_grab: None,
            aspect: None,
            auto: false,
            locked: false,
            deadline: Some(Instant::now() + Duration::from_secs(6)),
        });
        Ok(())
    }
    pub fn step_dock_snap(&mut self) -> Option<Instant> {
        let scale = self.window.scale_factor();
        let content = self.content_box();
        let bounds = resize::dock_bounds(content, scale);
        let hwnd = self.hwnd();
        let holes = self.menu_holes.borrow();
        let ratio = self.player.as_ref().map_or(16. / 9., Player::ratio);
        let mut finished_anchor = None;
        let mut next_tick = None;
        let now = Instant::now();
        if let Some(p) = self.player.as_mut()
            && let PlayerHost::Docked(d) = &mut p.host
            && let Some(snap) = &mut d.snap
        {
            if now < snap.next_frame {
                return Some(snap.next_frame);
            }
            let t = (now.duration_since(snap.started).as_secs_f64() / 0.15).clamp(0., 1.);
            let ease = 1. - (1. - t).powi(3);
            let old = d.rect.get();
            let [tx, ty, w, h] = resize::dock_rect(content, scale, snap.target, d.width, ratio);
            let x = (snap.start[0] as f64 + (tx - snap.start[0]) as f64 * ease).round() as i32;
            let y = (snap.start[1] as f64 + (ty - snap.start[1]) as f64 * ease).round() as i32;
            let x = x.clamp(bounds.left, (bounds.right - w).max(bounds.left));
            let y = y.clamp(bounds.top, (bounds.bottom - h).max(bounds.top));
            let rect = [x, y, w, h];
            if rect != old {
                d.rect.set(rect);
                if old[2..] == rect[2..] {
                    resize::move_top(&p.view, x, y);
                } else {
                    resize::fit_top(&p.view, hwnd, rect);
                }
                if old[2..] != rect[2..] || !holes.is_empty() {
                    resize::apply_round_region(p.view.hwnd(), w, h, scale, &holes, [x, y]);
                }
            }
            d.anchor = if t >= 1. {
                snap.target
            } else {
                dock_anchor([x, y], [w, h], bounds)
            };
            if t >= 1. {
                finished_anchor = Some(d.anchor);
                d.snap = None;
            } else {
                snap.next_frame = now + Duration::from_millis(16);
                next_tick = Some(snap.next_frame);
            }
        }
        drop(holes);
        if let Some(anchor) = finished_anchor {
            self.dock_anchor = anchor;
            self.update_resize_track();
        }
        next_tick
    }
    pub fn start_docked(&mut self, source: u64) -> Result<()> {
        if self.player.is_some() || self.tabs[self.active].id == source {
            return Ok(());
        }
        let Some(page) = self
            .tabs
            .iter()
            .find(|t| t.id == source && !t.url.is_empty())
            .and_then(|t| t.page.as_ref())
        else {
            return Ok(());
        };
        self.counter += 1;
        let serial = self.counter;
        let proxy = self.proxy.clone();
        let view = surface_in(&self.window, page, false, move |op| {
            let _ = proxy.send_event(Msg::Player(serial, op.into()));
        })?;
        unsafe {
            view.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
        }
        self.gate.0.replace(Some((source, view.webview())));
        let proxy = self.proxy.clone();
        if let Err(e) = start_mode(page, &self.prefs, true, move |status| {
            let _ = proxy.send_event(Msg::Player(serial, status));
        }) {
            self.gate.0.borrow_mut().take();
            return Err(e);
        }
        self.player = Some(Player {
            source,
            serial,
            view,
            host: PlayerHost::Docked(Dock {
                anchor: self.dock_anchor,
                width: self.dock_width,
                rect: Cell::new([0; 4]),
                drag: None,
                snap: None,
            }),
            float_grab: None,
            aspect: None,
            auto: true,
            locked: false,
            deadline: Some(Instant::now() + Duration::from_secs(4)),
        });
        Ok(())
    }
    pub fn detach_player(
        &mut self,
        target: &EventLoopWindowTarget<Msg>,
        serial: u64,
    ) -> Result<()> {
        let Some(source) = self
            .player
            .as_ref()
            .filter(|p| p.serial == serial && p.is_docked())
            .map(|p| p.source)
        else {
            return Ok(());
        };
        self.end_player_inner(true);
        if let Err(e) = self.open_floating(target, source) {
            self.hide_inactive_tab(source);
            return Err(e);
        }
        Ok(())
    }
    pub fn float_automatically(&mut self, target: &EventLoopWindowTarget<Msg>, id: u64) {
        if self.open_floating(target, id).is_ok() {
            if let Some(p) = &mut self.player {
                p.auto = true;
            }
        } else {
            self.hide_inactive_tab(id)
        }
    }
    pub fn minimise_player(&mut self, target: &EventLoopWindowTarget<Msg>, min: bool) {
        self.min_probe = None;
        if !min {
            if let Some(p) = self.player.as_ref().filter(|p| p.auto && !p.is_docked()) {
                let source = p.source;
                let redock = self.prefs.auto_pip && self.tabs[self.active].id != source;
                self.end_player_inner(redock);
                if redock && self.start_docked(source).is_err() {
                    self.hide_inactive_tab(source)
                }
            }
            return;
        }
        if !self.prefs.minimise_pip {
            return;
        }
        if let Some(p) = &self.player {
            if p.is_docked() && p.is_open() {
                let id = p.source;
                self.end_player_inner(true);
                self.float_automatically(target, id);
            }
            return;
        }
        let tab = &self.tabs[self.active];
        if tab.loading || !crate::privacy::is_web(&tab.url) {
            return;
        }
        if let Some(page) = &tab.page {
            let id = tab.id;
            self.counter += 1;
            let token = self.counter;
            let proxy = self.proxy.clone();
            if probe_video(page, move |playing| {
                let _ = proxy.send_event(Msg::MinVideo(id, token, playing));
            })
            .is_ok()
            {
                self.min_probe = Some((id, token));
            }
        }
    }
    pub fn toggle_player(&mut self, target: &EventLoopWindowTarget<Msg>) -> Result<()> {
        self.menu_region(&[]);
        if self.player.is_some() {
            self.end_player();
            return Ok(());
        }
        let source = self.tabs[self.active].id;
        self.open_floating(target, source)
    }
}
#[cfg(test)]
// Use the production popup gate and the same two WebView2 profiles as Naut.
pub fn verify_players(
    events: &EventLoopWindowTarget<Msg>,
    controls: &WebView,
    parent: &Window,
    proxy: Proxy,
) -> Result<()> {
    let gate = player::Gate::default();
    let popups = crate::popups::Popups::default();
    let page = WebViewBuilder::new()
        .with_environment(controls.environment())
        .with_profile_name("Sites")
        .with_devtools(false)
        .build_as_child(parent)?;
    popups.observe(&page, 7, proxy, gate.clone())?;
    unsafe {
        page.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
    }
    let js = |page: &WebView, expression: &str| -> Result<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let args=HSTRING::from(json!({"expression":expression,"awaitPromise":true,"userGesture":true,"returnByValue":true}).to_string());
        unsafe {
            page.webview().CallDevToolsProtocolMethod(
                windows::core::w!("Runtime.evaluate"),
                &args,
                &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                    move |_, s| {
                        let _ = tx.send(s);
                        Ok(())
                    },
                )),
            )?;
        }
        Ok(webview2_com::wait_with_pump(rx)?)
    };
    for kind in ["video", "music", "spotify", "empty"] {
        let float = floating_window().build(events)?;
        assert!(!float.is_maximizable());
        assert!(float.is_resizable());
        let hwnd = HWND(float.hwnd() as _);
        let size = float.outer_size();
        unsafe {
            assert_eq!(GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_MAXIMIZEBOX.0, 0);
            for x in [450, -10, 25] {
                move_float(hwnd, POINT { x, y: 2 }, POINT { x: 30, y: 12 })?;
                let mut bounds = RECT::default();
                GetWindowRect(hwnd, &mut bounds)?;
                assert_eq!((bounds.left, bounds.top), (x - 30, -10));
                assert_eq!(float.outer_size(), size);
                assert!(!IsZoomed(hwnd).as_bool());
            }
        }
        let drag_actions = Rc::new(RefCell::new(Vec::new()));
        let drag_log = drag_actions.clone();
        let returned = std::rc::Rc::new(std::cell::Cell::new(false));
        let signal = returned.clone();
        let source_ratio = std::rc::Rc::new(std::cell::Cell::new(None));
        let ratio = source_ratio.clone();
        let changed = std::rc::Rc::new(std::cell::Cell::new(false));
        let switched = changed.clone();
        let compact_seen = std::rc::Rc::new(std::cell::Cell::new(false));
        let compact_flag = compact_seen.clone();
        let child = player::surface(&float, &page, move |action| {
            if action.starts_with("drag") {
                drag_log.borrow_mut().push(action.to_owned());
            }
            if let Some(r) = aspect(action) {
                ratio.set(Some(r));
            }
            if action == "music-layout" {
                switched.set(true);
            }
            if action == "music-compact" {
                compact_flag.set(true);
            }
            if action == "return" {
                signal.set(true);
            }
        })?;
        if matches!(kind, "music" | "video") {
            resize::video(hwnd, &child, if kind=="music" {0.} else {16./9.}, float.scale_factor());
            if kind == "music" {
                let other = floating_window().build(events)?;
                let second = HWND(other.hwnd() as _);
                let other_view = WebViewBuilder::new().with_environment(controls.environment()).build_as_child(&other)?;
                resize::video(second, &other_view, 16./9., other.scale_factor());
                resize::verify_float_snap(second, other.scale_factor())?;
                resize::stop_video(second);
                float.set_min_inner_size(Some(LogicalSize::new(220., 92.)));
                float.set_resizable(false);
                for compact in [true, false] {
                    resize::resize_music(&float, compact);
                    let expected = if compact { (368.,92.) } else { (560.,184.) };
                    let size = LogicalSize::new(expected.0,expected.1).to_physical::<u32>(float.scale_factor());
                    let mut r = RECT::default();
                    unsafe { GetClientRect(child.hwnd(), &mut r)?; }
                    assert_eq!((r.right, r.bottom), (size.width as i32,size.height as i32));
                }
            }
            resize::verify_float_snap(hwnd, float.scale_factor())?;
            resize::stop_video(hwnd);
        }
        if kind == "music" || kind == "spotify" {
            child.set_bounds(rect(0, 0, 560, 184))?;
        }
        let setup = r#"(async()=>{
            window[Symbol.for('naut.endPlayer')]?.()
            document.body.replaceChildren()
            document.title='Sample track'
            const page=document.createElement('h1')
            page.textContent='Original page';document.body.append(page)
            if('KIND'==='empty')return true
            if('KIND'==='spotify'){
              navigator.mediaSession.metadata=null
              const node=(tag,id,value='',parent=document.body)=>{
                const n=document.createElement(tag)
                n.dataset.testid=id;n.textContent=value;parent.append(n);return n
              }
              node('span','context-item-link','Northern Lights')
              node('span','context-item-info-artist','Test Artist')
              node('span','playback-position','1:07')
              node('span','playback-duration','3:29')
              const barWrap=node('div','playback-progressbar')
              const prog=document.createElement('input');prog.type='range';prog.min='0';prog.max='100';prog.value='32'
              prog.oninput=()=>window.sought=Number(prog.value)
              barWrap.append(prog)
              const play=node('button','control-button-playpause')
              play.ariaLabel='Pause';play.onclick=()=>window.paused=true
              const lyrics=node('button','lyrics-button')
              lyrics.onclick=()=>setTimeout(()=>node('div','lyrics-line-text','Sample lyrics'),70)
              window.fetch=async()=>({ok:false,status:404})
              const q=node('aside','queue')
              for(let i=0;i<10;i++){
                const row=node('div','tracklist-row','',q)
                node('span','internal-track-link','Song '+i,row)
                node('button','play-button','',row).onclick=()=>window.played=i
              }
              return true
            }
            const video=document.createElement('KIND'==='video'?'video':'audio')
            document.body.append(video);video.muted=true
            if('KIND'==='video'){
              const attach=Element.prototype.attachShadow
              Element.prototype.attachShadow=function(opts){
                 const shadow=attach.call(this,opts)
                 if(this.hasAttribute('data-naut-player'))window.noticeRoot=shadow
                 Element.prototype.attachShadow=attach
                 return shadow
              }
              const canvas=document.createElement('canvas');canvas.width=320;canvas.height=180
              const c=canvas.getContext('2d')
              c.fillStyle='#337789';c.fillRect(0,0,320,180)
              window.draw=setInterval(()=>c.fillRect(0,0,100,100),50)
              video.srcObject=canvas.captureStream(24)
            }else{
              clearInterval(window.draw)
              const art=document.createElement('canvas')
              art.width=256;art.height=256
              const c=art.getContext('2d')
              const fill=c.createLinearGradient(0,0,170,256)
              fill.addColorStop(0,'#185578');fill.addColorStop(1,'#ff9c85')
              c.fillStyle=fill;c.fillRect(0,0,256,256)
              c.fillStyle='#fff2b9';c.beginPath();c.arc(122,138,44,0,7);c.fill()
              c.fillStyle='#262546';c.fillRect(0,156,256,100)
              const first=art.toDataURL()
              c.fillStyle='#476045';c.fillRect(0,0,256,256)
              const second=art.toDataURL()
              const bar=document.createElement('ytmusic-player-bar')
              const thumb=document.createElement('img')
              thumb.className='image'
              bar.append(thumb)
              document.body.append(bar)
              const queue=document.createElement('ytmusic-player-queue')
              document.body.append(queue)
              for(const [i,title] of ['Sample track','New song','Light Years','Afterglow','Midnight','Deep Blue','Closing Time'].entries()){
                const row=document.createElement('ytmusic-player-queue-item')
                const label=document.createElement('span')
                label.className='song-title';label.textContent=title
                const image=new Image();image.src=i%2?second:first
                row.append(label,image);row.onclick=()=>window.played=i;queue.append(row)
              }
              const expand=document.createElement('button')
              expand.id='expand-player'
              bar.append(expand)
              expand.onclick=()=>setTimeout(()=>{
                const page=document.createElement('ytmusic-player-page')
                document.body.append(page)
                for(const name of ['Up next','Lyrics','Related']){
                  const tab=document.createElement('tp-yt-paper-tab')
                  tab.textContent=name;page.append(tab)
                  if(name==='Lyrics')tab.onclick=()=>setTimeout(()=>{
                    const shelf=document.createElement('ytmusic-description-shelf-renderer')
                    const content=document.createElement('div')
                    content.className='description'
                    content.textContent='Sample lyrics';shelf.append(content);page.append(shelf)
                  },50)
                }
              },50)
              for(const cls of ['shuffle','repeat']){
               const b=document.createElement('button')
               b.className=cls;b.onclick=()=>window[cls]=true;bar.append(b)
              }
              for(const direction of ['previous','next']){
                const b=document.createElement('button')
                b.className=direction+'-button'
                b.onclick=()=>{
                  thumb.src=direction==='next'?second:first
                  document.title=direction==='next'?'New song':'Sample track'
                  navigator.mediaSession.metadata=new MediaMetadata({title:document.title,artist:'Test artist',artwork:direction==='next'?[]:[{src:first,sizes:'256x256'}]})
                }
                bar.append(b)
                if(direction==='previous')b.click()
              }
              window.fetch=async()=>({ok:true,json:async()=>({duration:222,syncedLyrics:'[00:00.00]Intro\n[00:24.00]Verse\n[01:00.00]Chorus'})})
              window.ctx=new AudioContext()
              await ctx.resume()
              const dest=ctx.createMediaStreamDestination()
              const osc=ctx.createOscillator()
              osc.connect(dest);osc.start()
              video.srcObject=dest.stream
              Object.defineProperty(video,'duration',{value:222})
              Object.defineProperty(video,'currentTime',{value:67,writable:true})
            }
            await Promise.race([video.play(),new Promise((_,reject)=>setTimeout(reject,2500))])
            return true
        })()"#
            .replace("KIND", kind);
        let status = js(&page, &setup)?;
        assert!(status.contains("\"value\":true"), "{status}");
        gate.0.replace(Some((7, child.webview())));
        let (tx, rx) = std::sync::mpsc::channel();
        let prefs = Settings {
            theme: "Custom".into(),
            base_colour: "#000000".into(),
            accent_colour: "#ffffff".into(),
            ..Default::default()
        };
        player::start(&page, &prefs, move |s| {
            let _ = tx.send(s);
        })?;
        let mode = webview2_com::wait_with_pump(rx)?;
        assert_eq!(mode, if kind == "spotify" { "music" } else { kind });
        if kind != "empty" {
            let result = js(&child, r#"(()=>{
                const root=document.querySelector('main')
                const fire=(name,x,id=8)=>root.dispatchEvent(new PointerEvent(name,
                  {bubbles:true,pointerId:id,button:0,buttons:1,screenX:x,screenY:30}))
                fire('pointerdown',12)
                fire('pointermove',54)
                fire('pointercancel',54,9)
                fire('pointermove',55)
                fire('pointerup',55)
                fire('pointermove',80)
                return true
            })()"#)?;
            assert!(result.contains("\"value\":true"), "{result}");
            for _ in 0..10 {
                if drag_actions.borrow().len() >= 3 { break; }
                js(&child, "new Promise(r=>setTimeout(r,20))")?;
            }
            assert_eq!(&*drag_actions.borrow(), &["drag-start","drag-move","drag-end"], "{kind}");
            let initial = js(
                &child,
                r#"(()=>{
                const body=document.body,play=getComputedStyle(document.querySelector('.play'))
                return body.classList.contains('custom')&&getComputedStyle(body).backgroundColor==='rgb(0, 0, 0)'&&
                 (body.classList.contains('music') ? play.backgroundColor==='rgb(255, 255, 255)'&&play.color==='rgb(0, 0, 0)' : play.color==='rgb(255, 255, 255)')
            })()"#,
            )?;
            assert!(
                initial.contains("\"value\":true"),
                "{mode} theme: {initial}"
            );
            update_theme(
                &child,
                &Settings {
                    theme: "Custom".into(),
                    base_colour: "#ffffff".into(),
                    accent_colour: "#0044aa".into(),
                    ..Default::default()
                },
            )?;
            let palette_changed = js(
                &child,
                "document.body.style.getPropertyValue('--picked')==='#0044aa'&&getComputedStyle(document.querySelector('main')).getPropertyValue('--accent').trim()==='#0044aa'&&getComputedStyle(document.body).backgroundColor==='rgb(255, 255, 255)'",
            )?;
            assert!(
                palette_changed.contains("\"value\":true"),
                "{mode} update: {palette_changed}"
            );
            update_theme(&child, &Settings::default())?;
            let reset = js(
                &child,
                "document.body.classList.contains('music') ? getComputedStyle(document.querySelector('main')).getPropertyValue('--accent').trim()==='#c2acff' : !document.body.classList.contains('custom')&&!document.body.style.getPropertyValue('--picked')",
            )?;
            assert!(reset.contains("\"value\":true"), "{mode} reset: {reset}");
            if mode == "music" {
                for name in ["Ocean", "Forest", "Rose", "Graphite", "Daylight", "Dusk"] {
                    let prefs = Settings { theme: name.into(), ..Default::default() };
                    update_theme(&child, &prefs)?;
                    let check = r#"(()=>{
                      const [base,accent]=PAIR
                      const style=el=>getComputedStyle(el)
                      const matches=el=>style(el).getPropertyValue('--accent').trim()===accent
                      const active=document.createElement('button')
                      active.className='song'
                      active.setAttribute('aria-current','true')
                      active.style.borderLeftColor=accent
                      document.querySelector('.queue').append(active)
                      const highlighted=style(active).color===style(active).borderLeftColor
                      active.remove()
                      return highlighted && style(document.body).getPropertyValue('--strip').trim()===base &&
                        ['main','.seek','.level','.play'].every(sel=>matches(document.querySelector(sel)))
                    })()"#.replace("PAIR", &theme(&prefs)["music"].to_string());
                    let changed=js(&child,&check)?;
                    assert!(changed.contains("\"value\":true"),"{name} theme: {changed}");
                }
            }
            if kind == "music" {
                let loaded = js(
                    &child,
                    r#"(async()=>{
                 for(let i=0;i<40&&!document.querySelector('.cover');i++)await new Promise(resolve=>setTimeout(resolve,25))
                 return !!document.querySelector('.ambient')&&document.querySelector('.cover')?.naturalWidth===256
                })()"#,
                )?;
                assert!(loaded.contains("\"value\":true"), "{loaded}");
            }
            if mode == "music" {
                let queue = js(
                    &child,
                    r#"(async()=>{
                  const q=document.querySelector('.queue')
                  q.scrollTop=90
                  if(q.scrollTop<=0||document.querySelector('time').textContent!=='1:07')return false
                  q.querySelectorAll('.song')[5].click()
                  const mic=document.querySelector('.mic')
                  mic.click()
                  if(document.querySelector('.syncLyrics'))return false
                  const lyrics=document.querySelector('.words')
                  for(let i=0;i<45&&!document.querySelector('.lyric')&&lyrics.textContent!=='Sample lyrics';i++){
                    await new Promise(resolve=>setTimeout(resolve,50))
                  }
                  if(lyrics.hidden||(!document.querySelector('.lyric')&&lyrics.textContent!=='Sample lyrics'))return false
                  mic.click()
                  document.querySelector('.shuffle').click();document.querySelector('.repeat').click()
                  return lyrics.hidden&&!q.hidden&&q.scrollTop>0
                })()"#,
                )?;
                assert!(queue.contains("\"value\":true"), "{kind} {queue}");
                let played = js(
                    &page,
                    "window.played===5&&(!document.querySelector('ytmusic-player-bar')||(window.shuffle&&window.repeat))",
                )?;
                assert!(played.contains("\"value\":true"), "{kind} {played}");
                if kind == "music" {
                    js(&page, &include_str!("volume.js").replace("VOLUME_LEVEL", "50"))?;
                    let sync = js(
                        &child,
                        r#"(async()=>{
                          const s=document.querySelector('.level'),m=window.opener.document.querySelector('audio')
                          const seek=document.querySelector('.seek'),rect=seek.getBoundingClientRect()
                          const drag=(name,f)=>seek.dispatchEvent(new PointerEvent(name,{
                           pointerId:7,clientX:rect.left+rect.width*f,buttons:1,bubbles:true
                          }))
                          drag('pointerdown',.4)
                          if(!document.querySelector('.seekTip.show'))return 'music seek did not start'
                          m.currentTime=0
                          m.dispatchEvent(new Event('loadstart'))
                          drag('pointerup',.8)
                          if(m.currentTime!==0||document.querySelector('.seekTip.show'))return 'seek crossed track change '+m.currentTime
                          m.currentTime=67
                          m.dispatchEvent(new Event('timeupdate'))
                          const set=position=>{s.value=position;s.dispatchEvent(new Event('input'))}
                          set(.5)
                          if(m.muted||Math.abs(m.volume-.125)>.001)return 'effective level'
                          for(let i=0;i<3;i++){
                           if(Math.abs(+s.value-.5)>.001)return 'slider drift '+s.value
                           document.querySelector('.sound').click()
                           if(!m.muted)return 'mute failed'
                           document.querySelector('.sound').click()
                           if(m.muted||Math.abs(m.volume-.125)>.001)return 'unmute drift '+m.volume
                          }
                          set(0)
                          if(!m.muted||m.volume!==0)return 'mute'
                          const mic=document.querySelector('.mic')
                          mic.click()
                          if(document.querySelector('.syncLyrics'))return 'extra-button'
                          for(let i=0;i<20&&!document.querySelector('.lyric');i++)await new Promise(resolve=>setTimeout(resolve,30))
                          const lines=document.querySelectorAll('.lyric')
                          if(lines.length!==3||!lines[2].matches('[aria-current]'))return 'initial '+lines.length
                          lines[1].click()
                          if(!lines[1].matches('[aria-current]')||m.currentTime!==24)return 'seek'
                          mic.click()
                          return true
                        })()"#,
                    )?;
                    js(&page, &include_str!("volume.js").replace("VOLUME_LEVEL", "100"))?;
                    assert!(sync.contains("\"value\":true"), "{sync}");
                }
                // Verify timestamp seeking and compact music toggle.
                let seek_and_compact = js(
                    &child,
                    r#"(()=>{
                     const s=document.querySelector('.seek')
                     if(!s||s.disabled)return 'seek-disabled:'+!!s+':'+s?.disabled+':'+[...document.querySelectorAll('time')].map(t=>t.textContent).join('/')
                     s.value='0.5'
                     s.dispatchEvent(new Event('input',{bubbles:true}))
                     s.dispatchEvent(new Event('change',{bubbles:true}))
                     const c=document.querySelector('button.shrink')
                     if(!c)return 'no-shrink'
                     c.click()
                     const entered=document.body.classList.contains('compact')&&!!document.querySelector('.transport .play')
                     if(!entered)return 'enter-fail:'+document.body.className+':'+!!document.querySelector('.transport .play')
                     c.click()
                     const exited=!document.body.classList.contains('compact')&&!!document.querySelector('.tools .play')
                     return exited?'ok':'exit-fail:'+document.body.className+':'+!!document.querySelector('.tools .play')
                    })()"#,
                )?;
                assert!(
                    seek_and_compact.contains("\"value\":\"ok\""),
                    "{kind} {seek_and_compact}"
                );
                assert!(compact_seen.get(), "{kind} compact IPC missing");
                if kind == "music" {
                    let sought = js(
                        &page,
                        "Math.abs(document.querySelector('audio').currentTime-111)<2",
                    )?;
                    assert!(sought.contains("\"value\":true"), "{sought}");
                }
            }
            if kind == "video" {
                // Keep the real captured track running while providing a
                // deterministic seekable test source for the preview decoder.
                use base64::prelude::*;
                let preview = js(&child, &r#"(async()=>{
                  const m=window.opener.document.querySelector('video')
                  const seek=document.querySelector('.seek'),tip=document.querySelector('.seekTip')
                  const frame=tip.querySelector('canvas'),clock=document.querySelector('.videoTime')
                  const fire=(name,f)=>{
                   const r=seek.getBoundingClientRect()
                   seek.dispatchEvent(new PointerEvent(name,{pointerId:4,clientX:r.left+f*r.width,bubbles:true,buttons:1}))
                  }
                  let seconds=134,seeks=0
                  try{
                   Object.defineProperties(m,{
                    currentTime:{get:()=>seconds,set:v=>{seconds=v;seeks++},configurable:true},
                    duration:{value:7322,configurable:true},
                    srcObject:{value:null,configurable:true},
                    currentSrc:{value:'data:video/webm;base64,TEST_CLIP',configurable:true}
                   })
                   document.body.classList.remove('idle')
                   m.dispatchEvent(new Event('durationchange'))
                   if(clock.textContent!=='2:14/2:02:02'||seek.disabled)return 'clock '+clock.textContent
                   document.querySelector('button.right').dispatchEvent(new PointerEvent('pointerenter'))
                   if(tip.matches('.show'))return 'skip button showed preview'
                   fire('pointermove',.5)
                   if(!tip.matches('.show')||tip.textContent!=='1:01:01')return 'hover '+tip.textContent
                   for(let i=0;frame.hidden&&i<45;i++)await new Promise(resolve=>setTimeout(resolve,40))
                   if(frame.hidden||!frame.offsetWidth)return 'missing WebM thumbnail'
                   if(m.currentTime!==134||seeks)return 'hover moved playback'
                   for(const f of [0,1]){
                    fire('pointermove',f)
                    const r=tip.getBoundingClientRect()
                    if(r.left<0||r.right>innerWidth||r.top<0)return 'tooltip outside video '+JSON.stringify(r)
                   }
                   fire('pointerdown',.2);fire('pointermove',.7);fire('pointercancel',0)
                   if(tip.matches('.show')||seeks||seconds!==134)return 'cancel changed playback'
                   fire('pointerdown',.2);fire('pointermove',.6);fire('pointerup',.5)
                   if(seeks!==1||Math.abs(seconds-3661)>.1)return 'commit '+seeks+' '+seconds
                   seek.value='0.25'
                   seek.dispatchEvent(new Event('input',{bubbles:true}))
                   seek.dispatchEvent(new Event('change',{bubbles:true}))
                   if(seeks!==2||Math.abs(seconds-1830.5)>.1)return 'duplicate keyboard seek '+seeks
                   if(seek.getAttribute('aria-valuetext')!=='30:30 / 2:02:02')return 'stale timestamp'
                   fire('pointerdown',.45)
                   m.dispatchEvent(new Event('emptied'))
                   fire('pointerup',.8)
                   if(!frame.hidden||tip.matches('.show')||seeks!==2)return 'seek crossed source change'
                   // The canvas MediaStream is live and has a fixed playback rate.
                   Object.defineProperty(m,'playbackRate',{value:1.5,configurable:true})
                   m.dispatchEvent(new Event('ratechange'))
                   if(document.querySelector('.speed').textContent!=='1.5x')return 'stale speed'
                   return 'ok'
                  }finally{
                   for(const key of ['currentTime','duration','srcObject','currentSrc','playbackRate'])delete m[key]
                   m.dispatchEvent(new Event('ratechange'))
                   m.dispatchEvent(new Event('durationchange'))
                  }
                })()"#.replace("TEST_CLIP", &BASE64_STANDARD.encode(include_bytes!("test-wallpaper.webm"))))?;
                assert!(preview.contains("\"value\":\"ok\""), "{preview}");
            }
            let check = js(
                &child,
                r#"(()=>{
                document.body.classList.add('open')
                const video=document.querySelector('video')
                const art=document.querySelector('.art')
                const ok=(!document.querySelector('h1')&&document.querySelector('.play')&&document.querySelector('.seek')&&
                   (video?video.videoWidth===320&&video.muted&&!art:!!art))
                document.querySelector('.play').click()
                return !!ok
            })()"#,
            )?;
            assert!(check.contains("\"value\":true"), "{check}");
            if kind == "spotify" {
                let paused = js(&page, "window.paused===true")?;
                assert!(paused.contains("\"value\":true"), "{paused}");
                continue;
            }
            if kind == "music" {
                let skipped = js(
                    &child,
                    r#"(async()=>{
                  const before=document.querySelector('.cover').src
                  const list=document.querySelector('.queue')
                  list.scrollTop=49
                  const offset=list.scrollTop
                  const buttons=[...list.querySelectorAll('.song')]
                  if(!buttons[0]?.matches('[aria-current]'))return 'initial highlight'
                  document.querySelector('.next').click()
                  for(let i=0;i<50;i++){
                     await new Promise(resolve=>setTimeout(resolve,30))
                     if(document.querySelector('.cover').src!==before&&buttons[1].matches('[aria-current]'))break
                  }
                  if(buttons[0].matches('[aria-current]')||!buttons[1].matches('[aria-current]'))return 'wrong next highlight'
                  if(list.scrollTop!==offset||buttons.some((b,i)=>list.children[i]!==b))return 'unchanged rows replaced'
                  if(document.querySelector('strong').textContent!=='New song'||document.querySelector('.cover').src===before)return false
                  document.querySelector('.previous').click()
                  for(let i=0;i<50;i++){
                    await new Promise(resolve=>setTimeout(resolve,30))
                    if(document.querySelector('.cover').src===before&&buttons[0].matches('[aria-current]'))break
                  }
                  const source=window.opener.document.querySelectorAll('ytmusic-player-queue-item')
                  source[4].querySelector('.song-title').textContent='Changed song'
                  for(let i=0;i<50&&buttons[4].isConnected;i++)await new Promise(resolve=>setTimeout(resolve,30))
                  if(list.children[4]?.title!=='Changed song'||list.scrollTop!==offset)return 'queue edit missing'
                  if(buttons.some((b,i)=>i!==4&&list.children[i]!==b))return 'unrelated row replaced'
                  list.children[4].click()
                  if(window.opener.played!==4)return 'queue click stale'
                  return document.querySelector('strong').textContent==='Sample track' && document.querySelector('.cover').src===before
                })()"#,
                )?;
                assert!(skipped.contains("\"value\":true"), "{skipped}");
            } else {
                let hidden = js(
                    &page,
                    "document.querySelector('video').style.opacity==='0' && !!document.querySelector('[data-naut-player]')",
                )?;
                assert!(hidden.contains("\"value\":true"), "{hidden}");
                js(&page, "window.noticeRoot.querySelector('button').click()")?;
                js(&child, "new Promise(resolve=>setTimeout(resolve,100))")?;
                assert_eq!(source_ratio.get(), Some(16. / 9.));
                assert!(returned.get(), "Return to tab did not reach the host");
                js(
                    &child,
                    "document.querySelector('button.music').click();new Promise(resolve=>setTimeout(resolve,150))",
                )?;
                assert!(changed.get(), "Switching to music view failed");
                let restored = js(
                    &page,
                    "window[Symbol.for('naut.endPlayer')](); !document.querySelector('video').style.opacity && !document.querySelector('[data-naut-player]')",
                )?;
                assert!(restored.contains("\"value\":true"), "{restored}");
            }
            let source = js(
                &page,
                "!!document.querySelector('h1') && document.querySelector('audio,video').paused",
            )?;
            assert!(source.contains("\"value\":true"), "{source}");
        }
    }
    // Verify auto-PiP probe filtering and docked in-browser video player mode.
    let probe_setup = r#"(async()=>{
        window[Symbol.for('naut.endPlayer')]?.()
        document.body.replaceChildren()
        const bg=document.createElement('video')
        bg.muted=true;bg.loop=true;bg.style.width='320px';bg.style.height='180px'
        const canvas=document.createElement('canvas');canvas.width=320;canvas.height=180
        const c=canvas.getContext('2d');c.fillStyle='#225566';c.fillRect(0,0,320,180)
        bg.nextFrame=i=>c.clearRect(i,0,1,1)
        bg.srcObject=canvas.captureStream(24)
        document.body.append(bg)
        await bg.play()
        return true
    })()"#;
    assert!(js(&page, probe_setup)?.contains("\"value\":true"));
    let (ptx, prx) = std::sync::mpsc::channel();
    probe_video(&page, move |found| {
        let _ = ptx.send(found);
    })?;
    assert!(
        !webview2_com::wait_with_pump(prx)?,
        "muted loop video should not auto-pop"
    );
    assert!(js(&page, "(()=>{const v=document.querySelector('video');v.loop=false;v.controls=true;return true})()")?.contains("\"value\":true"));
    let (ptx, prx) = std::sync::mpsc::channel();
    probe_video(&page, move |found| {
        let _ = ptx.send(found);
    })?;
    assert!(
        webview2_com::wait_with_pump(prx)?,
        "playing video should auto-pop"
    );
    let dock_child = player::surface(parent, &page, |_| {})?;
    dock_child.set_bounds(rect(20, 20, 384, 216))?;
    gate.0.replace(Some((7, dock_child.webview())));
    let (dtx, drx) = std::sync::mpsc::channel();
    start_mode(&page, &Settings::default(), true, move |s| {
        let _ = dtx.send(s);
    })?;
    assert_eq!(webview2_com::wait_with_pump(drx)?, "video");
    let docked_ok = js(
        &dock_child,
        "document.body.classList.contains('docked')&&!!document.querySelector('button.detach')&&!!document.querySelector('button.lock')&&!document.querySelector('button.music')&&document.querySelector('video')?.videoWidth===320",
    )?;
    assert!(docked_ok.contains("\"value\":true"), "{docked_ok}");
    // As in production, apply bounds again once the popup has attached.
    dock_child.set_bounds(rect(20, 20, 384, 216))?;
    let compact = js(
        &dock_child,
        r#"(async()=>{
            const main=document.querySelector('main')
            main.style.width='384px'
            main.style.height='216px'
            const controls=document.querySelector('.controls')
            const options=document.querySelector('#videoOptions')
            return !options.hidden && !!options.querySelector('.detach') && !!controls.querySelector('.level') &&
                controls.querySelector('.seek').offsetWidth>100 && !controls.querySelector('.more')
        })()"#,
    )?;
    assert!(compact.contains("\"value\":true"), "{compact}");
    let lock_ok = js(
        &dock_child,
        "window.__nautLock(true);const a=document.body.classList.contains('locked')&&['.lock','.close','.play','.level','.detach'].every(sel=>document.querySelector(sel).offsetWidth>0);window.__nautLock(false);a&&!document.body.classList.contains('locked')",
    )?;
    assert!(lock_ok.contains("\"value\":true"), "{lock_ok}");
    let continuous = js(&page, r#"(async()=>{
        const v=document.querySelector('video'), track=v.srcObject.getVideoTracks()[0]
        const start=v.currentTime
        let paused=false
        v.addEventListener('pause',()=>paused=true,{once:true})
        if(v.style.opacity==='0')return false
        window[Symbol.for('naut.endPlayer')]?.()
        for(let i=0;i<12&&v.currentTime<=start;i++){
          v.nextFrame(i)
          track.requestFrame?.()
          await new Promise(r=>setTimeout(r,40))
        }
        return !paused&&!v.paused&&track.readyState==='live'&&v.currentTime>start
    })()"#)?;
    assert!(continuous.contains("\"value\":true"), "{continuous}");
    Ok(())
}
