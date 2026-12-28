//! Windows runs a nested message loop during an edge drag. Resize the two
//! WebView hosts on WM_SIZE even when the outer Tao event loop is waiting.
use super::*;
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, RECT, WPARAM},
    UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};
pub const LOCK_HOTKEY_ID: i32 = 0x4E54;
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
    fn fit_z(&self, parent: HWND, after: Option<HWND>, w: i32, h: i32, x: i32, y: i32) {
        unsafe {
            if GetParent(self.0).ok() != Some(parent) {
                return;
            }
            let flags = if after.is_some() {
                SWP_NOACTIVATE
            } else {
                SWP_NOZORDER | SWP_NOACTIVATE
            };
            let _ = SetWindowPos(self.0, after, x, y, w, h, flags);
            let _ = self.1.SetBounds(RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            });
        }
    }
    fn fit(&self, parent: HWND, w: i32, h: i32, x: i32, y: i32) {
        self.fit_z(parent, None, w, h, x, y);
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
    let pad = (18. * scale).round() as i32;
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

pub fn panel_rect(width: i32, height: i32, margins: [i32; 4], placement: PanelPlacement) -> [i32; 4] {
    let [left, top, right, bottom] = margins;
    match placement {
        PanelPlacement::Right(w) => [(width - right).max(0), top, w.max(1), (height - top - bottom).max(1)],
        PanelPlacement::Bottom { border, .. } => [left, (height - bottom).max(0), (width - left - right).max(1), (bottom - border).max(1)],
    }
}

#[derive(Clone)]
struct Layout {
    frame: HWND,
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
        ui: Host::new(ui),
        page: page.map(Host::new),
        extension: extension.map(|(v, w)| (Host::new(v), w)),
        dock,
        margins,
    };
    LIVE.with(|cell| {
        let mut frames=cell.borrow_mut();
        if let Some(old)=frames.iter_mut().find(|f|f.frame==frame) {
            *old=layout;
        } else {
            frames.push(layout);
        }
    });
}
thread_local! {static LAST:std::cell::Cell<(u32,u32)>=const {std::cell::Cell::new((0,0))};}
pub fn current(dim: PhysicalSize<u32>) -> bool {
    LAST.with(|v| v.get() == (dim.width, dim.height))
}
pub fn invalidate() {
    LAST.with(|v| v.set((0, 0)));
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
        let mut frames=cell.borrow_mut();
        frames.retain(|f|f.frame!=frame);
        if frames.is_empty() { HOTKEY_PROXY.with(|p|p.take()); }
    });
    invalidate();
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
    if msg == WM_SIZE && w.0 != SIZE_MINIMIZED as usize {
        let width = (l.0 & 65535) as i32;
        let height = ((l.0 >> 16) & 65535) as i32;
        if let Some(layout) = LIVE.with(|cell| cell.borrow().iter().find(|f|f.frame==frame).cloned())
            && width > 0
            && height > 0
        {
            LAST.with(|v| v.set((width as u32, height as u32)));
            layout.ui.fit(frame, width, height, 0, 0);
            let [left, top, right, mut bottom] = layout.margins;
            if let Some((_, PanelPlacement::Bottom { preferred, border })) = &layout.extension {
                bottom = *border + bottom_panel_height(height, top, *border, *preferred);
            }
            let pw = (width - left - right).max(1);
            let ph = (height - top - bottom).max(1);
            if let Some(page) = &layout.page {
                page.fit(frame, pw, ph, left, top);
            }
            if let Some((view, placement)) = layout.extension {
                let [x, y, w, h] = panel_rect(width, height, [left, top, right, bottom], placement);
                view.fit(frame, w, h, x, y);
            }
            if let Some(dock) = layout.dock {
                let r = dock_rect(
                    [left, top, pw, ph],
                    dock.scale,
                    dock.anchor,
                    dock.width,
                    dock.ratio,
                );
                dock.host
                    .fit_z(frame, Some(HWND_TOP), r[2], r[3], r[0], r[1]);
                apply_round_region(dock.host.0, r[2], r[3], dock.scale, &[], [r[0], r[1]]);
            }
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
    frame: HWND,
    start: [i32; 2],
    target: [i32; 2],
    started: Instant,
}
thread_local! {
    static VIDEO: RefCell<Option<(HWND, Host, f64)>> = const { RefCell::new(None) };
    static SNAP: RefCell<Option<WindowSnap>> = const { RefCell::new(None) };
}
pub fn video(frame: HWND, view: &WebView, ratio: f64, scale: f64) {
    VIDEO.with(|v| v.replace(Some((frame, Host::new(view), scale))));
    unsafe {
        let _ = SetWindowSubclass(
            frame,
            Some(video_size),
            2,
            (ratio.max(0.) * 1_000_000.).round() as usize,
        );
    }
}
pub fn stop_video(frame: HWND) {
    unsafe {
        let _ = KillTimer(Some(frame), SNAP_TIMER_ID);
        let _ = RemoveWindowSubclass(frame, Some(video_size), 2);
    }
    SNAP.with(|s| {
        if s.borrow().is_some_and(|w| w.frame == frame) {
            s.take();
        }
    });
    VIDEO.with(|v| v.take());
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
        unsafe {
            let _ = KillTimer(Some(frame), SNAP_TIMER_ID);
        }
        SNAP.with(|s| {
            if s.borrow().is_some_and(|st| st.frame == frame) {
                s.take();
            }
        });
    }
    if msg == WM_EXITSIZEMOVE {
        let scale = VIDEO.with(|v| v.borrow().as_ref().map(|(_, _, s)| *s).unwrap_or(1.));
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
                    let pad = (16. * scale).round() as i32;
                    let work = info.rcWork;
                    let bounds = RECT {
                        left: work.left + pad,
                        top: work.top + pad,
                        right: (work.right - pad).max(work.left + pad + 1),
                        bottom: (work.bottom - pad).max(work.top + pad + 1),
                    };
                    let size = [wr.right - wr.left, wr.bottom - wr.top];
                    let thresh = (44. * scale).round() as i32;
                    if let Some(target) = snap_target([wr.left, wr.top], size, bounds, thresh) {
                        SNAP.with(|s| {
                            s.replace(Some(WindowSnap {
                                frame,
                                start: [wr.left, wr.top],
                                target,
                                started: Instant::now(),
                            }))
                        });
                        let _ = SetTimer(Some(frame), SNAP_TIMER_ID, 8, None);
                    }
                }
            }
        }
    }
    if msg == WM_TIMER && w.0 == SNAP_TIMER_ID {
        let step = SNAP.with(|s| *s.borrow());
        if let Some(st) = step
            && st.frame == frame
        {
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
                    let _ = KillTimer(Some(frame), SNAP_TIMER_ID);
                    SNAP.with(|s| s.take());
                }
            }
            return LRESULT(0);
        }
    }
    if msg == WM_SIZING && l.0 != 0 && data > 0 {
        let scale = VIDEO.with(|v| v.borrow().as_ref().map(|(_, _, s)| *s).unwrap_or(1.));
        let r = unsafe { &mut *(l.0 as *mut RECT) };
        constrain(r, w.0 as u32, data as f64 / 1_000_000., scale);
        return LRESULT(1);
    }
    if msg == WM_SIZE
        && w.0 != SIZE_MINIMIZED as usize
        && let Some((owner, host, _)) = VIDEO.with(|v| v.borrow().clone())
        && owner == frame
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
