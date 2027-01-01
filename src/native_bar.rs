//! Native Windows controls while the active tab displays a website.
//! No page screenshots. Only the trusted controls view provides its layout.
use super::*;
use base64::prelude::*;
use resvg::{tiny_skia as sk, usvg};
use std::cell::{Cell, RefCell};
use windows::Win32::{
    Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};

type BoxPx = [i32; 4];
#[derive(Deserialize)]
struct Symbol {
    r: BoxPx,
    site: String,
    path: String,
    color: u32,
    #[serde(default)]
    fill: bool,
}
#[derive(Deserialize)]
struct Tool {
    r: BoxPx,
    index: usize,
    op: String,
    disabled: bool,
    glyph: Option<Symbol>,
    label: BoxPx,
    text: String,
    color: u32,
    font: f64,
    fits: bool,
    engine: Option<EngineBadge>,
}
#[derive(Deserialize)]
struct EngineBadge {
    name: String,
    badge: BoxPx,
    image: BoxPx,
}
#[derive(Deserialize)]
struct Slot {
    id: u64,
    r: BoxPx,
    url: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Layout {
    ticket: u64,
    dpi: f64,
    active: usize,
    #[serde(default)]
    back: bool,
    #[serde(default)]
    forward: bool,
    #[serde(default)]
    star: bool,
    header: BoxPx,
    strip: BoxPx,
    field: BoxPx,
    address: BoxPx,
    drag: BoxPx,
    tools: Vec<Tool>,
    tabs: Vec<Slot>,
    bar: u32,
    tab_rest: u32,
    top: u32,
    #[serde(rename = "box")]
    box_: u32,
    box_edge: u32,
    bottom_edge: u32,
    box_radius: f64,
    ink: u32,
    url_color: u32,
    sub: u32,
    accent: u32,
}

#[derive(Clone, PartialEq)]
struct TabFace {
    id: u64,
    title: String,
    private: bool,
    loading: bool,
    playing: bool,
    media: bool,
    unloaded: bool,
}
impl From<&Tab> for TabFace {
    fn from(t: &Tab) -> Self {
        Self {
            id: t.id,
            title: t.title.clone(),
            private: t.private,
            loading: t.loading,
            playing: t.playing,
            media: t.playing || t.has_media,
            unloaded: t.unloaded,
        }
    }
}
impl TabFace {
    fn matches(&self, t: &Tab) -> bool {
        self.id == t.id
            && self.private == t.private
            && self.title == t.title
            && self.loading == t.loading
            && self.playing == t.playing
            && self.media == (t.playing || t.has_media)
            && self.unloaded == t.unloaded
    }
}
impl Layout {
    fn same_toolbar(
        &self,
        tabs: &[Tab],
        next: usize,
        back: bool,
        forward: bool,
        star: bool,
    ) -> bool {
        let before = &tabs[self.active];
        let after = &tabs[next];
        let web = |u: &str| u.starts_with("https://") || u.starts_with("http://");
        web(&before.url)
            && web(&after.url)
            && before.private == after.private
            && before.url.starts_with("https://") == after.url.starts_with("https://")
            && !after.url.starts_with("https://chromewebstore.google.com/")
            && self.star == star
            && self.back == back
            && self.forward == forward
    }
    fn px(&self, v: f64) -> i32 {
        (v * self.dpi).round() as i32
    }
    fn matches(
        &self,
        tabs: &[Tab],
        active: usize,
        dim: PhysicalSize<u32>,
        height: i32,
        scale: f64,
    ) -> bool {
        self.active == active
            && active < tabs.len()
            && tabs.len() == self.tabs.len()
            && self
                .tabs
                .iter()
                .zip(tabs)
                .all(|(s, t)| s.id == t.id && s.url == t.url)
            && (self.dpi - scale).abs() < 0.01
            && (0.5..=6.).contains(&scale)
            && self.header[0..2] == [0, 0]
            && self.header[2].abs_diff(dim.width as i32) <= 1
            && self.header[3].abs_diff(height) <= 1
            && (1..=24576).contains(&self.header[2])
            && (1..=600).contains(&self.header[3])
            && self.header[2] * self.header[3] <= 5_000_000
    }
}

fn inside([l, t, r, b]: BoxPx, x: i32, y: i32) -> bool {
    x >= l && x < r && y >= t && y < b
}
fn rgb(c: u32) -> sk::Color {
    sk::Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)
}
fn mix(a: u32, b: u32, percent: u32) -> u32 {
    [0u32, 8, 16]
        .into_iter()
        .map(|k| ((((a >> k) & 255) * (100 - percent) + ((b >> k) & 255) * percent) / 100) << k)
        .sum()
}
fn rect_fill(p: &mut sk::Pixmap, [l, t, r, b]: BoxPx, c: u32, radius: i32, flat_base: bool) {
    if r <= l || b <= t {
        return;
    }
    let mut paint = sk::Paint::default();
    paint.set_color(rgb(c));
    let (l, t, r, b) = (l as f32, t as f32, r as f32, b as f32);
    let k = (radius as f32).min((b - t) / 2.).min((r - l) / 2.);
    let m = if flat_base { 0. } else { k };
    let mut q = sk::PathBuilder::new();
    q.move_to(l, t + k);
    q.quad_to(l, t, l + k, t);
    q.line_to(r - k, t);
    q.quad_to(r, t, r, t + k);
    q.line_to(r, b - m);
    q.quad_to(r, b, r - m, b);
    q.line_to(l + m, b);
    q.quad_to(l, b, l, b - m);
    q.close();
    if let Some(path) = q.finish() {
        p.fill_path(
            &path,
            &paint,
            sk::FillRule::Winding,
            sk::Transform::identity(),
            None,
        );
    }
}
include!(concat!(env!("OUT_DIR"), "/native-art.rs"));
fn glyph(p: &mut sk::Pixmap, [x, y, r, b]: BoxPx, d: &str, color: u32, solid: bool) {
    if d.is_empty() || d.len() > 4096 || r <= x || b <= y {
        return;
    }
    if !d
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b" +-.,\n".contains(&c))
    {
        return;
    }
    let kind = if solid {
        format!("fill=\"#{color:06x}\"")
    } else {
        format!(
            "fill=\"none\" stroke=\"#{color:06x}\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\""
        )
    };
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\"><path {kind} d=\"{d}\"/></svg>"
    );
    if let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) {
        let tr = sk::Transform::from_scale((r - x) as f32 / 24., (b - y) as f32 / 24.)
            .post_translate(x as f32, y as f32);
        resvg::render(&tree, tr, &mut p.as_mut());
    }
}
fn favicon(p: &mut sk::Pixmap, area: BoxPx, site: &str, icons: &icons::Icons) -> bool {
    let Some(data) = icons.get(site).filter(|s| s.len() < 1024 * 1024) else {
        return false;
    };
    let Ok(bytes) = BASE64_STANDARD.decode(data) else {
        return false;
    };
    let Some(header) = bytes.get(16..24) else {
        return false;
    };
    if header
        .chunks_exact(4)
        .any(|s| u32::from_be_bytes(s.try_into().unwrap()) > 512)
    {
        return false;
    }
    let Ok(image) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) else {
        return false;
    };
    let rgba = image.into_rgba8();
    draw_image(p, area, rgba.width(), rgba.height(), rgba.as_raw())
}
fn draw_image(
    p: &mut sk::Pixmap,
    [x, y, r, b]: BoxPx,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> bool {
    if x >= r || y >= b {
        return false;
    }
    let Some(mut src) = sk::Pixmap::new(width, height) else {
        return false;
    };
    for (pixel, color) in src.pixels_mut().iter_mut().zip(rgba.chunks_exact(4)) {
        *pixel = sk::ColorU8::from_rgba(color[0], color[1], color[2], color[3]).premultiply();
    }
    let scale = sk::Transform::from_scale(
        (r - x) as f32 / src.width() as f32,
        (b - y) as f32 / src.height() as f32,
    )
    .post_translate(x as f32, y as f32);
    let paint = sk::PixmapPaint {
        quality: sk::FilterQuality::Bilinear,
        ..Default::default()
    };
    p.draw_pixmap(0, 0, src.as_ref(), &paint, scale, None);
    true
}

fn fallback_icon(p: &mut sk::Pixmap, icon: BoxPx, site: &str, l: &Layout, text: &mut Vec<Label>) {
    let host = site.split_once("://").map_or(site, |(_, h)| h);
    let host = if host.starts_with('[') {
        host.split_once("]:")
            .map_or(host, |(prefix, _)| &host[..prefix.len() + 1])
    } else {
        host.split(':').next().unwrap_or(host)
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let hue = host.chars().fold(0u32, |a, c| (a * 31 + c as u32) % 360);
    let sector = hue as f32 / 60.;
    let m = 54u32;
    let n = m + (81. * (1. - (sector % 2. - 1.).abs())) as u32;
    let [red, green, blue] = match hue / 60 {
        0 => [135, n, m],
        1 => [n, 135, m],
        2 => [m, 135, n],
        3 => [m, n, 135],
        4 => [n, m, 135],
        _ => [135, m, n],
    };
    rect_fill(p, icon, (red << 16) | (green << 8) | blue, l.px(3.), false);
    text.push(Label(
        icon,
        0xffffff,
        host.chars().take(1).collect::<String>().to_uppercase(),
        -l.px(11.),
        false,
    ))
}

#[cfg_attr(test, derive(Debug, PartialEq))]
struct Label(BoxPx, u32, String, i32, bool);
#[derive(Clone, Copy, PartialEq)]
enum TabPart { Body, Media, Close }

#[derive(Clone, Copy, PartialEq)]
enum Press {
    Tab(usize, TabPart, i32),
    Tool(usize),
    Address,
}

struct Surface {
    owner: tearoff::Replies,
    layout: Layout,
    tabs: Vec<TabFace>,
    canvas: Canvas,
    pressed: Option<Press>,
    hover_sent: bool,
}
// Detached tabs share an event loop, but never a toolbar or an input target.
// The subclass owns no Browser references, even during HWND destruction.
thread_local! {
    static SURFACES: RefCell<std::collections::HashMap<isize, Surface>> = RefCell::default();
}
pub struct Host {
    window: HWND,
    active: Cell<bool>,
}
impl Host {
    pub fn new(parent: HWND) -> Option<Self> {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows::core::w!("STATIC"),
                None,
                WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(0x100 /* SS_NOTIFY */),
                0,
                0,
                1,
                1,
                Some(parent),
                None,
                None,
                None,
            )
            .ok()?;
            if !SetWindowSubclass(window, Some(bar_proc), 42, 0).as_bool() {
                let _ = DestroyWindow(window);
                return None;
            }
            Some(Self {
                window,
                active: Cell::new(false),
            })
        }
    }
    pub fn active(&self) -> bool {
        self.active.get()
    }
    fn present(
        &self,
        layout: Layout,
        tabs: Vec<TabFace>,
        canvas: Canvas,
        owner: tearoff::Replies,
    ) -> bool {
        let [_, _, width, height] = layout.header;
        SURFACES.with(|s| {
            s.borrow_mut().insert(
                self.window.0 as isize,
                Surface {
                    owner,
                    layout,
                    tabs,
                    canvas,
                    pressed: None,
                    hover_sent: false,
                },
            );
        });
        self.active.set(true);
        unsafe {
            if SetWindowPos(
                self.window,
                Some(HWND_TOP),
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_err()
            {
                self.hide();
                return false;
            }
            let _ = InvalidateRect(Some(self.window), None, false);
            let _ = UpdateWindow(self.window);
        }
        true
    }
    pub fn hide(&self) {
        if self.active.replace(false) {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
            SURFACES.with(|s| s.borrow_mut().remove(&(self.window.0 as isize)));
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.hide();
        unsafe {
            let _ = RemoveWindowSubclass(self.window, Some(bar_proc), 42);
            let _ = DestroyWindow(self.window);
        }
    }
}

impl Surface {
    fn dispatch(&self, name: &str, arg: &str) {
        let _ = self.owner.send_event(Msg::Command(name.into(), arg.into()));
    }
    fn pointer(&mut self, msg: u32, x: i32, y: i32) {
        let l = &self.layout;
        let dispatch = |name: &str, arg: &str| {
            let _ = self.owner.send_event(Msg::Command(name.into(), arg.into()));
        };
        let hit = l.tabs.iter().position(|t| inside(t.r, x, y));
        let tool = l.tools.iter().find(|t| inside(t.r, x, y));
        let target = if let Some(i) = hit {
            let dx = l.tabs[i].r[2] - x;
            let part = if dx <= l.px(30.) {
                TabPart::Close
            } else if self.tabs[i].media && dx <= l.px(58.) {
                TabPart::Media
            } else {
                TabPart::Body
            };
            Some(Press::Tab(i, part, x))
        } else if let Some(t) = tool {
            (!t.disabled).then_some(Press::Tool(t.index))
        } else {
            inside(l.field, x, y).then_some(Press::Address)
        };
        if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            self.pressed = target;
            if target.is_none() && inside(l.drag, x, y) {
                if msg == WM_LBUTTONDBLCLK {
                    dispatch("max", "");
                } else {
                    dispatch("drag", &json!([x, y]).to_string());
                }
            }
            return;
        }
        // Capture delivers mouse-up even over a different control. A tab drag
        // must never activate the window close button, a tool, or another tab's X.
        if msg == WM_LBUTTONUP {
            let Some(start) = self.pressed.take() else { return };
            if let Press::Tab(from, part, initial) = start {
                let id = self.tabs[from].id;
                if part == TabPart::Body && (y < l.strip[1] - l.px(22.)
                    || y > l.strip[3] + l.px(32.)
                    || x < -l.px(24.) || x > l.strip[2] + l.px(24.))
                {
                    dispatch("tearOff", &id.to_string());
                } else if let Some(Press::Tab(to, end, _)) = target {
                    if from != to && part == TabPart::Body && (x - initial).abs() > l.px(5.) {
                        dispatch("moveTab", &json!([id, to]).to_string());
                    } else if from == to && part == end {
                        let op = match part {
                            TabPart::Body => "select",
                            TabPart::Media => "toggleMedia",
                            TabPart::Close => "close",
                        };
                        dispatch(op, &id.to_string());
                    }
                }
                return;
            }
            if target != Some(start) { return; }
        }
        if let Some(i) = hit {
            let tab = &self.tabs[i];
            if msg == WM_MBUTTONUP {
                dispatch("close", &tab.id.to_string());
                return;
            }
            if msg == WM_RBUTTONUP {
                dispatch("nativeTabMenu", &tab.id.to_string());
                return;
            }
            return;
        }
        if let Some(tool) = tool {
            if tool.disabled {
                return;
            }
            if msg == WM_LBUTTONUP
                && matches!(
                    tool.op.as_str(),
                    "back"
                        | "forward"
                        | "reload"
                        | "stop"
                        | "new"
                        | "min"
                        | "max"
                        | "exit"
                        | "stream"
                        | "incognito"
                        | "player"
                        | "bookmark"
                )
            {
                dispatch(&tool.op, "");
            } else if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                let kind = if msg == WM_RBUTTONUP {
                    "right"
                } else if msg == WM_MBUTTONUP {
                    "middle"
                } else {
                    "left"
                };
                dispatch(
                    "nativeTool",
                    &json!([l.ticket, tool.index, kind]).to_string(),
                )
            }
        } else if inside(l.field, x, y) && msg == WM_LBUTTONUP {
            dispatch("address", "")
        }
    }
}

unsafe extern "system" fn bar_proc(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut ps);
            SURFACES.with(|s| {
                if let Ok(s) = s.try_borrow()
                    && let Some(s) = s.get(&(window.0 as isize))
                {
                    s.canvas.paint(dc)
                }
            });
            let _ = EndPaint(window, &ps);
        }
        return LRESULT(0);
    }
    let x = l.0 as i16 as i32;
    let y = (l.0 >> 16) as i16 as i32;
    if msg == WM_CAPTURECHANGED || msg == WM_CANCELMODE {
        SURFACES.with(|slot| {
            if let Ok(mut state) = slot.try_borrow_mut()
                && let Some(s) = state.get_mut(&(window.0 as isize))
            {
                s.pressed = None
            }
        });
    }
    if matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_MBUTTONUP
            | WM_RBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_MOUSEMOVE
            | WM_MOUSEWHEEL
    ) {
        let mut capture = false;
        SURFACES.with(|s| {
            let Ok(mut slot) = s.try_borrow_mut() else {
                return;
            };
            let Some(s) = slot.get_mut(&(window.0 as isize)) else {
                return;
            };
            if msg == WM_MOUSEMOVE {
                // Rich hover states, URL selection, menu keys and accessibility
                // use the existing controls as soon as the pointer enters.
                if s.pressed.is_none() && !s.hover_sent {
                    s.hover_sent = true;
                    s.dispatch("nativeHover", "")
                }
            } else if msg == WM_MOUSEWHEEL {
                let mut pt = windows::Win32::Foundation::POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(window, &mut pt);
                }
                if let Some(t) = s.layout.tabs.iter().find(|t| inside(t.r, pt.x, pt.y)) {
                    s.dispatch(
                        "nativeWheel",
                        &json!([t.id, -((w.0 >> 16) as i16 as i32)]).to_string(),
                    );
                }
            } else {
                s.pointer(msg, x, y);
                capture = matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) && s.pressed.is_some();
            }
        });
        // Capture can synchronously notify a different Naut window.
        if capture {
            unsafe {
                let _ = SetCapture(window);
            }
        }
        if msg == WM_LBUTTONUP && unsafe { GetCapture() } == window {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(window, msg, w, l) }
}

impl Browser {
    pub fn native_active(&self) -> bool {
        self.native.as_ref().is_some_and(Host::active)
    }

    fn native_eligible(&self) -> bool {
        self.ui_ready
            && self.tray.is_none()
            && self.page().is_some()
            && !self.tabs[self.active].loading
            && !self.is_page_fullscreen()
            && !self.window.is_minimized()
            && !self.clipped.get()
            && self.warning.is_empty()
            && self.panel.is_empty()
            && self.extension_panel.is_none()
            && self.player.is_none()
            && !self.stream_border_active()
            && self.pending_protocol.is_none()
            && !self.downloads.busy()
            && !self.private.as_ref().is_some_and(|p| p.downloads.busy())
            && !matches!(
                self.update.phase.as_str(),
                "available" | "downloading" | "error"
            )
    }
    pub fn start_native(&self, json: &str) {
        let Some(host) = self.native.as_ref().filter(|h| !h.active()) else {
            return;
        };
        // Ignore a delayed layout after Alt+Tab. With focus in a WebView
        // child, Tao can report the parent unfocused while it is foreground.
        if (!self.window.is_focused() && unsafe { GetForegroundWindow() } != self.hwnd())
            || !self.native_eligible()
        {
            return;
        }
        let Ok(layout) = serde_json::from_str::<Layout>(json) else {
            return;
        };
        if !layout.matches(
            &self.tabs,
            self.active,
            self.window.inner_size(),
            self.margins()[1],
            self.window.scale_factor(),
        ) {
            return;
        }
        let tabs: Vec<_> = self.tabs.iter().map(TabFace::from).collect();
        let Some(canvas) = Canvas::draw(&layout, &tabs, &self.icons.read().unwrap()) else {
            return;
        };
        if !host.present(layout, tabs, canvas, self.replies()) {
            return;
        }
        if self.ui.set_visible(false).is_err() || !sleep_silent(&self.ui) {
            host.hide();
            let _ = self.ui.set_visible(true);
        }
    }
    pub fn flush_deferred_icons(&self) {
        let mut pending = self.deferred_icons.borrow_mut();
        if !pending.is_empty() {
            let batch = serde_json::to_string(&*pending).expect("icon origins");
            if self.ui.evaluate_script(&format!("setIcons({batch})")).is_ok() {
                pending.clear();
            }
        }
    }
    pub fn repaint_native_icon(&self, site: &str) -> bool {
        let Some(host) = self.native.as_ref().filter(|h| h.active()) else { return false };
        SURFACES.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(s) = guard.get_mut(&(host.window.0 as isize)) else { return false };
            if !s.layout.tools.iter().any(|t| t.glyph.as_ref().is_some_and(|g| g.site == site))
                && !s.layout.tabs.iter().any(|t| icons::origin(&t.url).as_deref() == Some(site))
            {
                return true;
            }
            let Some(canvas) = Canvas::draw(&s.layout, &s.tabs, &self.icons.read().unwrap()) else {
                return false;
            };
            s.canvas = canvas;
            unsafe { let _ = InvalidateRect(Some(host.window), None, false); }
            true
        })
    }
    pub fn end_native(&self) {
        if let Some(host) = &self.native
            && host.active()
        {
            host.hide();
            wake(&self.ui);
            self.ui_low.set(false);
            if self.tray.is_none() {
                self.flush_deferred_icons();
                let _ = self.ui.set_visible(true);
                self.render_frame(false);
            }
        }
    }
    // Keep the controls document suspended across compatible page switches.
    // Any change to toolbar geometry, permissions or navigation indicators
    // uses the full controls view before showing the new page.
    pub fn native_selection(&self) -> bool {
        let Some(host) = self.native.as_ref().filter(|host| host.active()) else {
            return false;
        };
        if self.prefs.match_site || !self.native_eligible() {
            return false;
        }
        let Some(page) = self.page() else {
            return false;
        };
        let (Ok(back), Ok(forward)) = (page.can_go_back(), page.can_go_forward()) else {
            return false;
        };
        let star = self
            .bookmarks
            .find(&self.library, &self.tabs[self.active].url)
            .is_some();
        let dim = self.window.inner_size();
        let height = self.margins()[1];
        let scale = self.window.scale_factor();
        SURFACES.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(s) = guard.get_mut(&(host.window.0 as isize)) else {
                return false;
            };
            let previous = s.layout.active;
            if s.pressed.is_some()
                || s.hover_sent
                || !s.layout.matches(&self.tabs, previous, dim, height, scale)
                || !s
                    .layout
                    .same_toolbar(&self.tabs, self.active, back, forward, star)
                || !s
                    .tabs
                    .iter()
                    .zip(&self.tabs)
                    .all(|(face, t)| face.matches(t))
            {
                return false;
            }
            // A history callback can leave the URL, tab and both navigation
            // buttons identical. The existing surface is already correct.
            if previous == self.active {
                return true;
            }
            s.layout.active = self.active;
            if !s
                .canvas
                .select(&s.layout, &s.tabs, previous, &self.icons.read().unwrap())
            {
                return false;
            }
            unsafe {
                let _ = InvalidateRect(Some(host.window), None, false);
            }
            true
        })
    }
    pub fn native_render(&self) -> bool {
        let Some(host) = self.native.as_ref().filter(|h| h.active()) else {
            return false;
        };
        if !self.native_eligible() {
            return false;
        }
        let ok = SURFACES.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(s) = guard.get_mut(&(host.window.0 as isize)) else {
                return false;
            };
            if !s.layout.matches(
                &self.tabs,
                self.active,
                self.window.inner_size(),
                self.margins()[1],
                self.window.scale_factor(),
            ) {
                return false;
            }
            if !s
                .tabs
                .iter()
                .zip(&self.tabs)
                .all(|(face, t)| face.matches(t))
            {
                let faces: Vec<_> = self.tabs.iter().map(TabFace::from).collect();
                // Track changes and notification counters are common. Keep
                // the rasterized tools, artwork and tab icons for text edits.
                if s.canvas.update_titles(&s.layout, &s.tabs, &faces) {
                    s.tabs = faces;
                    unsafe {
                        let _ = InvalidateRect(
                            Some(host.window),
                            Some(&RECT {
                                left: 0,
                                top: s.layout.strip[1],
                                right: s.layout.strip[2],
                                bottom: s.layout.strip[3],
                            }),
                            false,
                        );
                    }
                    return true;
                }
                let Some(canvas) = Canvas::draw(&s.layout, &faces, &self.icons.read().unwrap())
                else {
                    return false;
                };
                s.canvas = canvas;
                s.tabs = faces;
                unsafe {
                    let _ = InvalidateRect(Some(host.window), None, false);
                }
            }
            true
        });
        ok
    }
}
struct Canvas {
    pixels: sk::Pixmap,
    labels: Vec<Label>,
    titles: Vec<Option<usize>>,
    tab_starts: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::platform::windows::EventLoopBuilderExtWindows;
    #[test]
    fn native_art_has_distinct_tab_controls_and_all_engine_badges() {
        assert_eq!(path("x"), "M5 5l14 14M5 19 19 5");
        assert_ne!(path("x"), path("max"));
        for id in ["pause", "play", "gear", "globe", "spin", "incognito"] {
            assert!(!path(id).is_empty(), "{id}");
        }
        for name in [
            "DuckDuckGo",
            "Google",
            "Bing",
            "Brave",
            "Wikipedia",
            "Startpage",
        ] {
            let raw = engine_pixels(name).unwrap();
            assert_eq!(raw.len(), 28 * 28 * 4);
            assert!(
                raw.chunks_exact(4)
                    .any(|c| c[3] > 128 && c[..3] != [255; 3]),
                "{name}"
            );
        }
        assert!(engine_pixels("unknown").is_none());
    }
    #[test]
    fn native_header_suspends_and_resumes_controls() -> Result<()> {
        let mut events = EventLoopBuilder::<Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        let parent = WindowBuilder::new()
            .with_inner_size(LogicalSize::new(1200., 760.))
            .with_visible(false)
            .build(&events)?;
        let host = Host::new(HWND(parent.hwnd() as _)).ok_or("native window")?;
        let temp = tempfile::tempdir()?;
        let mut ctx = WebContext::new(Some(temp.path().join("Test")));
        let proxy = events.create_proxy();
        let input = proxy.clone();
        let dim = parent.inner_size();
        let ui=WebViewBuilder::new_with_web_context(&mut ctx)
            .with_bounds(rect(0,0,dim.width,dim.height))
            .with_initialization_script("window.nautNative=true;window.addEventListener('error',e=>window.ipc.postMessage(JSON.stringify(['error',String(e.message)])))")
            .with_ipc_handler(move|req|{
                if let Ok((op,arg))=serde_json::from_str::<(String,String)>(req.body()){send(&input,&op,&arg)}
            }).with_html(ui_html()).build_as_child(&parent)?;
        let mut tabs = vec![Tab::new(1), Tab::new(2)];
        tabs[0].url = "https://music.youtube.com/".into();
        tabs[0].title = "YouTube Music".into();
        tabs[0].playing = true;
        tabs[1].url = "https://www.youtube.com/".into();
        tabs[1].title = "YouTube".into();
        let prefs = Settings {
            theme: "Custom".into(),
            base_colour: "#121212".into(),
            accent_colour: "#121212".into(),
            motion: false,
            ..Settings::default()
        };
        let state = json!({"prefs":prefs,"bar":true,"active":1,"tabs":tabs,"panel":"","revision":0,"muted":false,"counts":[1,0,0],"preview":[0,0,0],"status":"","stream":true,"ubo":true,"warning":""});
        let mut finished = false;
        let mut sleeping = false;
        let mut picker_point = None;
        let mut tab_points = None;
        let mut tab_actions = Vec::new();
        let end = Instant::now() + Duration::from_secs(10);
        events.run_return(|event,_,flow|{
            *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(40));
            if Instant::now()>=end{*flow=ControlFlow::Exit;return}
            if !sleeping&&host.active()&&is_suspended(&ui){
                sleeping=true;
                // Click the search logo on the native bar before any Settings visit.
                let pt = picker_point.expect("engine coordinates");
                let (body, close) = tab_points.expect("tab coordinates");
                unsafe {
                    // A release over the X or engine badge is not a press there.
                    for end in [close, pt] {
                        let _ = SendMessageW(host.window, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(body));
                        let _ = SendMessageW(host.window, WM_LBUTTONUP, None, Some(end));
                    }
                    for end in [body, close] {
                        let _ = SendMessageW(host.window, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(end));
                        let _ = SendMessageW(host.window, WM_LBUTTONUP, None, Some(end));
                    }
                    let _ = SendMessageW(host.window, WM_MBUTTONUP, None, Some(body));
                    let _ = SendMessageW(host.window, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(pt));
                    let _ = SendMessageW(host.window, WM_LBUTTONUP, None, Some(pt));
                }
            }
            let event = match event {
                Event::UserEvent(Msg::InWindow(id, msg)) if id == parent.id() => Event::UserEvent(*msg),
                event => event,
            };
            if let Event::UserEvent(Msg::Command(op,arg))=event{
                match op.as_str(){
                    "ready"=>ui.evaluate_script(&format!("update({state});catalog([[['Music'],['Videos']],[],[0,1],null]);window.planNative()")).unwrap(),
                    "nativePlan" if !sleeping=>{
                        let mut layout=serde_json::from_str::<Layout>(&arg).expect("layout");
                        assert!(layout.matches(&tabs,1,dim,(HEADER_HEIGHT*parent.scale_factor()).round() as i32,parent.scale_factor()));
                        assert!(layout.tools.len()>10);
                        assert_eq!(layout.top,0x131316);
                        assert_eq!(layout.bar,0x050506);
                        let rest = layout.tab_rest;
                        assert!(layout.bar < layout.top && layout.top < rest);
                        let engine=layout.tools.iter().find_map(|b|b.engine.as_ref()).expect("engine badge");
                        assert_eq!(engine.name,"DuckDuckGo");
                        assert!(engine.badge[0]<engine.image[0]&&engine.image[2]<engine.badge[2]);
                        let [left, top, right, bottom] = engine.image;
                        picker_point = Some(LPARAM((((top+bottom)/2)<<16 | ((left+right)/2)) as isize));
                        let [left, top, right, bottom] = layout.tabs[1].r;
                        let point = |x| LPARAM((((top+bottom)/2)<<16 | x) as isize);
                        tab_points = Some((point(left + layout.px(14.)), point(right - layout.px(12.))));
                        assert!(layout.tools.iter().any(|t|t.text=="Music"&&t.fits));
                        let faces:Vec<_>=tabs.iter().map(TabFace::from).collect();
                        let mut canvas=Canvas::draw(&layout,&faces,&icons::Icons::default()).unwrap();
                        assert!(canvas.labels.len()>=5);
                        assert!(layout.same_toolbar(&tabs,0,false,false,false));
                        assert!(!layout.same_toolbar(&tabs,0,true,false,false));
                        assert!(!layout.same_toolbar(&tabs,0,false,true,false));
                        assert!(!layout.same_toolbar(&tabs,0,false,false,true));
                        for next in [0,1] {
                            let previous=layout.active;
                            layout.active=next;
                            assert!(canvas.select(&layout,&faces,previous,&icons::Icons::default()));
                            let full=Canvas::draw(&layout,&faces,&icons::Icons::default()).unwrap();
                            // The Windows DIB is already converted to BGRA.
                            let colour = |x: i32, y: i32| {
                                let px = canvas.pixels.pixel(x as u32, y as u32).unwrap();
                                u32::from_be_bytes([0, px.blue(), px.green(), px.red()])
                            };
                            for (i, top, bottom) in [(next, layout.bar, layout.bar), (previous, rest, layout.top)] {
                                let [x,y,_,b] = layout.tabs[i].r;
                                let x = x + layout.px(15.);
                                assert_eq!(colour(x, y + layout.px(2.)), top);
                                assert_eq!(colour(x, b - 1), bottom);
                            }
                            assert_eq!(canvas.labels,full.labels);
                            assert_eq!(canvas.titles,full.titles);
                            assert!(canvas.pixels.data()==full.pixels.data(),"tab switch changed a pixel versus full repaint");
                        }
                        let mut updated=faces.clone();
                        updated[0].title="Second track".into();
                        assert!(canvas.update_titles(&layout,&faces,&updated));
                        assert_eq!(canvas.labels[canvas.titles[0].unwrap()].2,"Second track");
                        assert!(canvas.update_titles(&layout,&updated,&faces));
                        updated[0].playing=false;
                        assert!(!canvas.update_titles(&layout,&faces,&updated));
                        assert!(host.present(layout,faces,canvas,tearoff::Replies(proxy.clone(),Some(parent.id()))));
                        ui.set_visible(false).unwrap();
                        assert!(sleep_silent(&ui));
                    }
                    "close" | "select" => tab_actions.push((op, arg)),
                    "nativeTool"=>{
                        assert_eq!(tab_actions, [("select".into(), "2".into()), ("close".into(), "2".into()), ("close".into(), "2".into())]);
                        let (ticket,index,kind):(u64,usize,String)=serde_json::from_str(&arg).unwrap();
                        assert_eq!(kind,"left");
                        host.hide();
                        wake(&ui);
                        ui.set_visible(true).unwrap();
                        ui.evaluate_script(&format!(r#"
                            window.nativeButton({ticket},{index},'left');
                            if(settingsBuilt||all('.engineMenu button').length!==6)throw Error('native picker');
                            $('.engineMenu [aria-current]').click();
                            addressFocus();
                            send('resumed',String(!$('.engineMenu')&&document.activeElement===$('#url')&&$('#url').selectionEnd===$('#url').value.length));
                        "#)).unwrap();
                    }
                    "error"=>panic!("controls: {arg}"),
                    "resumed"=>{assert_eq!(arg,"true");finished=true;*flow=ControlFlow::Exit;}
                    _=>{}
                }
            }
        });
        assert!(
            sleeping && finished,
            "suspended {sleeping}, resumed {finished}"
        );
        Ok(())
    }
}
impl Canvas {
    fn update_titles(&mut self, layout: &Layout, old: &[TabFace], next: &[TabFace]) -> bool {
        if old.len() != next.len()
            || self.titles.len() != next.len()
            || old.iter().zip(next).any(|(a, b)| {
                a.id != b.id
                    || a.private != b.private
                    || a.loading != b.loading
                    || a.playing != b.playing
                    || a.media != b.media
                    || a.unloaded != b.unloaded
            })
        {
            return false;
        }
        for (i, (a, b)) in old.iter().zip(next).enumerate() {
            if a.title != b.title
                && let Some(idx) = self.titles[i]
            {
                let title = if b.title.is_empty() {
                    &layout.tabs[i].url
                } else {
                    &b.title
                };
                self.labels[idx].2.clone_from(title);
            }
        }
        true
    }
    fn paint_tab(
        p: &mut sk::Pixmap,
        text: &mut Vec<Label>,
        title_index: &mut Option<usize>,
        l: &Layout,
        i: usize,
        tab: &TabFace,
        icons: &icons::Icons,
    ) {
        let slot = &l.tabs[i];
        let selected = i == l.active;
        let [x, y, r, b] = slot.r;
        let cy = (y + b) / 2;
        let mut fg = if selected { l.ink } else { l.sub };
        if tab.unloaded {
            fg = mix(l.top, fg, 60);
        }
        let fill = if selected { l.bar } else { l.tab_rest };
        if selected {
            rect_fill(p, slot.r, fill, l.px(10.), true);
        } else {
            rect_fill(p, [x, y, r, b - l.px(3.)], fill, l.px(7.), false);
        }
        let square = |cx: i32, size: f64| {
            let n = l.px(size);
            [cx - n / 2, cy - n / 2, cx - n / 2 + n, cy - n / 2 + n]
        };
        let icon = square(x + l.px(19.), 16.);
        if tab.private || tab.loading || slot.url == SETTINGS_URL {
            let name = if tab.private {
                "incognito"
            } else if tab.loading {
                "spin"
            } else {
                "gear"
            };
            glyph(p, icon, path(name), fg, false)
        } else if slot.url.is_empty() {
            if let Ok(tree) =
                usvg::Tree::from_str(include_str!("naut.svg"), &usvg::Options::default())
            {
                let tr = sk::Transform::from_scale(
                    (icon[2] - icon[0]) as f32 / 24.,
                    (icon[3] - icon[1]) as f32 / 24.,
                )
                .post_translate(icon[0] as f32, icon[1] as f32);
                resvg::render(&tree, tr, &mut p.as_mut());
            }
        } else if let Some(site) = icons::origin(&slot.url)
            && !favicon(p, icon, &site, icons)
        {
            fallback_icon(p, icon, &site, l, text);
        }
        let cx = r - l.px(18.5);
        glyph(p, square(cx, 14.), path("x"), fg, false);
        let media = r - l.px(46.);
        if tab.media {
            if tab.playing {
                rect_fill(
                    p,
                    square(media, 22.),
                    mix(fill, l.accent, 13),
                    l.px(6.),
                    false,
                );
            }
            glyph(
                p,
                square(media, 12.),
                path(if tab.playing { "pause" } else { "play" }),
                if tab.playing { l.accent } else { l.sub },
                true,
            );
        }
        let title = if !tab.title.is_empty() {
            &tab.title
        } else if !slot.url.is_empty() {
            &slot.url
        } else if tab.private {
            "Incognito"
        } else {
            "New tab"
        };
        let end = r - l.px(if tab.media { 64. } else { 37. });
        if end > x + l.px(34.) {
            *title_index = Some(text.len());
            text.push(Label(
                [x + l.px(34.), y, end, b],
                fg,
                title.to_owned(),
                l.px(13.),
                false,
            ))
        }
    }
    // Repaint just the two selected-state changes. Keep the toolbar artwork,
    // bookmark icons, and all other tabs in the existing Windows DIB.
    fn select(
        &mut self,
        l: &Layout,
        tabs: &[TabFace],
        previous: usize,
        icons: &icons::Icons,
    ) -> bool {
        if previous == l.active {
            return true;
        }
        let width = self.pixels.width() as usize;
        for i in [previous, l.active] {
            let [x, y, r, b] = l.tabs[i].r;
            if x < 0
                || y < 0
                || r > width as i32
                || b > self.pixels.height() as i32
                || x < l.strip[0]
                || r > l.strip[2]
                || y < l.strip[1]
                || b > l.strip[3]
                || r - x < l.px(70.)
                || b - y < l.px(24.)
            {
                return false;
            }
            let mut text = Vec::with_capacity(2);
            let mut title = None;
            rect_fill(&mut self.pixels, l.tabs[i].r, l.top, 0, false);
            Self::paint_tab(
                &mut self.pixels,
                &mut text,
                &mut title,
                l,
                i,
                &tabs[i],
                icons,
            );
            let range = self.tab_starts[i]..self.tab_starts[i + 1];
            if text.len() != range.len() {
                return false;
            }
            self.titles[i] = title.map(|n| n + range.start);
            for (old, new) in self.labels[range].iter_mut().zip(text) {
                *old = new
            }
            let data = self.pixels.data_mut();
            for row in y as usize..b as usize {
                let offset = row * width;
                for rgba in
                    data[(offset + x as usize) * 4..(offset + r as usize) * 4].chunks_exact_mut(4)
                {
                    rgba.swap(0, 2);
                }
            }
        }
        self.labels[0].2.clone_from(&l.tabs[l.active].url);
        true
    }
    fn draw(layout: &Layout, tabs: &[TabFace], icons: &icons::Icons) -> Option<Self> {
        let l = layout;
        let mut titles = vec![None; tabs.len()];
        let mut p = sk::Pixmap::new(l.header[2] as u32, l.header[3] as u32)?;
        let mut text = Vec::new();
        p.fill(rgb(l.bar));
        rect_fill(&mut p, l.strip, l.top, 0, false);
        let [left, top, right, bottom] = l.field;
        let radius = l.px(l.box_radius);
        rect_fill(&mut p, l.field, l.box_edge, radius, false);
        rect_fill(
            &mut p,
            [left + 1, top + 1, right - 1, bottom - 1],
            l.box_,
            radius - 1,
            false,
        );
        rect_fill(
            &mut p,
            [0, l.header[3] - 1, l.header[2], l.header[3]],
            l.bottom_edge,
            0,
            false,
        );
        text.push(Label(
            l.address,
            l.url_color,
            l.tabs[l.active].url.clone(),
            l.px(13.),
            false,
        ));
        for tool in &l.tools {
            if let Some(engine) = &tool.engine {
                let bytes = engine_pixels(&engine.name)?;
                rect_fill(&mut p, engine.badge, 0xffffff, l.px(5.), false);
                if !draw_image(&mut p, engine.image, 28, 28, bytes) {
                    return None;
                }
            }
            if let Some(g) = &tool.glyph {
                let back = if g.r[1] < l.strip[3] { l.top } else { l.bar };
                let color = if tool.disabled {
                    mix(back, g.color, 32)
                } else {
                    g.color
                };
                if tool.engine.is_some() {
                    // The controls view rotates its chevron with CSS.
                    glyph(&mut p, g.r, "M5 9l7 7 7-7", mix(l.box_, color, 72), false)
                } else if !g.site.is_empty() {
                    if !favicon(&mut p, g.r, &g.site, icons) {
                        fallback_icon(&mut p, g.r, &g.site, l, &mut text)
                    }
                } else {
                    glyph(&mut p, g.r, &g.path, color, g.fill)
                }
            }
            if !tool.text.is_empty() {
                text.push(Label(
                    tool.label,
                    tool.color,
                    tool.text.clone(),
                    l.px(tool.font),
                    tool.fits,
                ))
            }
        }
        let mut tab_starts = Vec::with_capacity(tabs.len() + 1);
        for (i, tab) in tabs.iter().enumerate() {
            tab_starts.push(text.len());
            Self::paint_tab(&mut p, &mut text, &mut titles[i], l, i, tab, icons);
        }
        tab_starts.push(text.len());
        // Windows top-down 32-bit DIBs store BGRX.
        for rgba in p.data_mut().chunks_exact_mut(4) {
            rgba.swap(0, 2);
        }
        Some(Self {
            pixels: p,
            labels: text,
            titles,
            tab_starts,
        })
    }
    fn paint(&self, dc: HDC) {
        let w = self.pixels.width() as i32;
        let h = self.pixels.height() as i32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mem = CreateCompatibleDC(Some(dc));
            if mem.is_invalid() {
                return;
            }
            let bmp = CreateCompatibleBitmap(dc, w, h);
            if bmp.is_invalid() {
                let _ = DeleteDC(mem);
                return;
            }
            let prev = SelectObject(mem, bmp.into());
            StretchDIBits(
                mem,
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                Some(self.pixels.data().as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            SetBkMode(mem, TRANSPARENT);
            let mut fonts = std::collections::HashMap::new();
            for Label([l, t, r, b], color, s, px, fits) in &self.labels {
                let font = *fonts.entry(px.abs()).or_insert_with(|| {
                    CreateFontW(
                        -px.abs(),
                        0,
                        0,
                        0,
                        400,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        0,
                        windows::core::w!("Segoe UI"),
                    )
                });
                let old = SelectObject(mem, font.into());
                let c = *color;
                SetTextColor(mem, COLORREF(((c & 255) << 16) | (c & 0xff00) | (c >> 16)));
                let mut area = RECT {
                    left: *l,
                    top: *t,
                    right: *r,
                    bottom: *b,
                };
                let mut data: Vec<_> = s.encode_utf16().take(4096).collect();
                let align = if *px < 0 { DT_CENTER } else { DT_LEFT };
                // WebView2 uses fractional advances. Windows GDI rounds them,
                // causing even two-letter bookmark names to gain an ellipsis.
                // Fit the run to the measured label without changing its hit box.
                let mut size = windows::Win32::Foundation::SIZE::default();
                let mut saved = 0;
                if *fits
                    && r > l
                    && GetTextExtentPoint32W(mem, &data, &mut size).as_bool()
                    && size.cx > r - l
                {
                    let scale = (r - l) as f32 / size.cx as f32;
                    let xf = XFORM {
                        eM11: scale,
                        eM22: 1.,
                        eDx: *l as f32 * (1. - scale),
                        ..Default::default()
                    };
                    saved = SaveDC(mem);
                    if saved != 0
                        && SetGraphicsMode(mem, GM_ADVANCED) != 0
                        && SetWorldTransform(mem, &xf).as_bool()
                    {
                        area.right = *l + size.cx;
                    }
                }
                let overflow = if *fits {
                    DRAW_TEXT_FORMAT(0)
                } else {
                    DT_END_ELLIPSIS
                };
                DrawTextW(
                    mem,
                    &mut data,
                    &mut area,
                    DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | overflow | align,
                );
                if saved != 0 {
                    let _ = RestoreDC(mem, saved);
                }
                SelectObject(mem, old);
            }
            for f in fonts.values() {
                let _ = DeleteObject((*f).into());
            }
            let _ = BitBlt(dc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, prev);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
    }
}
