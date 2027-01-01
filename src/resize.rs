//! Windows runs a nested message loop during an edge drag. Resize the two
//! WebView hosts on WM_SIZE even when the outer Tao event loop is waiting.
use super::*;
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, RECT, WPARAM},
    UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};
pub const LOCK_HOTKEY_ID: i32 = 0x4E54;
pub fn maximized(frame: HWND) -> bool {
    unsafe { IsZoomed(frame) }.as_bool()
}

// Windows takes two signed screen coordinates packed into LPARAM. Tao 0.38
// passes a pointer instead and can leave its drag flag set when Windows
// declines the move. Let the frame own each gesture independently.
fn drag_message(edge: Option<&str>, x: i32, y: i32) -> Option<(WPARAM, LPARAM)> {
    let hit = match edge {
        None => HTCAPTION,
        Some("n") => HTTOP,
        Some("s") => HTBOTTOM,
        Some("e") => HTRIGHT,
        Some("w") => HTLEFT,
        Some("nw") => HTTOPLEFT,
        Some("ne") => HTTOPRIGHT,
        Some("sw") => HTBOTTOMLEFT,
        Some("se") => HTBOTTOMRIGHT,
        _ => return None,
    };
    let coords = u32::from(x as u16) | (u32::from(y as u16) << 16);
    Some((WPARAM(hit as usize), LPARAM(coords as isize)))
}

pub fn begin_frame_drag(frame: HWND, edge: Option<&str>, origin: Option<[i32; 2]>) -> Result<()> {
    if edge.is_some() && maximized(frame) {
        return Ok(());
    }
    unsafe {
        let mut point = windows::Win32::Foundation::POINT::default();
        if let Some([x, y]) = origin {
            // Both bars start at the client origin. Keep the press point
            // stable even if the cursor moved while the command was queued.
            point.x = x;
            point.y = y;
            windows::Win32::Graphics::Gdi::ClientToScreen(frame, &mut point).ok()?;
        } else {
            GetCursorPos(&mut point)?;
        }
        if let Some((hit, coords)) = drag_message(edge, point.x, point.y) {
            // Post after releasing the child. The native move loop must run
            // outside the browser's event handler so it can process resizes.
            let _ = ReleaseCapture();
            PostMessageW(Some(frame), WM_NCLBUTTONDOWN, hit, coords)?;
        }
    }
    Ok(())
}

#[test]
fn frame_drag_uses_signed_screen_coordinates_and_native_edges() {
    for (x, y) in [(0, 0), (3100, 500), (-1870, 20), (420, -900), (-1440, -300)] {
        let (hit, coords) = drag_message(None, x, y).unwrap();
        assert_eq!(hit.0, HTCAPTION as usize);
        assert_eq!((coords.0 as i16 as i32, (coords.0 >> 16) as i16 as i32), (x, y));
    }
    for (edge, hit) in [
        ("n", HTTOP), ("s", HTBOTTOM), ("w", HTLEFT), ("e", HTRIGHT),
        ("nw", HTTOPLEFT), ("ne", HTTOPRIGHT), ("sw", HTBOTTOMLEFT), ("se", HTBOTTOMRIGHT),
    ] {
        assert_eq!(drag_message(Some(edge), 0, 0).unwrap().0.0, hit as usize);
    }
    assert!(drag_message(Some(""), 0, 0).is_none());
}

// Tao retains its own window flags during some transitions. Base the caption
// button on the real HWND, and distinguish unzooming from unminimizing.
pub fn toggle_maximize(frame: HWND) -> bool {
    let show = if unsafe { IsIconic(frame) }.as_bool() {
        SW_RESTORE
    } else if maximized(frame) {
        SW_SHOWNORMAL
    } else {
        SW_MAXIMIZE
    };
    unsafe { ShowWindowAsync(frame, show) }.as_bool()
}

thread_local! {static HOTKEY_PROXY:RefCell<Option<Proxy>>=const {RefCell::new(None)};}
pub fn set_lock_hotkey(hwnd: HWND, on: bool) {
    unsafe {
        if on {
            let _ = RegisterHotKey(
                Some(hwnd),
                LOCK_HOTKEY_ID,
                MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                VK_L.0 as u32,
            );
        } else {
            let _ = UnregisterHotKey(Some(hwnd), LOCK_HOTKEY_ID);
        }
    }
}

#[derive(Clone)]
struct Host(HWND, ICoreWebView2Controller);
impl Host {
    fn new(view: &WebView) -> Self {
        Self(view.hwnd(), view.controller())
    }
    fn fit_z(&self, parent: HWND, after: Option<HWND>, w: i32, h: i32, x: i32, y: i32) -> bool {
        unsafe {
            if GetParent(self.0).ok() != Some(parent) {
                return false;
            }
            let flags = if after.is_some() {
                SWP_NOACTIVATE
            } else {
                SWP_NOZORDER | SWP_NOACTIVATE
            };
            let positioned = SetWindowPos(self.0, after, x, y, w, h, flags).is_ok();
            self.1
                .SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                })
                .is_ok()
                && positioned
        }
    }
    fn fit(&self, parent: HWND, w: i32, h: i32, x: i32, y: i32) -> bool {
        self.fit_z(parent, None, w, h, x, y)
    }
}
#[derive(Clone)]
pub struct DockTrack {
    host: Host,
    anchor: [f64; 2],
    width: f64,
    ratio: f64,
    scale: f64,
}
pub fn dock_track(
    view: &WebView,
    anchor: [f64; 2],
    width: f64,
    ratio: f64,
    scale: f64,
) -> DockTrack {
    DockTrack {
        host: Host::new(view),
        anchor,
        width,
        ratio,
        scale,
    }
}
pub fn dock_bounds(content: [i32; 4], scale: f64) -> RECT {
    let pad = (10.8 * scale).round() as i32;
    let left = content[0] + pad;
    let top = content[1] + pad;
    let right = (content[0] + content[2] - pad).max(left + 1);
    let bottom = (content[1] + content[3] - pad).max(top + 1);
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
pub fn dock_rect(
    content: [i32; 4],
    scale: f64,
    anchor: [f64; 2],
    width: f64,
    ratio: f64,
) -> [i32; 4] {
    let b = dock_bounds(content, scale);
    let avail_w = (b.right - b.left).max(1) as f64;
    let avail_h = (b.bottom - b.top).max(1) as f64;
    let max_w = (avail_w * 0.72)
        .min(760. * scale)
        .min((avail_h * 0.72).min(540. * scale) * ratio)
        .min(avail_w)
        .min(avail_h * ratio);
    let min_w = (220. * scale).max(126. * scale * ratio).min(max_w);
    let target_w = (width * scale).clamp(min_w, max_w.max(1.));
    let w = target_w.round().max(1.) as i32;
    let h = (target_w / ratio).round().max(1.) as i32;
    let slack_x = ((b.right - b.left) - w).max(0);
    let slack_y = ((b.bottom - b.top) - h).max(0);
    let x = b.left + (slack_x as f64 * anchor[0].clamp(0., 1.)).round() as i32;
    let y = b.top + (slack_y as f64 * anchor[1].clamp(0., 1.)).round() as i32;
    [x, y, w, h]
}
pub fn set_z_order(hwnd: HWND, after: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
pub fn fit_top(view: &WebView, parent: HWND, r: [i32; 4]) {
    Host::new(view).fit_z(parent, Some(HWND_TOP), r[2], r[3], r[0], r[1]);
}
pub fn move_top(view: &WebView, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            view.hwnd(),
            Some(HWND_TOP),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
pub fn apply_round_region(
    hwnd: HWND,
    w: i32,
    h: i32,
    scale: f64,
    holes: &[[i32; 4]],
    pos: [i32; 2],
) {
    use windows::Win32::Graphics::Gdi::*;
    if w <= 0 || h <= 0 {
        return;
    }
    let diam = (24. * scale).round().max(2.) as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, diam, diam);
        if region.is_invalid() {
            return;
        }
        for [left, top, right, bottom] in holes.iter().take(40) {
            let hole = CreateRectRgn(left - pos[0], top - pos[1], right - pos[0], bottom - pos[1]);
            if hole.is_invalid() {
                continue;
            }
            let _ = CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}
#[derive(Clone, Copy)]
pub enum PanelPlacement {
    Right(i32),
    Bottom { preferred: i32, border: i32 },
}

pub fn bottom_panel_height(window_height: i32, top: i32, border: i32, preferred: i32) -> i32 {
    preferred.min(((window_height - top - border) / 2).max(1))
}

pub fn panel_rect(
    width: i32,
    height: i32,
    margins: [i32; 4],
    placement: PanelPlacement,
) -> [i32; 4] {
    let [left, top, right, bottom] = margins;
    match placement {
        PanelPlacement::Right(w) => [
            (width - right).max(0),
            top,
            w.max(1),
            (height - top - bottom).max(1),
        ],
        PanelPlacement::Bottom { border, .. } => [
            left,
            (height - bottom).max(0),
            (width - left - right).max(1),
            (bottom - border).max(1),
        ],
    }
}

#[derive(Clone)]
struct Layout {
    frame: HWND,
    fitted: Option<PhysicalSize<u32>>,
    ui: Host,
    page: Option<Host>,
    extension: Option<(Host, PanelPlacement)>,
    dock: Option<DockTrack>,
    margins: [i32; 4],
}
thread_local! {static LIVE:RefCell<Vec<Layout>>=const {RefCell::new(Vec::new())};}
pub fn track(
    frame: HWND,
    ui: &WebView,
    page: Option<&WebView>,
    dock: Option<DockTrack>,
    margins: [i32; 4],
    extension: Option<(&WebView, PanelPlacement)>,
) {
    let layout = Layout {
        frame,
        fitted: None,
        ui: Host::new(ui),
        page: page.map(Host::new),
        extension: extension.map(|(v, w)| (Host::new(v), w)),
        dock,
        margins,
    };
    LIVE.with(|cell| {
        let mut frames = cell.borrow_mut();
        if let Some(old) = frames.iter_mut().find(|f| f.frame == frame) {
            *old = layout;
        } else {
            frames.push(layout);
        }
    });
}
pub fn current(frame: HWND, dim: PhysicalSize<u32>) -> bool {
    LIVE.with(|cell| {
        cell.borrow()
            .iter()
            .any(|f| f.frame == frame && f.fitted == Some(dim))
    })
}
pub fn invalidate(frame: HWND) {
    LIVE.with(|cell| {
        if let Some(layout) = cell.borrow_mut().iter_mut().find(|f| f.frame == frame) {
            layout.fitted = None;
        }
    });
}

// A child HWND and its WebView2 controller have distinct bounds. A queued
// older size can land after WM_SIZE, especially during restore and DPI changes.
// Inspect both once after the transition. Never touch a detached player.
pub fn reconcile(frame: HWND, page: &WebView, expected: Rect) -> bool {
    if unsafe { GetParent(page.hwnd()) }.ok() != Some(frame) {
        return false;
    }
    let size = expected.size.to_physical::<i32>(1.);
    let pos = expected.position.to_physical::<i32>(1.);
    let host_ok = page.bounds().is_ok_and(|b| {
        b.size.to_physical::<i32>(1.) == size && b.position.to_physical::<i32>(1.) == pos
    });
    let ctrl = page.controller();
    let mut bounds = RECT::default();
    let viewport_ok = unsafe { ctrl.Bounds(&mut bounds) }.is_ok()
        && bounds
            == RECT {
                left: 0,
                top: 0,
                right: size.width,
                bottom: size.height,
            };
    if (!host_ok || !viewport_ok)
        && !Host::new(page).fit(frame, size.width, size.height, pos.x, pos.y)
    {
        invalidate(frame);
        if unsafe { GetParent(page.hwnd()) }.ok() == Some(frame) {
            let _ = page.set_bounds(expected);
        }
    }
    unsafe {
        let _ = ctrl.NotifyParentWindowPositionChanged();
    }
    !host_ok || !viewport_ok
}
pub fn install(frame: HWND, proxy: Option<Proxy>) {
    HOTKEY_PROXY.with(|cell| cell.replace(proxy));
    unsafe {
        let _ = SetWindowSubclass(frame, Some(on_size), 1, 0);
        let _ = SetWindowPos(
            frame,
            None,
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}
pub fn detach(frame: HWND) {
    set_lock_hotkey(frame, false);
    unsafe {
        let _ = RemoveWindowSubclass(frame, Some(on_size), 1);
    }
    LIVE.with(|cell| {
        let mut frames = cell.borrow_mut();
        frames.retain(|f| f.frame != frame);
        if frames.is_empty() {
            HOTKEY_PROXY.with(|p| p.take());
        }
    });
}
unsafe extern "system" fn on_size(
    frame: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_HOTKEY && w.0 == LOCK_HOTKEY_ID as usize {
        HOTKEY_PROXY.with(|cell| {
            if let Some(proxy) = cell.borrow().as_ref() {
                send(proxy, "lockPlayer", "");
            }
        });
        return LRESULT(0);
    }
    // Tao adds a light top inset on Windows 11. Preserve its invisible
    // side resize zones and maximized work area, but paint through the top.
    if msg == WM_NCCALCSIZE && l.0 != 0 && !unsafe { IsZoomed(frame) }.as_bool() {
        let rect = l.0 as *mut RECT;
        let top = unsafe { (*rect).top };
        let result = unsafe { DefSubclassProc(frame, msg, w, l) };
        unsafe {
            (*rect).top = top;
        }
        return result;
    }
    if msg == WM_SIZE && w.0 == SIZE_MINIMIZED as usize {
        invalidate(frame);
    } else if msg == WM_SIZE {
        let width = (l.0 & 65535) as i32;
        let height = ((l.0 >> 16) & 65535) as i32;
        if let Some(layout) =
            LIVE.with(|cell| cell.borrow().iter().find(|f| f.frame == frame).cloned())
            && width > 0
            && height > 0
        {
            let mut ok = layout.ui.fit(frame, width, height, 0, 0);
            let [left, top, right, mut bottom] = layout.margins;
            if let Some((_, PanelPlacement::Bottom { preferred, border })) = &layout.extension {
                bottom = *border + bottom_panel_height(height, top, *border, *preferred);
            }
            let pw = (width - left - right).max(1);
            let ph = (height - top - bottom).max(1);
            if let Some(page) = &layout.page {
                ok &= page.fit(frame, pw, ph, left, top);
            }
            if let Some((view, placement)) = layout.extension {
                let [x, y, w, h] = panel_rect(width, height, [left, top, right, bottom], placement);
                ok &= view.fit(frame, w, h, x, y);
            }
            if let Some(dock) = layout.dock {
                let r = dock_rect(
                    [left, top, pw, ph],
                    dock.scale,
                    dock.anchor,
                    dock.width,
                    dock.ratio,
                );
                ok &= dock
                    .host
                    .fit_z(frame, Some(HWND_TOP), r[2], r[3], r[0], r[1]);
                apply_round_region(dock.host.0, r[2], r[3], dock.scale, &[], [r[0], r[1]]);
            }
            LIVE.with(|cell| {
                if let Some(active) = cell.borrow_mut().iter_mut().find(|f| f.frame == frame) {
                    let same_page =
                        active.page.as_ref().map(|p| p.0) == layout.page.as_ref().map(|p| p.0);
                    active.fitted = (ok && same_page && active.margins == layout.margins)
                        .then_some(PhysicalSize::new(width as u32, height as u32));
                }
            });
        }
    }
    unsafe { DefSubclassProc(frame, msg, w, l) }
}

// The floating player has no non-client frame. Constrain the proposed rectangle
// during the native resize loop so the dragged corner never jumps on mouse-up.
fn constrain(r: &mut RECT, edge: u32, ratio: f64, scale: f64) {
    let width = (r.right - r.left).max(1);
    let height = (r.bottom - r.top).max(1);
    let by_height = matches!(edge, WMSZ_TOP | WMSZ_BOTTOM);
    let w = if by_height {
        (height as f64 * ratio).round() as i32
    } else {
        width
    };
    let w = w
        .max((220. * scale).ceil() as i32)
        .max((126. * scale * ratio).ceil() as i32);
    let h = (w as f64 / ratio).round() as i32;
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        r.left = r.right - w;
    } else {
        r.right = r.left + w;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        r.top = r.bottom - h;
    } else {
        r.bottom = r.top + h;
    }
}

pub fn constrain_in_bounds(r: &mut RECT, edge: u32, ratio: f64, scale: f64, bounds: RECT) {
    let avail_w = (bounds.right - bounds.left).max(1) as f64;
    let avail_h = (bounds.bottom - bounds.top).max(1) as f64;
    let max_w = (avail_w * 0.72)
        .min(760. * scale)
        .min((avail_h * 0.72).min(540. * scale) * ratio)
        .min(avail_w)
        .min(avail_h * ratio);
    let min_w = (220. * scale).max(126. * scale * ratio).min(max_w);
    let anchor_left = matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT);
    let anchor_top = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT);
    let max_edge_w = if anchor_left {
        (r.right - bounds.left).max(1)
    } else {
        (bounds.right - r.left).max(1)
    } as f64;
    let max_edge_h = if anchor_top {
        (r.bottom - bounds.top).max(1)
    } else {
        (bounds.bottom - r.top).max(1)
    } as f64;
    let cap_w = max_w.min(max_edge_w).min(max_edge_h * ratio);
    let width = (r.right - r.left).max(1) as f64;
    let height = (r.bottom - r.top).max(1) as f64;
    let raw_w = if matches!(edge, WMSZ_TOP | WMSZ_BOTTOM) {
        height * ratio
    } else {
        width
    };
    let w = raw_w.clamp(min_w.min(cap_w), cap_w.max(1.)).round().max(1.) as i32;
    let h = (w as f64 / ratio).round().max(1.) as i32;
    if anchor_left {
        r.left = r.right - w;
    } else {
        r.right = r.left + w;
    }
    if anchor_top {
        r.top = r.bottom - h;
    } else {
        r.bottom = r.top + h;
    }
    if r.right > bounds.right {
        let d = r.right - bounds.right;
        r.left -= d;
        r.right -= d;
    }
    if r.left < bounds.left {
        let d = bounds.left - r.left;
        r.left += d;
        r.right += d;
    }
    if r.bottom > bounds.bottom {
        let d = r.bottom - bounds.bottom;
        r.top -= d;
        r.bottom -= d;
    }
    if r.top < bounds.top {
        let d = bounds.top - r.top;
        r.top += d;
        r.bottom += d;
    }
}

const SNAP_TIMER_ID: usize = 0x534E;
const SNAP_MS: f64 = 160.;
// Round only after DPI scaling. Keep the same activation distance from
// the work area while bringing the resting edge 40% closer.
fn float_inset(scale: f64) -> i32 {
    (9.6 * scale).round() as i32
}
pub fn dock_threshold(scale: f64) -> i32 {
    (62. * scale).round() as i32 - (10.8 * scale).round() as i32
}
pub fn snap_target(
    pos: [i32; 2],
    size: [i32; 2],
    bounds: RECT,
    threshold: i32,
) -> Option<[i32; 2]> {
    let max_x = (bounds.right - size[0]).max(bounds.left);
    let max_y = (bounds.bottom - size[1]).max(bounds.top);
    let tx = if pos[0] < bounds.left || (pos[0] - bounds.left).abs() <= threshold {
        bounds.left
    } else if pos[0] > max_x || (max_x - pos[0]).abs() <= threshold {
        max_x
    } else {
        pos[0]
    };
    let ty = if pos[1] < bounds.top || (pos[1] - bounds.top).abs() <= threshold {
        bounds.top
    } else if pos[1] > max_y || (max_y - pos[1]).abs() <= threshold {
        max_y
    } else {
        pos[1]
    };
    ([tx, ty] != pos).then_some([tx, ty])
}
/// Dock to a corner when it is close, or to the closest side from anywhere
/// else. Keep the position along the chosen side.
pub fn dock_target(pos: [i32; 2], size: [i32; 2], bounds: RECT, threshold: i32) -> [i32; 2] {
    if let Some(near) = snap_target(pos, size, bounds, threshold) {
        return near;
    }
    let right = (bounds.right - size[0]).max(bounds.left);
    let bottom = (bounds.bottom - size[1]).max(bounds.top);
    [
        ([bounds.left, pos[1]], pos[0].abs_diff(bounds.left)),
        ([right, pos[1]], pos[0].abs_diff(right)),
        ([pos[0], bounds.top], pos[1].abs_diff(bounds.top)),
        ([pos[0], bottom], pos[1].abs_diff(bottom)),
    ]
    .into_iter()
    .min_by_key(|(_, distance)| *distance)
    .unwrap()
    .0
}

#[test]
fn dock_drop_always_lands_on_an_edge() {
    let bounds = RECT {
        left: 16,
        top: 80,
        right: 1216,
        bottom: 790,
    };
    assert_eq!(dock_target([315, 250], [320, 180], bounds, 44), [315, 80]);
    assert_eq!(dock_target([42, 100], [320, 180], bounds, 44), [16, 80]);
    assert_eq!(dock_target([740, 410], [320, 180], bounds, 44), [896, 410]);
}

#[derive(Clone, Copy)]
struct WindowSnap {
    start: [i32; 2],
    target: [i32; 2],
    started: Instant,
}
// Detached Naut windows share a UI thread. Each player needs its own child
// controller, monitor scale and in-flight animation.
struct FloatState {
    frame: HWND,
    host: Host,
    scale: f64,
    snap: Option<WindowSnap>,
}
thread_local! {
    static FLOATS: RefCell<Vec<FloatState>> = const { RefCell::new(Vec::new()) };
}
fn with_float<T>(frame: HWND, f: impl FnOnce(&mut FloatState) -> T) -> Option<T> {
    FLOATS
        .try_with(|v| {
            let mut list = v.try_borrow_mut().ok()?;
            list.iter_mut().find(|p| p.frame == frame).map(f)
        })
        .ok()
        .flatten()
}
fn forget_float(frame: HWND) {
    let _ = FLOATS.try_with(|v| {
        let mut list = v.borrow_mut();
        list.iter()
            .position(|p| p.frame == frame)
            .map(|i| list.swap_remove(i))
    });
}
pub fn video(frame: HWND, view: &WebView, ratio: f64, scale: f64) {
    cancel_snap(frame);
    forget_float(frame);
    let host = Host::new(view);
    FLOATS.with(|v| {
        v.borrow_mut().push(FloatState {
            frame,
            host,
            scale,
            snap: None,
        })
    });
    unsafe {
        let _ = SetWindowSubclass(
            frame,
            Some(video_size),
            2,
            (ratio.max(0.) * 1_000_000.).round() as usize,
        );
    }
}
pub fn cancel_snap(frame: HWND) {
    unsafe {
        let _ = KillTimer(Some(frame), SNAP_TIMER_ID);
    }
    with_float(frame, |p| p.snap = None);
}

// Pointer-captured drags do not run the Windows move loop. Both release
// paths must use the same work area, inset, threshold and easing.
pub fn snap_float(frame: HWND, scale: f64) {
    cancel_snap(frame);
    unsafe {
        use windows::Win32::Graphics::Gdi::*;
        let mut wr = RECT::default();
        if GetWindowRect(frame, &mut wr).is_ok() {
            let mon = MonitorFromWindow(frame, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut info).as_bool() {
                let pad = float_inset(scale);
                let work = info.rcWork;
                let bounds = RECT {
                    left: work.left + pad,
                    top: work.top + pad,
                    right: (work.right - pad).max(work.left + pad + 1),
                    bottom: (work.bottom - pad).max(work.top + pad + 1),
                };
                let size = [wr.right - wr.left, wr.bottom - wr.top];
                let thresh = (60. * scale).round() as i32 - pad;
                if let Some(target) = snap_target([wr.left, wr.top], size, bounds, thresh) {
                    if with_float(frame, |p| {
                        p.snap = Some(WindowSnap {
                            start: [wr.left, wr.top],
                            target,
                            started: Instant::now(),
                        });
                    })
                    .is_none()
                    {
                        return;
                    }
                    if SetTimer(Some(frame), SNAP_TIMER_ID, 8, None) == 0 {
                        cancel_snap(frame);
                        let _ = SetWindowPos(
                            frame,
                            None,
                            target[0],
                            target[1],
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub fn verify_float_snap(frame: HWND, scale: f64) -> Result<()> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(frame, &mut rect)?;
        let mut mon = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromWindow(frame, MONITOR_DEFAULTTONEAREST), &mut mon).ok()?;
        let pad = float_inset(scale);
        let work = mon.rcWork;
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        for (x, y, tx, ty) in [
            (work.left + 2, work.top + 2, work.left + pad, work.top + pad),
            (
                work.right - w - 2,
                work.bottom - h - 2,
                (work.right - w - pad).max(work.left + pad),
                (work.bottom - h - pad).max(work.top + pad),
            ),
        ] {
            SetWindowPos(
                frame,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            )?;
            snap_float(frame, scale);
            with_float(frame, |p| {
                p.snap.as_mut().unwrap().started -= Duration::from_millis(200)
            })
            .unwrap();
            let _ = SendMessageW(frame, WM_TIMER, Some(WPARAM(SNAP_TIMER_ID)), None);
            let mut end = RECT::default();
            GetWindowRect(frame, &mut end)?;
            assert_eq!(
                (
                    end.left,
                    end.top,
                    end.right - end.left,
                    end.bottom - end.top
                ),
                (tx, ty, w, h)
            );
            assert!(!maximized(frame));
            assert_eq!(with_float(frame, |p| p.snap.is_none()), Some(true));
        }
        SetWindowPos(
            frame,
            None,
            rect.left,
            rect.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        )?;
    }
    Ok(())
}

pub fn stop_video(frame: HWND) {
    cancel_snap(frame);
    unsafe {
        let _ = RemoveWindowSubclass(frame, Some(video_size), 2);
    }
    forget_float(frame);
}
unsafe extern "system" fn video_size(
    frame: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_ENTERSIZEMOVE || msg == WM_DESTROY {
        cancel_snap(frame);
    }
    if msg == WM_NCDESTROY {
        forget_float(frame);
    }
    if msg == WM_DPICHANGED {
        let dpi = w.0 & 0xffff;
        if dpi > 0 {
            with_float(frame, |p| p.scale = dpi as f64 / 96.);
        }
    }
    if msg == WM_EXITSIZEMOVE {
        let scale = with_float(frame, |p| p.scale).unwrap_or(1.);
        snap_float(frame, scale);
    }
    if msg == WM_TIMER && w.0 == SNAP_TIMER_ID {
        if let Some(st) = with_float(frame, |p| p.snap).flatten() {
            let t = (st.started.elapsed().as_secs_f64() * 1000. / SNAP_MS).clamp(0., 1.);
            let e = 1. - (1. - t).powi(3);
            let x = st.start[0] + ((st.target[0] - st.start[0]) as f64 * e).round() as i32;
            let y = st.start[1] + ((st.target[1] - st.start[1]) as f64 * e).round() as i32;
            unsafe {
                let _ = SetWindowPos(
                    frame,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if t >= 1. {
                    cancel_snap(frame);
                }
            }
            return LRESULT(0);
        }
    }
    if msg == WM_SIZING && l.0 != 0 && data > 0 {
        let scale = with_float(frame, |p| p.scale).unwrap_or(1.);
        let r = unsafe { &mut *(l.0 as *mut RECT) };
        constrain(r, w.0 as u32, data as f64 / 1_000_000., scale);
        return LRESULT(1);
    }
    if msg == WM_SIZE
        && w.0 != SIZE_MINIMIZED as usize
        && let Some(host) = with_float(frame, |p| p.host.clone())
    {
        host.fit(
            frame,
            (l.0 & 65535) as i32,
            ((l.0 >> 16) & 65535) as i32,
            0,
            0,
        );
    }
    unsafe { DefSubclassProc(frame, msg, w, l) }
}

#[test]
fn video_edges_hold_the_opposite_corner() {
    for ratio in [16. / 9., 9. / 16., 2.39, 1., 4. / 3.] {
        for edge in 1..=8 {
            let mut r = RECT {
                left: -1024,
                top: 120,
                right: 20,
                bottom: 815,
            };
            constrain(&mut r, edge, ratio, 1.);
            assert!(((r.right - r.left) as f64 / ratio - (r.bottom - r.top) as f64).abs() <= 0.51);
            assert!(r.left == -1024 || r.right == 20);
            assert!(r.top == 120 || r.bottom == 815);
        }
    }
}

#[test]
fn snap_pulls_near_edges_and_leaves_center_alone() {
    let bounds = RECT {
        left: 16,
        top: 88,
        right: 1204,
        bottom: 792,
    };
    assert_eq!(
        snap_target([42, 300], [320, 180], bounds, 44),
        Some([16, 300])
    );
    assert_eq!(
        snap_target([860, 595], [320, 180], bounds, 44),
        Some([884, 612])
    );
    assert_eq!(snap_target([420, 300], [320, 180], bounds, 44), None);
}

#[test]
fn docked_geometry_stays_inside_browser_and_keeps_ratio() {
    let content = [0, 72, 1220, 738];
    let bounds = dock_bounds(content, 1.);
    for ratio in [16. / 9., 9. / 16., 2.39, 4. / 3., 1.] {
        let [x, y, w, h] = dock_rect(content, 1., [1., 1.], 384., ratio);
        assert!(x >= bounds.left && y >= bounds.top);
        assert!(x + w <= bounds.right && y + h <= bounds.bottom);
        assert!((w as f64 / ratio - h as f64).abs() <= 0.6);
        for edge in 1..=8 {
            let mut r = RECT {
                left: x - 40,
                top: y - 30,
                right: x + w + 25,
                bottom: y + h + 20,
            };
            constrain_in_bounds(&mut r, edge, ratio, 1., bounds);
            assert!(r.left >= bounds.left && r.top >= bounds.top);
            assert!(r.right <= bounds.right && r.bottom <= bounds.bottom);
            assert!(((r.right - r.left) as f64 / ratio - (r.bottom - r.top) as f64).abs() <= 0.6);
        }
    }
}

// Keep a snapped music player on its chosen side when switching layouts.
// An unsnapped player stays at its current origin unless that would clip it.
fn anchored(pos: i32, len: i32, next: i32, start: i32, end: i32, pad: i32) -> i32 {
    let gap = end - (pos + len);
    let edge = if (gap - pad).abs() <= 2 || pos + next > end {
        end - next - pad
    } else {
        pos
    };
    edge.clamp(start, (end - next).max(start))
}

pub fn resize_music(w: &Window, compact: bool) {
    use windows::Win32::Graphics::Gdi::*;
    let scale = w.scale_factor();
    let size = if compact {
        LogicalSize::new(368., 92.)
    } else {
        LogicalSize::new(560., 184.)
    };
    let size = size.to_physical::<u32>(scale);
    let frame = HWND(w.hwnd() as _);
    cancel_snap(frame);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut old = windows::Win32::Foundation::RECT::default();
    unsafe {
        if GetWindowRect(frame, &mut old).is_ok()
            && GetMonitorInfoW(
                MonitorFromWindow(frame, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .as_bool()
        {
            let pad = float_inset(scale);
            let r = info.rcWork;
            let width = size.width as i32;
            let height = size.height as i32;
            let x = anchored(old.left, old.right - old.left, width, r.left, r.right, pad);
            let y = anchored(old.top, old.bottom - old.top, height, r.top, r.bottom, pad);
            if SetWindowPos(
                frame,
                None,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            )
            .is_ok()
            {
                return;
            }
        }
    }
    w.set_inner_size(size);
}

#[test]
fn closer_snap_keeps_the_trigger_and_layout_anchor() {
    for (scale, pad, dock) in [(1., 10, 11), (1.25, 12, 14), (1.5, 14, 16), (2., 19, 22)] {
        assert_eq!(float_inset(scale), pad);
        let bounds = dock_bounds([0, 0, 1920, 1080], scale);
        assert_eq!((bounds.left, bounds.top), (dock, dock));
        assert_eq!(bounds.right, 1920 - dock);
        assert_eq!(bounds.bottom, 1080 - dock);
        assert_eq!(dock_threshold(scale) + dock, (62. * scale).round() as i32);
        let compact = anchored(1920 - 560 - pad, 560, 368, 0, 1920, pad);
        assert_eq!(compact, 1920 - 368 - pad);
        assert_eq!(anchored(compact, 368, 560, 0, 1920, pad), 1920 - 560 - pad);
    }
}

#[test]
fn changing_music_layout_keeps_snapped_edges_and_avoids_clipping() {
    assert_eq!(anchored(1536, 368, 560, 0, 1920, 16), 1344);
    assert_eq!(anchored(1344, 560, 368, 0, 1920, 16), 1536);
    assert_eq!(anchored(932, 92, 184, 0, 1040, 16), 840);
    assert_eq!(anchored(-384, 368, 560, -1920, 0, 16), -576);
    assert_eq!(anchored(490, 368, 560, 0, 1920, 16), 490);
    assert_eq!(anchored(1480, 368, 560, 0, 1920, 16), 1344);
    assert_eq!(anchored(672, 552, 840, 0, 1248, 24), 384);
}
