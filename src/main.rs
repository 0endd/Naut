#![windows_subsystem = "windows"]
mod bookmarks;
mod library_writer;
mod bookmark_drop;
mod bookmark_undo;
mod tearoff;
mod controls;
mod page_failure;
mod dashboard;
mod default_browser;
mod desktop;
mod detection;
mod devices;
mod downloads;
mod bindings;
mod inspector;
mod ui_sound;
mod extensions;
mod extension_usage;
mod folders;
mod history;
mod http;
mod import;
mod popups;
use folders::Folder;
mod background;
mod privacy;
mod profile;
mod protected_data;
mod recovery;
mod scene;
mod settings;
mod native_bar;
mod settings_search;
mod tor;
mod tray;
mod updater;
use import::Library;
mod icons;
mod instance;
mod jumplist;
mod listening;
mod logins;
mod player;
mod music;
mod menu_plan;
mod landscape;
mod protocol;
mod resize;
mod site_volume;
mod ublock;
mod video_progress;
mod wallpaper;
mod winrar;
use settings::Settings;
use tao::{
    platform::{run_return::EventLoopExtRunReturn, windows::WindowBuilderExtWindows},
    window::ResizeDirection,
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::{Fullscreen, Icon, Theme, Window, WindowBuilder},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler,
    HistoryChangedEventHandler, Microsoft::Web::WebView2::Win32::*, SourceChangedEventHandler,
};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Interface},
};
use wry::{
    NewWindowResponse, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Proxy = EventLoopProxy<Msg>;

// Serde emits many small writes per entry. Batch them before touching disk,
// and surface flush errors before replacing the last good file.
fn save_json(path: &std::path::Path, value: &impl Serialize, pretty: bool) -> Result<()> {
    use std::io::{BufWriter, Write};
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing data directory")?)?;
    {
        let mut out = BufWriter::with_capacity(64 * 1024, &mut file);
        if pretty {
            serde_json::to_writer_pretty(&mut out, value)?;
        } else {
            serde_json::to_writer(&mut out, value)?;
        }
        out.flush()?;
    }
    file.persist(path)?;
    Ok(())
}

#[derive(Debug)]
enum IdleResult {
    KeepMedia,
    Page { scroll: Option<[i32; 2]>, strict: bool },
}
#[derive(Debug)]
enum Msg {
    InWindow(tao::window::WindowId, Box<Msg>),
    StoreRequest(u64, String),
    StoreReady(std::result::Result<extensions::store::Package, String>),
    TrayOpen,
    TrayQuit,
    LibraryError(String),
    UiCrashed,
    PageExited(u64, isize),
    PageStalled(u64, isize),
    PageResponded(u64, Instant),
    ExtensionUsage(u64, String),
    ExternalUrl(Option<String>),
    Command(String, String),
    Picture(std::result::Result<tempfile::NamedTempFile, String>),
    Video(std::result::Result<tempfile::NamedTempFile, String>),
    Desktop(u64, Box<desktop::Desktop>),
    Landscape(u32, Vec<f32>),
    Icon(u64, String, String),
    Shortcut(u64, &'static str),
    Colour(u64, String, Option<String>),
    Player(u64, String),
    PipProbe(u64, u64, bool),
    MinVideo(u64, u64, bool),
    NewWindow(u64),
    DeviceReset(bool),
    DevicePrompt,
    Privacy(u64, &'static str, serde_json::Value),
    Profiles(u64, Vec<detection::Source>, Vec<detection::LoginExport>),
    LinkStart(u64),
    Document(u64),
    Audio(u64, bool),
    FullScreen(u64, bool),
    DownloadUpdated,
    DownloadBlocked,
    InspectorAction(u64, String, String),
    InspectorReport(u64, &'static str, String),
    InspectorNetwork(u64),
    Listening(u64, Instant),
    MediaResult(u64, String),
    VideoActivity(u64),
    VideoProgress(String, f64, f64, bool),
    IdleCheck(u64, Instant, IdleResult),
    Changed(u64, bool), // true for same-document navigation
    HistoryButtons(u64),
    Title(u64, String),
    Loading(u64, bool),
    TorChanged,
    UpdateState(updater::Info),
    UpdateReady(PathBuf),
}
#[derive(Default)]
struct WindowRefresh {
    render: bool,
    full: bool,
    recovery: bool,
    background: bool,
}

// Keep this list narrow. Preferences, bookmarks, downloads and other
// profile-wide changes must still reach every window.
fn local_message(msg: &Msg) -> bool {
    match msg {
        Msg::Audio(..) | Msg::Listening(..) | Msg::Title(..) | Msg::Colour(..)
        | Msg::MediaResult(..) | Msg::IdleCheck(..) | Msg::Changed(..) | Msg::Document(..) | Msg::HistoryButtons(..)
        | Msg::LinkStart(..) | Msg::Loading(..) | Msg::FullScreen(..) | Msg::Icon(..) | Msg::VideoActivity(..)
        | Msg::VideoProgress(..) | Msg::InspectorReport(..) | Msg::InspectorNetwork(..) => true,
        Msg::Command(op, _) => matches!(op.as_str(), "new" | "open" | "reopen" | "select" | "prev"
            | "next" | "go" | "back" | "forward" | "reload" | "close" | "address" | "clear"
            | "suggest" | "prepareSite" | "bookmark" | "tab1" | "tab2" | "tab3" | "tab4" | "tab5" | "tab6" | "tab7"
            | "tab8" | "tablast"),
        _ => false,
    }
}

#[test]
fn window_refresh_scope() {
    assert!(local_message(&Msg::Command("prepareSite".into(), "press:1".into())));
    assert!(local_message(&Msg::Loading(1, true)));
    assert!(local_message(&Msg::HistoryButtons(1)));
    assert!(local_message(&Msg::LinkStart(1)));
    assert!(local_message(&Msg::Title(2, "Song".into())));
    assert!(!local_message(&Msg::Command("dropfolder".into(), String::new())));
    assert!(!local_message(&Msg::DownloadUpdated));
}

#[test]
fn typing_keeps_the_pressed_blank_view_but_never_extends_a_live_page() {
    let mut tab = Tab::new(1);
    let now = Instant::now();
    tab.warm_until = Some(BlankView::Press(now));
    tab.keep_for_typing(now);
    tab.cancel_site_press();
    assert_eq!(tab.warm_until.map(BlankView::deadline), Some(now + WARM_RENDERER_LIFETIME));
    // A long query is still being edited when the first deadline arrives.
    let later = now + Duration::from_secs(6);
    tab.keep_for_typing(later);
    assert_eq!(tab.warm_until.map(BlankView::deadline), Some(later + WARM_RENDERER_LIFETIME));
    tab.url = "https://example.org/".into();
    tab.warm_until = None;
    tab.keep_for_typing(now);
    assert!(tab.warm_until.is_none());
}

#[test]
fn canceled_site_press_releases_only_its_own_blank_view() {
    let mut tab = Tab::new(7);
    let now = Instant::now();
    tab.warm_until = Some(BlankView::Press(now));
    tab.cancel_site_press();
    assert!(tab.warm_until.is_none());
    tab.warm_until = Some(BlankView::Input(now));
    tab.cancel_site_press();
    assert_eq!(tab.warm_until.map(BlankView::deadline), Some(now));
    tab.url = "https://example.org/".into();
    tab.warm_until = Some(BlankView::Press(now));
    tab.cancel_site_press();
    assert!(tab.warm_until.is_some());
    tab.reduced = true;
    tab.release_blank_view();
    assert!(tab.warm_until.is_none());
    assert!(tab.reduced, "a stale timeout must not change an opened page");
}

fn send(p: &Proxy, action: &str, arg: &str) {
    let _ = p.send_event(Msg::Command(action.into(), arg.into()));
}

// Website shortcuts follow a tab as it moves. The controls and inspector
// belong to a specific window, even when there are several open.
#[derive(Clone, Copy)]
enum ShortcutTarget {
    Tab(u64),
    Window(tao::window::WindowId),
}
impl ShortcutTarget {
    fn message(self, op: &'static str) -> Msg {
        match self {
            Self::Tab(id) => Msg::Shortcut(id, op),
            Self::Window(id) => Msg::InWindow(id, Box::new(Msg::Command(op.into(), String::new()))),
        }
    }
}
fn shortcuts(view: &WebView, proxy: Proxy, target: ShortcutTarget, bindings: bindings::Bindings) -> Result<()> {
    unsafe {
        let mut token = 0;
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut key = 0;
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP;
                a.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                a.VirtualKey(&mut key)?;
                let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
                if matches!(target, ShortcutTarget::Window(_)) && bindings.recording.get() {
                    return Ok(());
                }
                let modifiers = u8::from(down(VK_CONTROL))
                    | (u8::from(down(VK_SHIFT)) << 1)
                    | (u8::from(down(VK_MENU)) << 2);
                let Some(op) = bindings.action(bindings::Chord { modifiers, key: key as u16 }) else {
                    return Ok(());
                };
                a.SetHandled(true)?;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                a.PhysicalKeyStatus(&mut status)?;
                if !status.WasKeyDown.as_bool()
                    || matches!(op, "next" | "prev" | "zoomin" | "zoomout")
                {
                    let _ = proxy.send_event(target.message(op));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
#[derive(Serialize, Deserialize, Clone)]
struct Bookmark {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folder: Folder,
    title: String,
    url: String,
}
mod ui_metrics;
use ui_metrics::{SETTINGS_URL, HEADER_HEIGHT, COMPACT_HEIGHT};
const ZOOM_STEPS: &[u16] = &[50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];
struct ClosedTab {
    title: String,
    url: String,
    index: usize,
}
#[derive(Clone, Copy)]
enum BlankView {
    Press(Instant),
    Input(Instant),
}
impl BlankView {
    fn deadline(self) -> Instant {
        match self {
            Self::Press(at) | Self::Input(at) => at,
        }
    }
}
#[derive(Serialize)]
struct Tab {
    private: bool,
    #[serde(skip)]
    opener: Option<u64>,
    id: u64,
    title: String,
    url: String,
    loading: bool,
    #[serde(skip)]
    awaiting_response: bool,
    #[serde(skip)]
    stalled: Option<(isize, Instant)>,
    #[serde(skip)]
    pending_dark: Option<bool>,
    #[serde(skip)]
    pending_zoom: bool,
    playing: bool,
    has_media: bool,
    #[serde(skip)]
    video_active_until: Option<Instant>,
    #[serde(skip)]
    audio_grace_until: Option<Instant>,
    colour: Option<String>,
    volume: u8,
    #[serde(skip)]
    zoom: u16,
    #[serde(skip)]
    page: Option<WebView>,
    #[serde(skip)]
    history_buttons: std::cell::Cell<Option<(bool,bool)>>,
    #[serde(skip)]
    sleep_at: Option<Instant>,
    #[serde(skip)]
    warm_until: Option<BlankView>,
    #[serde(skip)]
    reduced: bool,
    unloaded: bool,
    crashed: bool,
    #[serde(skip)]
    restore_scroll: Option<[i32; 2]>,
    #[serde(skip)]
    direct_navigation: bool,
    #[serde(skip)]
    suspend_after: Option<Instant>,
    #[serde(skip)]
    idle_unload_at: Option<Instant>,
    #[serde(skip)]
    last_active: Instant,
}
impl Tab {
    // HistoryChanged invalidates both buttons. Avoid two synchronous WebView
    // calls for every title, icon, media event and intermediate load update.
    fn navigation_buttons(&self)->(bool,bool){
        let Some(page)=self.page.as_ref()else{return (false,false)};
        if let Some(value)=self.history_buttons.get(){return value}
        if let (Ok(back),Ok(forward))=(page.can_go_back(),page.can_go_forward()){
            self.history_buttons.set(Some((back,forward)));
            (back,forward)
        }else{(false,false)}
    }
    fn keep_for_typing(&mut self, now: Instant) {
        if self.url.is_empty() && self.warm_until.is_some() {
            self.warm_until = Some(BlankView::Input(now + WARM_RENDERER_LIFETIME));
        }
    }
    fn cancel_site_press(&mut self) {
        // A late cancel must never discard a page already opened by a click
        // or the blank view reserved for an address being typed.
        if self.url.is_empty() && matches!(self.warm_until, Some(BlankView::Press(_))) {
            self.release_blank_view();
        }
    }
    fn release_blank_view(&mut self) {
        if self.warm_until.take().is_some() && self.url.is_empty() {
            self.page = None;
            self.reduced = false;
            self.sleep_at = None;
        }
    }
    fn playback_cache_active(&self, prefs: &Settings, now: Instant) -> bool {
        // A site link can reuse the same WebView as the previous video.
        // Give it normal cache priority until the new page is ready.
        if self.loading { return false; }
        let audio = self.playing || self.audio_grace_until.is_some_and(|until| now < until);
        if self.music_site() {
            prefs.music_memory && audio
        } else {
            prefs.video_low_memory && (audio || self.video_active(now))
        }
    }
    fn video_active(&self, now: Instant) -> bool {
        self.video_active_until.is_some_and(|until| until > now)
    }
    fn should_sample_video(&self, now: Instant) -> bool {
        !self.private
            && self.page.is_some()
            && !self.loading
            && (self.video_active(now) || self.playing)
            && video_progress::supports_url(&self.url)
    }
    fn heap_scope(&self) -> Option<(bool, url::Origin)> {
        privacy::web_url(&self.url).map(|url| (self.private, url.origin()))
    }
    fn music_site(&self) -> bool {
        self.url.starts_with("https://music.youtube.com/")
            || self.url.starts_with("https://open.spotify.com/")
    }
    // A paused music player is silent but still owns the system media session.
    // Leave unplayed landing pages eligible for normal suspension.
    fn keep_music_session(&self) -> bool {
        self.has_media && (self.music_site()
            || self.url.starts_with("https://soundcloud.com/")
            || self.url.starts_with("https://www.soundcloud.com/"))
    }
    fn cancel_discard(&mut self) {
        self.idle_unload_at = None;
        self.sleep_at = None;
        self.suspend_after = None;
    }
    fn apply_display_changes(&mut self) {
        if let Some(page) = &self.page {
            if self.pending_zoom && page.zoom(self.zoom as f64 / 100.).is_ok() {
                self.pending_zoom = false;
            }
            if let Some(on) = self.pending_dark && privacy::dark(page, on).is_ok() {
                self.pending_dark = None;
            }
        }
    }
    fn resume_foreground(&mut self) {
        self.idle_unload_at = None;
        if let Some(page) = &self.page {
            if self.reduced {
                wake(page);
                self.reduced = false;
            }
        }
        self.apply_display_changes();
    }
    fn is_settings(&self) -> bool {
        self.url == SETTINGS_URL
    }
    fn settings_index(tabs: &mut Vec<Tab>, counter: &mut u64) -> usize {
        if let Some(i) = tabs.iter().position(Tab::is_settings) {
            return i;
        }
        *counter += 1;
        let mut tab = Self::new(*counter);
        tab.title = "Settings".into();
        tab.url = SETTINGS_URL.into();
        tabs.push(tab);
        tabs.len() - 1
    }
    fn adjust_volume(&self, muted: bool, master: u16) -> Result<()> {
        if let Some(page) = &self.page {
            let effective = site_volume::combined(self.volume, master);
            unsafe {
                page.webview()
                    .cast::<ICoreWebView2_8>()?
                    .SetIsMuted(muted || effective == 0.0)?;
            }
            // Native mute covers the whole WebView, including embedded audio.
            // Avoid writing zero into a website's own remembered player level.
            if effective == 0.0 {
                return Ok(());
            }
            page.evaluate_script(
                &include_str!("volume.js").replace("VOLUME_LEVEL", &effective.to_string()),
            )?;
        }
        Ok(())
    }
    fn new(id: u64) -> Self {
        Self {
            id,
            opener: None,
            private: false,
            title: String::new(),
            url: String::new(),
            loading: false,
            awaiting_response: false,
            stalled: None,
            pending_dark: None,
            pending_zoom: false,
            playing: false,
            has_media: false,
            video_active_until: None,
            audio_grace_until: None,
            colour: None,
            volume: 100,
            zoom: 100,
            page: None,
            history_buttons: Default::default(),
            sleep_at: None,
            warm_until: None,
            reduced: false,
            unloaded: false,
            crashed: false,
            restore_scroll: None,
            direct_navigation: false,
            suspend_after: None,
            idle_unload_at: None,
            last_active: Instant::now(),
        }
    }
}

struct Browser {
    windows: Vec<tearoff::Frame>,
    startup: bool,
    tabs: Vec<Tab>,
    bindings: bindings::Bindings,
    closed: Vec<ClosedTab>,
    prepared: Option<Tab>,
    prepare_at: Option<Instant>,
    listening: listening::Listening,
    player: Option<player::Player>,
    probe: Option<(u64, u64)>,
    dock_anchor: [f64; 2],
    dock_width: f64,
    gate: player::Gate,
    colours: std::collections::HashMap<String, String>,
    icons: icons::SharedIcons,
    shortcut_origins: std::collections::HashSet<String>,
    deferred_icons: std::cell::RefCell<std::collections::HashSet<String>>,
    icon_worker: icons::Worker,
    active: usize,
    counter: u64,
    panel: String,
    muted: bool,
    incognito: bool,
    site_volume: site_volume::Levels,
    video_progress: video_progress::Store,
    video_poll_at: Option<Instant>,
    recovery: recovery::Recovery,
    counts: dashboard::Counts,
    min_probe: Option<(u64, u64)>,
    saved_profile: bool,
    picture: u64,
    video: u64,
    sound: u64,
    video_cache_low: Option<u64>,
    desktop: std::sync::Arc<std::sync::Mutex<desktop::Desktop>>,
    desktop_request: u64,
    processing: bool,
    prefs: Settings,
    policy: privacy::Policy,
    tor: tor::Service,
    update: updater::Info,
    tor_scripts: std::collections::HashMap<u64, String>,
    tor_user_agent: Option<String>,
    devices: devices::Queue,
    blocker: ublock::Blocker,
    regular_blocker_pending: bool,
    downloads: downloads::Downloads,
    downloads_open: bool,
    download_protection: downloads::Protection,
    winrar: winrar::AutoExtract,
    private: Option<profile::PrivateTabs>,
    cleanup_jobs: Vec<std::thread::JoinHandle<()>>,
    popups: popups::Popups,
    extensions: extensions::Manager,
    extension_panel: Option<(String, WebView)>,
    inspector: Option<inspector::Session>,
    inspector_height: u32,
    init_error: String,
    warning: String,
    library: std::sync::Arc<Library>,
    writer: library_writer::Writer,
    search_index: library_writer::Index,
    folder_order: Vec<Folder>,
    bookmarks: bookmarks::Index,
    bookmark_undo: bookmark_undo::Undo,
    recent: history::Recent,
    pending: import::PendingImport,
    import_status: String,
    detected: Vec<detection::Source>,
    scan_id: u64,
    login_exports: Vec<detection::LoginExport>,
    login_count: usize,
    revision: u64,
    path: PathBuf,
    proxy: Proxy,
    painting: std::cell::RefCell<controls::Frame>,
    setting_index: settings_search::Index,
    menu_holes: std::cell::RefCell<Vec<[i32; 4]>>,
    clipped: std::cell::Cell<bool>,
    ui_low: std::cell::Cell<bool>,
    native: Option<native_bar::Host>,
    ui: WebView,
    window: std::rc::Rc<Window>,
    tray: Option<tray::Tray>,
    tray_maximized: bool,
    tray_verify_at: Option<Instant>,
    allow_ui_load: std::rc::Rc<std::cell::Cell<bool>>,
    update_relaunch: Option<PathBuf>,
    park_at: Option<Instant>,
    restore_wake_at: Option<Instant>,
    launch_url: Option<String>,
    ui_ready: bool,
    pending_external_urls: Vec<String>,
    store_install: Option<(u64, String)>,
    resume_token: Option<String>,
    page_fullscreen: Option<u64>,
    user_fullscreen: bool,
    pending_protocol: Option<(u64, u64, String)>,
    protocol_serial: u64,
    prune_at: Option<Instant>,
    startup_cleanup: Option<Instant>,
    resident_trim_at: Option<Instant>,
    resize_check_at: Option<Instant>,
    unloaded_origin: Option<(bool, url::Origin)>,
    last_shared_cleanup: Option<Instant>,
    last_resident_trim: Option<Instant>,
    memory_watch_at: Option<Instant>,
}

fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
    Rect {
        position: PhysicalPosition::new(x as i32, y as i32).into(),
        size: PhysicalSize::new(w, h).into(),
    }
}

const MEMORY_DELAY: Duration = Duration::from_secs(3);
const WARM_RENDERER_LIFETIME: Duration = Duration::from_secs(8);
const RESIDENT_SETTLE_TIME: Duration = Duration::from_secs(10);
const RESIDENT_TRIM_COOLDOWN: Duration = Duration::from_secs(30);
const MEMORY_WATCH_INTERVAL: Duration = Duration::from_secs(15);
const WATCHDOG_SOFT_MB: u64 = 520;
const WATCHDOG_HARD_MB: u64 = 780;
const VIDEO_SAMPLE_INTERVAL: Duration = Duration::from_secs(10);
const VIDEO_ACTIVITY_LIFETIME: Duration = Duration::from_secs(24);

fn memory_watch_due(deadline: &mut Option<Instant>, eligible: bool, now: Instant) -> bool {
    // Never feed an expired deadline back to WaitUntil when saver is off.
    if !eligible {
        *deadline = None;
        return false;
    }
    let at = deadline.get_or_insert(now + MEMORY_WATCH_INTERVAL);
    if *at > now {
        return false;
    }
    *at = now + MEMORY_WATCH_INTERVAL;
    true
}
fn has_memory_headroom() -> bool {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok()
        && memory.dwMemoryLoad < 85
        && memory.ullAvailPhys >= 768 * 1024 * 1024
}
fn wake(p: &WebView) {
    let _ = p.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
    unsafe {
        if let Ok(core) = p.webview().cast::<ICoreWebView2_3>() {
            let _ = core.Resume();
        }
    }
}
fn silent(p: &WebView) -> bool {
    unsafe {
        let core = p.webview();
        let mut playing = windows::core::BOOL::default();
        let Ok(media) = core.cast::<ICoreWebView2_8>() else {
            return false;
        };
        if media.IsDocumentPlayingAudio(&mut playing).is_err() || playing.as_bool() {
            return false;
        }
        true
    }
}
fn is_suspended(p: &WebView) -> bool {
    unsafe {
        let mut suspended = windows::core::BOOL::default();
        p.webview()
            .cast::<ICoreWebView2_3>()
            .is_ok_and(|core| core.IsSuspended(&mut suspended).is_ok() && suspended.as_bool())
    }
}
fn sleep_silent(p: &WebView) -> bool {
    if !silent(p) {
        return false;
    }
    if is_suspended(p) {
        return true;
    }
    unsafe {
        let Ok(idle) = p.webview().cast::<ICoreWebView2_3>() else {
            return false;
        };
        // TrySuspend lets the runtime release page resources without forcing
        // another full heap collection on a potentially shared renderer.
        idle.TrySuspend(&webview2_com::TrySuspendCompletedHandler::create(Box::new(
            |_, _| Ok(()),
        )))
        .is_ok()
    }
}
impl Browser {
    fn hwnd(&self) -> HWND {
        HWND(self.window.hwnd() as _)
    }
    fn settings_source(&self) -> Option<&Tab> {
        let id = self.tabs[self.active].opener?;
        self.tabs.iter().find(|tab| tab.id == id && !tab.private)
    }
    fn open_settings(&mut self) {
        let index = Tab::settings_index(&mut self.tabs, &mut self.counter);
        self.select(index);
    }
    fn page(&self) -> Option<&WebView> {
        let t = &self.tabs[self.active];
        if t.url.is_empty() {
            return None;
        }
        t.page.as_ref()
    }
    fn cached_colour(&self, url: &str) -> Option<String> {
        if !self.prefs.match_site {
            return None;
        }
        icons::origin(url).and_then(|site| self.colours.get(&site).cloned())
    }
    fn sample_colour(&self) {
        if self.tray.is_some() {
            return;
        }
        let t = &self.tabs[self.active];
        if self.prefs.match_site && !t.private
            && let Some(page) = self.page()
        {
            let proxy = self.proxy.clone();
            let (id, url) = (t.id, t.url.clone());
            let _ =
                page.evaluate_script_with_callback(include_str!("site_colour.js"), move |data| {
                    let colour = serde_json::from_str::<String>(&data).ok().filter(|s| {
                        s.len() == 7
                            && s.starts_with('#')
                            && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
                    });
                    let _ = proxy.send_event(Msg::Colour(id, url.clone(), colour));
                });
        }
    }
    fn schedule_video_poll(&mut self) {
        let now = Instant::now();
        if !self.incognito
            && self.prefs.resume_video
            && self.video_poll_at.is_none()
            && self.tabs.iter().any(|tab| tab.should_sample_video(now))
        {
            self.video_poll_at = Some(now + VIDEO_SAMPLE_INTERVAL);
        }
    }
    pub fn capture_video_progress_tab(&self, index: usize) {
        if self.incognito || !self.prefs.resume_video {
            return;
        }
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.private || tab.loading || !video_progress::supports_url(&tab.url) {
            return;
        }
        let Some(page) = &tab.page else {
            return;
        };
        if is_suspended(page) {
            return;
        }
        let proxy = self.proxy.clone();
        let _ = page.evaluate_script_with_callback(
            "window[Symbol.for('naut.vpRead')]?.()||null",
            move |value| {
                if let Some((url, t, d, ended)) = video_progress::parse_snapshot(&value) {
                    let _ = proxy.send_event(Msg::VideoProgress(url, t, d, ended));
                }
            },
        );
    }
    fn maybe_resume_video(&self, index: usize) {
        if self.incognito || !self.prefs.resume_video {
            return;
        }
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.private || tab.unloaded {
            return;
        }
        let Some(page) = &tab.page else {
            return;
        };
        let url = page
            .url()
            .ok()
            .filter(|u| privacy::is_web(u))
            .unwrap_or_else(|| tab.url.clone());
        let Some(target) = self.video_progress.lookup(&url) else {
            return;
        };
        let _ = page.evaluate_script(&format!(
            "window[Symbol.for('naut.vpResume')]?.({target:.2})"
        ));
    }
    fn capture_all_video_progress_sync(&mut self) {
        if self.incognito || !self.prefs.resume_video {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let mut expected = 0usize;
        for tab in &self.tabs {
            if tab.private {
                continue;
            }
            let Some(page) = &tab.page else {
                continue;
            };
            if is_suspended(page) {
                continue;
            }
            if !video_progress::supports_url(&tab.url)
                && (privacy::is_web(&tab.url)
                    || !page.url().ok().is_some_and(|u| video_progress::supports_url(&u)))
            {
                continue;
            }
            let tx = tx.clone();
            if page
                .evaluate_script_with_callback(
                    "window[Symbol.for('naut.vpRead')]?.(true)||null",
                    move |value| {
                        let _ = tx.send(value);
                    },
                )
                .is_ok()
            {
                expected += 1;
            }
        }
        drop(tx);
        if expected == 0 {
            return;
        }
        let mut received = 0usize;
        let deadline = Instant::now() + Duration::from_millis(250);
        while received < expected && Instant::now() < deadline {
            while let Ok(raw) = rx.try_recv() {
                received += 1;
                if let Some((url, t, d, ended)) = video_progress::parse_snapshot(&raw) {
                    self.video_progress.record(&url, t, d, ended);
                }
            }
            if received >= expected {
                break;
            }
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Ok(raw) = rx.try_recv() {
                received += 1;
                if let Some((url, t, d, ended)) = video_progress::parse_snapshot(&raw) {
                    self.video_progress.record(&url, t, d, ended);
                }
            }
            if received < expected {
                std::thread::sleep(Duration::from_millis(6));
            }
        }
    }
    fn toolbar(&self) -> bool {
        self.prefs.bar && (!self.library.folders.is_empty() || !self.library.marks.is_empty())
    }
    pub fn stream_border_active(&self) -> bool {
        if !self.prefs.stream_border || self.window.fullscreen().is_some() {
            return false;
        }
        let protected = privacy::protected(self.hwnd());
        (self.prefs.stream_border_mode == "Protected" && protected)
            || (self.prefs.stream_border_mode == "Unprotected" && !protected)
    }
    fn border_px(&self) -> i32 {
        if !self.stream_border_active() {
            return 0;
        }
        (self.prefs.stream_border_width as f64 * self.window.scale_factor())
            .round()
            .max(1.) as i32
    }
    fn sync_border(&self) {
        set_window_corners(
            self.hwnd(),
            self.window.fullscreen().is_none() && !resize::maximized(self.hwnd()),
        );
        let colour = self
            .stream_border_active()
            .then_some(self.prefs.stream_border_colour.as_str());
        set_frame_colours(self.hwnd(), &self.prefs);
        if let Some(window) = self.player.as_ref().and_then(player::Player::window) {
            set_border_colour(HWND(window.hwnd() as _), colour);
        }
    }
    fn panel_placement(&self) -> Option<resize::PanelPlacement> {
        if self.is_page_fullscreen() {
            return None;
        }
        let (name, _) = self.extension_panel.as_ref()?;
        let scale = self.window.scale_factor();
        Some(if name == inspector::PANEL {
            resize::PanelPlacement::Bottom {
                preferred: (self.inspector_height as f64 * scale).round() as i32,
                border: self.border_px(),
            }
        } else {
            resize::PanelPlacement::Right(((410. * scale).round() as i32).min((self.window.inner_size().width / 2) as i32))
        })
    }
    fn toggle_extension(&mut self, id: &str) -> Result<()> {
        if self
            .extension_panel
            .as_ref()
            .is_some_and(|(open, _)| open == id)
        {
            self.clear_extension_panel();
            self.layout();
            return Ok(());
        }
        self.open_extension_panel(id)
    }
    fn open_extension_panel(&mut self, id: &str) -> Result<()> {
        let url = self
            .extensions
            .action_url(id)
            .ok_or("This extension does not provide a panel.")?;
        let view = extensions::panel(&self.window, self.blocker.anchor(), &url)
            .map_err(|e| format!("Installed, but the panel could not open. {e}"))?;
        self.clear_extension_panel();
        self.extension_panel = Some((id.into(), view));
        self.panel.clear();
        self.layout();
        Ok(())
    }
    fn margins(&self) -> [i32; 4] {
        if self.is_page_fullscreen() {
            return [0, 0, 0, 0];
        }
        let scale = self.window.scale_factor();
        let height = if self.prefs.compact {
            COMPACT_HEIGHT
        } else if self.prefs.touch_density {
            84.
        } else {
            HEADER_HEIGHT
        };
        let height = height + if self.prefs.toolbar_title { 28. } else { 0. };
        let top = (height * scale).round() as i32;
        let side = if self.panel == "bookmarks" {
            (340. * scale).round() as i32
        } else {
            0
        };
        let b = self.border_px();
        let (right, bottom) = match self.panel_placement() {
            Some(resize::PanelPlacement::Right(width)) => (width, 0),
            Some(resize::PanelPlacement::Bottom { preferred, .. }) => (
                0,
                resize::bottom_panel_height(self.window.inner_size().height as i32, top, b, preferred),
            ),
            None => (0, 0),
        };
        [b, top, side + b + right, b + bottom]
    }
    fn bounds(&self) -> Rect {
        let dim = self.window.inner_size();
        let [x, y, right, bottom] = self.margins().map(|v| v as u32);
        rect(
            x,
            y,
            dim.width.saturating_sub(right + x).max(1),
            dim.height.saturating_sub(y + bottom).max(1),
        )
    }
    fn open_protocol_prompt(&mut self, id: u64, url: String) {
        if self.tray.is_some() || self.tabs[self.active].id != id {
            return;
        }
        let Some(candidate) = protocol::lookup(&url) else {
            return;
        };
        self.protocol_serial += 1;
        let token = self.protocol_serial;
        self.pending_protocol = Some((token, id, candidate.url));
        self.set_ui_low(false);
        let payload = json!({
            "token": token,
            "id": id,
            "app": candidate.app_name,
            "scheme": candidate.scheme,
            "preview": candidate.preview,
        });
        let _ = self
            .ui
            .evaluate_script(&format!("protocolPrompt({payload})"));
    }
    fn answer_protocol(&mut self, token: u64, allow: bool) -> Result<()> {
        if self.pending_protocol.as_ref().map(|(t, _, _)| *t) != Some(token) {
            return Ok(());
        }
        let Some((_, id, url)) = self.pending_protocol.take() else {
            return Ok(());
        };
        if allow && self.tabs[self.active].id == id {
            protocol::open(self.hwnd(), &url)?;
        }
        Ok(())
    }
    // WebView2 pages are native child windows above the controls. Expose just the
    // area of the menu, keeping every bookmark inside the protected parent.
    fn menu_region(&self, rects: &[[i32; 5]]) {
        use windows::Win32::Graphics::Gdi::*;
        let flat: Vec<[i32; 4]> = rects.iter().map(|r| [r[0], r[1], r[2], r[3]]).collect();
        *self.menu_holes.borrow_mut() = flat.clone();
        self.position_docked(&flat);
        if let Some((_, view)) = &self.extension_panel {
            let _ = view.set_visible(
                !self.is_page_fullscreen() && rects.is_empty() && self.tray.is_none(),
            );
        }
        if !rects.is_empty() {
            self.set_ui_low(false);
        }
        let Some(p) = self.page() else {
            self.sync_ui_memory();
            return;
        };
        let h = p.hwnd();
        unsafe {
            if rects.is_empty() {
                if self.clipped.get() && SetWindowRgn(h, None, true) != 0 {
                    self.clipped.set(false);
                }
                self.sync_ui_memory();
                return;
            }
            let r = self.bounds();
            let pos = r.position.to_physical::<i32>(self.window.scale_factor());
            let size = r.size.to_physical::<i32>(self.window.scale_factor());
            let region = CreateRectRgn(0, 0, size.width, size.height);
            if region.is_invalid() {
                return;
            }
            for &[left, top, right, bottom, radius] in rects.iter().take(40) {
                let hole = if radius > 0 {
                    let diam = (radius * 2).max(2);
                    CreateRoundRectRgn(
                        left - pos.x,
                        top - pos.y,
                        right - pos.x,
                        bottom - pos.y,
                        diam,
                        diam,
                    )
                } else {
                    CreateRectRgn(left - pos.x, top - pos.y, right - pos.x, bottom - pos.y)
                };
                if hole.is_invalid() {
                    continue;
                }
                let _ = CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
                let _ = DeleteObject(hole.into());
            }
            if SetWindowRgn(h, Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
            } else {
                self.clipped.set(true)
            }
        }
    }
    pub fn update_resize_track(&self) {
        let dock = self
            .player
            .as_ref()
            .and_then(|p| p.dock_track(self.window.scale_factor()));
        let panel = self
            .extension_panel
            .as_ref()
            .and_then(|(_, view)| self.panel_placement().map(|placement| (view, placement)));
        resize::track(
            self.hwnd(),
            &self.ui,
            self.page(),
            dock,
            self.margins(),
            panel,
        );
    }
    pub fn hide_inactive_tab(&mut self, id: u64) {
        if self.tabs[self.active].id == id || self.player.as_ref().is_some_and(|p| p.source == id) {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            if let Some(page) = &tab.page {
                let _ = page.set_visible(false);
            }
            if self.prefs.saver {
                tab.sleep_at = Some(Instant::now() + MEMORY_DELAY);
            }
        }
    }
    fn cancel_probe(&mut self) {
        if let Some((id, _)) = self.probe.take() {
            self.hide_inactive_tab(id);
        }
    }
    fn set_ui_low(&self, low: bool) {
        let low = low || self.tray.is_some();
        if self.ui_low.get() == low {
            return;
        }
        let level = if low {
            wry::MemoryUsageLevel::Low
        } else {
            wry::MemoryUsageLevel::Normal
        };
        if self.ui.set_memory_usage_level(level).is_ok() {
            self.ui_low.set(low);
        }
    }
    fn sync_ui_memory(&self) {
        // When every visible WebView requests Low, WebView2 can evict the
        // whole working set during playback. Keeping the controls at Normal
        // trades higher resident memory for fewer page faults.
        let steady = self.prefs.steady_playback && self.video_cache_low.is_some()
            && has_memory_headroom();
        let low = self.prefs.saver
            && (self.window.is_minimized()
                || (!steady && (self.page().is_some()
                    || (self.tabs[self.active].url.is_empty() && self.prefs.wallpaper_saver))
                    && self.panel.is_empty()
                    && self.menu_holes.borrow().is_empty()));
        self.set_ui_low(low);
    }
    fn set_minimised(&mut self, min: bool) {
        self.end_native();
        let _ = self.ui.evaluate_script(if min {
            "window.setMinimised?.(true)"
        } else {
            "window.setMinimised?.(false)"
        });
        if min {
            if self.prefs.saver {
                for i in 0..self.tabs.len() {
                    self.capture_video_progress_tab(i);
                }
                self.prepared = None;
                self.prepare_at = None;
                self.set_ui_low(true);
                self.resident_trim_at = None;
                let now = Instant::now();
                let popout_id = self.player.as_ref().map(|p| p.source);
                for tab in &mut self.tabs {
                    tab.release_blank_view();
                    if popout_id == Some(tab.id) || tab.loading {
                        continue;
                    }
                    if tab.video_active(now) {
                        tab.sleep_at = tab.video_active_until;
                        continue;
                    }
                    if let Some(p) = &tab.page {
                        if tab.keep_music_session() || tab.music_site() && (tab.playing || !silent(p)) {
                            let _ = p.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                            // Release compositor surfaces while leaving playback and media keys live.
                            let _ = p.set_visible(false);
                            tab.reduced = true;
                            tab.cancel_discard();
                        } else if !tab.playing && silent(p) {
                            let _ = p.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                            let _ = p.set_visible(false);
                            if tab.has_media {
                                // Probe other players before suspending a minimized window.
                                tab.idle_unload_at = None;
                                tab.sleep_at = Some(now);
                            } else {
                                let _ = sleep_silent(p);
                            }
                            tab.reduced = true;
                        }
                    }
                }
                let _ = sleep_silent(self.blocker.anchor());
                self.trim_on_hide(now);
            }
        } else {
            if let Some(page) = self.page() {
                let _ = page.set_visible(true);
            }
            self.tabs[self.active].resume_foreground();
            self.update_video_cache(Instant::now());
            if !self.tabs[self.active].private && privacy::is_web(&self.tabs[self.active].url) {
                self.schedule_video_poll();
            }
            self.sync_ui_memory();
        }
    }
    fn is_page_fullscreen(&self) -> bool {
        self.page_fullscreen == Some(self.tabs[self.active].id)
    }
    fn enter_page_fullscreen(&mut self, id: u64) {
        if self.tray.is_some() || self.tabs[self.active].id != id || self.page_fullscreen == Some(id)
        {
            return;
        }
        self.page_fullscreen = Some(id);
        self.menu_region(&[]);
        let _ = self.ui.evaluate_script("window.closeMenu?.()");
        if self.player.as_ref().is_some_and(|p| p.source == id) {
            self.end_player();
        }
        self.update_resize_track();
        if self.window.fullscreen().is_none() {
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(self.window.current_monitor())));
        }
        self.sync_border();
        self.layout();
        self.schedule_resize_check();
        self.focus();
    }
    pub fn exit_page_fullscreen(&mut self, notify_page: bool) {
        let Some(id) = self.page_fullscreen.take() else {
            return;
        };
        if notify_page
            && let Some(page) = self
                .tabs
                .iter()
                .find(|t| t.id == id)
                .and_then(|t| t.page.as_ref())
        {
            let _ = page.evaluate_script(
                "if(document.fullscreenElement)document.exitFullscreen().catch(()=>{})",
            );
        }
        self.update_resize_track();
        if !self.user_fullscreen && self.window.fullscreen().is_some() {
            self.window.set_fullscreen(None);
        }
        self.sync_border();
        self.layout();
        self.schedule_resize_check();
    }
    fn schedule_resize_check(&mut self) {
        self.resize_check_at = (self.tray.is_none() && !self.window.is_minimized())
            .then(|| Instant::now() + Duration::from_millis(140));
    }
    fn finish_resize(&self) {
        if self.tray.is_some() || self.window.is_minimized() {
            return;
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let frame = self.hwnd();
        if !self.native_active() {
            resize::reconcile(frame, &self.ui, rect(0, 0, size.width, size.height));
        }
        let Some(page) = self.page() else { return };
        if unsafe { GetParent(page.hwnd()) }.ok() != Some(frame) {
            return;
        }
        resize::reconcile(frame, page, self.bounds());
        // YouTube can finish its player layout at an intermediate viewport
        // even when both native rectangles are correct. Give a visible player
        // one last resize notification without touching media or page styles.
        if privacy::web_url(&self.tabs[self.active].url).is_some_and(|url| {
            matches!(url.host_str(), Some("www.youtube.com" | "youtube.com" | "m.youtube.com"))
        }) {
            let _ = page.evaluate_script(
                r#"if(!document.hidden && /^(?:(?:www|m)\.)?youtube\.com$/.test(location.hostname) && document.querySelector('video')) window.dispatchEvent(new Event('resize'))"#,
            );
        }
    }
    fn layout(&self) {
        self.end_native();
        self.layout_views();
    }
    fn layout_views(&self) {
        if self.tray.is_some() {
            return;
        }
        let dim = self.window.inner_size();
        if dim.width == 0 || dim.height == 0 {
            return;
        }
        let active_id = self.tabs[self.active].id;
        for id in self
            .player
            .as_ref()
            .map(|p| p.source)
            .into_iter()
            .chain(self.probe.map(|(id, _)| id))
        {
            if id != active_id
                && let Some(page) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .and_then(|t| t.page.as_ref())
            {
                resize::set_z_order(page.hwnd(), HWND_BOTTOM);
            }
        }
        if !self.native_active() {
            let _ = self.ui.set_bounds(rect(0, 0, dim.width, dim.height));
        }
        if let Some(page) = self.page() {
            let _ = page.set_bounds(self.bounds());
            resize::set_z_order(page.hwnd(), HWND_TOP);
            let hide_music = self.prefs.saver
                && self.window.is_minimized()
                && self.tabs[self.active].music_site()
                && self.player.is_none();
            let _ = page.set_visible(!hide_music);
        }
        if let Some((_, view)) = &self.extension_panel {
            if let Some(placement) = self.panel_placement() {
                let [x, y, w, h] = resize::panel_rect(dim.width as i32, dim.height as i32, self.margins(), placement);
                let _ = view.set_bounds(rect(x as u32, y as u32, w as u32, h as u32));
                let _ = view.set_visible(self.menu_holes.borrow().is_empty());
            } else {
                let _ = view.set_visible(false);
            }
        }
        self.position_docked(&self.menu_holes.borrow());
        self.update_resize_track();
        self.sync_ui_memory();
    }
    fn focus(&self) {
        if self.tray.is_some() {
            return;
        }
        if let Some(page) = self.page() {
            let _ = page.focus();
        } else {
            let _ = self.ui.focus();
            if self.tabs[self.active].crashed {
                let _ = self.ui.evaluate_script("document.querySelector('#recoverPage')?.focus()");
            } else if !self.tabs[self.active].is_settings() {
                let _ = self
                    .ui
                    .evaluate_script("document.querySelector('#query').focus()");
            }
        }
    }
    fn select(&mut self, i: usize) {
        self.select_tab(i, true);
    }
    pub fn select_tab(&mut self, i: usize, allow_auto_pip: bool) {
        if let Err(error) = self.switch_to(i, allow_auto_pip, None) {
            self.warning = format!("Could not reload this tab. {error}");
        }
    }
    // For a new link or restored tab, start navigation before presenting the
    // destination. Lay out and focus once, even if the address is rejected.
    fn switch_to(&mut self, i: usize, allow_auto_pip: bool, destination: Option<String>) -> Result<()> {
        if self
            .page_fullscreen
            .is_some_and(|id| Some(id) != self.tabs.get(i).map(|t| t.id))
        {
            self.exit_page_fullscreen(true);
        }
        self.clear_extension_panel();
        self.menu_region(&[]);
        if i >= self.tabs.len() {
            return Ok(());
        }
        if i != self.active { self.bindings.recording.set(false); }
        let target_id = self.tabs[i].id;
        if let Some((probed_id, _)) = self.probe.take()
            && probed_id != target_id
        {
            self.hide_inactive_tab(probed_id);
        }
        if self
            .player
            .as_ref()
            .is_some_and(|p| p.is_docked() && p.source == target_id)
        {
            self.return_to_source();
        }
        if self.active != i {
            // A speculative blank view holds no navigation or page state.
            // Don't keep it behind the next tab while its media starts up.
            let now = Instant::now();
            let old = &mut self.tabs[self.active];
            old.last_active = now;
            if self.prefs.saver || matches!(old.warm_until, Some(BlankView::Press(_))) {
                old.release_blank_view();
            }
            self.schedule_resident_trim(now);
        }
        if self.active != i
            && let Some(p) = self.page()
        {
            let old_id = self.tabs[self.active].id;
            let is_source = self.player.as_ref().is_some_and(|pl| pl.source == old_id);
            let should_probe = allow_auto_pip
                && self.prefs.auto_pip
                && self.player.is_none()
                && !self.tabs[self.active].loading
                && !self.tabs[self.active].music_site()
                && !self.tabs[self.active].is_settings();
            if !should_probe {
                self.capture_video_progress_tab(self.active);
            }
            if is_source {
                resize::set_z_order(p.hwnd(), HWND_BOTTOM);
            } else if should_probe {
                resize::set_z_order(p.hwnd(), HWND_BOTTOM);
                let serial = self.counter + 1;
                let proxy = self.proxy.clone();
                let save = !self.incognito && !self.tabs[self.active].private
                    && self.prefs.resume_video && video_progress::supports_url(&self.tabs[self.active].url);
                let started = player::switch_media(p, save, proxy, old_id, serial).is_ok();
                if started {
                    self.counter = serial;
                    self.probe = Some((old_id, serial));
                } else {
                    if let Some(p) = self.page() {
                        let _ = p.set_visible(false);
                    }
                    if self.prefs.saver {
                        self.tabs[self.active].sleep_at = Some(Instant::now() + MEMORY_DELAY);
                    }
                }
            } else {
                let _ = p.set_visible(false);
                if self.prefs.saver {
                    // Leave recently used pages warm during rapid tab switching.
                    self.tabs[self.active].sleep_at = Some(Instant::now() + MEMORY_DELAY);
                }
            }
        }
        if self.active != i && self.tabs[i].is_settings() {
            self.tabs[i].opener = Some(self.tabs[self.active].id);
        }
        self.tabs[i].sleep_at = None;
        self.tabs[i].suspend_after = None;
        self.tabs[i].idle_unload_at = None;
        self.tabs[i].last_active = Instant::now();
        self.active = i;
        let destination = destination.or_else(|| self.tabs[i].unloaded.then(|| self.tabs[i].url.clone()));
        let result = destination.map_or(Ok(()), |url| self.begin_navigation(i, url));
        self.tabs[i].resume_foreground();
        self.update_video_cache(Instant::now());
        self.schedule_prewarm(Duration::from_millis(700));
        self.panel.clear();
        if self.native_selection() {
            self.layout_views();
        } else {
            self.layout();
        }
        if self.prefs.match_site && !self.tabs[i].loading {
            self.sample_colour();
        }
        self.focus();
        result
    }
    // The controls supply only a tab id and gesture. Start the blank WebView
    // during the press or first keystroke. Only "go" supplies the destination.
    fn prepare_for_input(&mut self, press: bool) {
        if !press {
            self.tabs[self.active].keep_for_typing(Instant::now());
        }
        let tab = &self.tabs[self.active];
        if !self.prefs.prepare_input || self.incognito || tab.private || !tab.url.is_empty()
            || tab.page.is_some() || self.prepared.is_some() || self.tray.is_some()
            || self.window.is_minimized()
            || self.tabs.iter().any(|t| t.url.is_empty() && t.page.is_some())
        {
            return;
        }
        if !has_memory_headroom() {
            return;
        }
        if let Ok(page) = self.create_page(tab.id, false) {
            self.prepare_at = None;
            if self.prefs.saver {
                // This speculative page is still blank. begin_navigation restores
                // the normal level before the first real navigation.
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Low);
            }
            let tab = &mut self.tabs[self.active];
            tab.page = Some(page);
            let now = Instant::now();
            tab.warm_until = Some(if press {
                BlankView::Press(now + Duration::from_millis(750))
            } else {
                BlankView::Input(now + WARM_RENDERER_LIFETIME)
            });
        }
    }
    fn schedule_prewarm(&mut self, delay: Duration) {
        let tab = &self.tabs[self.active];
        if self.prefs.prewarm()
            && self.tray.is_none()
            && self.prepared.is_none()
            && !tab.private
            && (!self.prefs.saver || (tab.url.is_empty() && tab.page.is_none()))
        {
            self.prepare_at = Some(Instant::now() + delay);
        } else {
            self.prepare_at = None;
        }
    }
    fn new_tab(&mut self, private: bool) -> Tab {
        if !private {
            return self.fresh_tab();
        }
        self.counter += 1;
        let mut tab = Tab::new(self.counter);
        tab.private = true;
        tab.zoom = self.prefs.zoom;
        tab
    }
    fn downloads_for(&self, private: bool) -> Option<&downloads::Downloads> {
        if private {
            self.private.as_ref().map(|p| &p.downloads)
        } else {
            Some(&self.downloads)
        }
    }
    fn fresh_tab(&mut self) -> Tab {
        if let Some(mut tab) = self.prepared.take() {
            tab.zoom = self.prefs.zoom;
            return tab;
        }
        self.counter += 1;
        let mut tab = Tab::new(self.counter);
        tab.zoom = self.prefs.zoom;
        tab
    }
    fn prune_expired_lists(&mut self, include_profile: bool) -> bool {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut changed = false;
        if self.prefs.auto_clear_downloads_days > 0 {
            let max_age = privacy::days_to_secs(self.prefs.auto_clear_downloads_days);
            changed |= self.downloads.prune_older_than(now, max_age);
            if let Some(private) = &self.private {
                changed |= private.downloads.prune_older_than(now, max_age);
            }
        }
        if self.prefs.auto_clear_history_days > 0 {
            let max_age = privacy::days_to_secs(self.prefs.auto_clear_history_days);
            changed |= self.recent.prune_older_than(now, max_age);
        }
        if include_profile
            && !self.incognito
            && (self.prefs.auto_clear_downloads_days > 0 || self.prefs.auto_clear_history_days > 0)
        {
            let _ = privacy::clear_old_browsing_data(
                self.blocker.anchor(),
                self.prefs.auto_clear_downloads_days,
                self.prefs.auto_clear_history_days,
            );
        }
        changed
    }
    fn can_trim_profile(&self) -> bool {
        // A saved profile may share processes with another Naut window.
        self.windows.is_empty() && (!self.saved_profile || self.path.parent().is_some_and(|dir| {
            instance::is_only_receiver(self.hwnd(), dir)
        }))
    }
    fn trim_on_hide(&mut self, now: Instant) {
        // Allow background controllers to suspend before checking renderer ownership.
        self.resident_trim_at = Some(now + Duration::from_secs(4));
    }
    fn update_video_cache(&mut self, now: Instant) {
        let tab = &self.tabs[self.active];
        // Web messaging is disabled for untrusted pages. Use WebView2's native
        // audio state as well, even when the page cannot send a video hint.
        let target = (self.prefs.saver
            && self.tray.is_none() && !self.window.is_minimized()
            && tab.playback_cache_active(&self.prefs, now)).then_some(tab.id);
        if self.video_cache_low == target { return; }
        let previous = self.video_cache_low;
        self.video_cache_low = target;
        if self.prefs.steady_playback && target.is_some() {
            self.sync_ui_memory();
        }
        if let Some(page) = &tab.page {
            if target.is_some() {
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Low);
            } else if previous == Some(tab.id) && !tab.reduced {
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
            }
        }
        if self.prefs.steady_playback && target.is_none() {
            self.sync_ui_memory();
        }
    }
    // Only a page that passed the idle check can be discarded early.
    // Let the standard discard path recheck playback, visibility and downloads.
    fn check_memory_watch(&mut self, now: Instant) {
        let eligible = self.prefs.saver && self.prefs.unload_idle
            && self.tabs.iter().any(|t| t.idle_unload_at.is_some());
        if !memory_watch_due(&mut self.memory_watch_at, eligible, now)
            || !self.can_trim_profile()
        {
            return;
        }
        let mb = self.total_working_set_mb();
        if mb < WATCHDOG_SOFT_MB {
            return;
        }
        let keep = usize::from(mb < WATCHDOG_HARD_MB);
        let mut candidates: Vec<_> = self.tabs.iter_mut()
            .filter(|t| t.idle_unload_at.is_some() && !t.playing && !t.loading && !t.video_active(now))
            .collect();
        candidates.sort_unstable_by_key(|t| std::cmp::Reverse(t.last_active));
        for tab in candidates.into_iter().skip(keep) {
            tab.idle_unload_at = Some(now);
        }
    }
    fn schedule_resident_trim(&mut self, now: Instant) {
        if self.prefs.saver && self.tray.is_none() && !self.window.is_minimized() {
            let settled = now + RESIDENT_SETTLE_TIME;
            self.resident_trim_at = Some(self.last_resident_trim.map_or(settled, |last| {
                settled.max(last + RESIDENT_TRIM_COOLDOWN)
            }));
        }
    }
    fn can_reclaim_memory(&self) -> bool {
        self.prefs.saver && self.can_trim_profile()
            && self.extension_panel.is_none() && self.menu_holes.borrow().is_empty()
            && self.panel.is_empty() && !self.processing
            && !self.tabs.iter().any(|tab| tab.loading)
            && !self.downloads.busy()
            && !self.private.as_ref().is_some_and(|private| private.downloads.busy())
    }
    fn release_idle_resident_memory(&mut self, now: Instant) {
        if self.resident_trim_at.is_none_or(|deadline| deadline > now) {
            return;
        }
        self.resident_trim_at = None;
        if self.can_reclaim_memory() {
            let hidden_or_min = self.tray.is_some() || self.window.is_minimized();
            self.trim_idle_processes(now, hidden_or_min);
            self.last_resident_trim = Some(now);
        }
        self.unloaded_origin = None;
    }
    fn check_background(&mut self) -> ControlFlow {
        let now = Instant::now();
        if self.resize_check_at.is_some_and(|at| at <= now) {
            self.resize_check_at = None;
            self.finish_resize();
        }
        self.popups.expire(now);
        self.check_listening(now);
        // Release unused first-run allocations after loading has settled.
        if self.startup_cleanup.is_some_and(|at| at <= now) {
            self.startup_cleanup = None;
            if self.can_reclaim_memory() {
                self.trim_idle_processes(now, self.tray.is_some() || self.window.is_minimized());
                self.last_resident_trim = Some(now);
            }
        }
        if self.prune_at.is_some_and(|t| t <= now) {
            if self.prune_expired_lists(true) {
                self.render();
            }
            self.prune_at = (self.prefs.auto_clear_downloads_days > 0
                || self.prefs.auto_clear_history_days > 0)
                .then(|| now + Duration::from_secs(900));
        }
        if self.tray_verify_at.is_some_and(|at| at <= now) {
            self.tray_verify_at = None;
            if self.tray.is_some() && unsafe { IsWindowVisible(self.hwnd()) }.as_bool() {
                self.restore_window();
            }
        }
        if self.restore_wake_at.is_some_and(|at| at <= now) {
            self.restore_wake_at = None;
            if self.tray.is_none() {
                self.resume_controls();
                let _ = self.ui.set_visible(true);
                if let Some(p) = self.page() {
                    if is_suspended(p) {
                        wake(p);
                    }
                    let _ = p.set_visible(true);
                }
                resize::invalidate(self.hwnd());
                self.layout();
                self.render();
                background::force_repaint_webview(&self.ui);
                if let Some(p) = self.page() {
                    background::force_repaint_webview(p);
                }
                background::redraw_window(self.hwnd());
            }
        }
        let hidden = self.tray.is_some();
        if hidden {
            self.prepare_at = None;
        }
        if self.recovery.deadline.is_some_and(|t| t <= now)
            && let Err(e) = self.recovery.save(&self.tabs, self.active, false)
        {
            self.warning = format!("Could not save your tabs. {e}");
            self.render();
        }
        if self.site_volume.deadline.is_some_and(|d| d <= now)
            && let Err(error) = self.site_volume.flush()
        {
            self.warning = format!("Could not save site volume. {error}");
        }
        if self.video_progress.deadline.is_some_and(|d| d <= now) {
            let _ = self.video_progress.flush();
        }
        if self.video_poll_at.is_some_and(|t| t <= now) {
            self.video_poll_at = None;
            if !self.incognito && self.prefs.resume_video {
                let mut any_live = false;
                for i in 0..self.tabs.len() {
                    let tab = &self.tabs[i];
                    if tab.should_sample_video(now) {
                        any_live = true;
                        self.capture_video_progress_tab(i);
                    }
                }
                if any_live {
                    self.video_poll_at = Some(now + VIDEO_SAMPLE_INTERVAL);
                }
            }
        }
        if self.private.is_some() && !self.tabs.iter().any(|tab| tab.private)
            && !self.windows.iter().any(|frame|frame.tabs.iter().any(|tab|tab.private)) {
            self.popups.clear_private();
            self.site_volume.clear_private();
            self.cleanup_jobs.retain(|job| !job.is_finished());
            self.cleanup_jobs.push(self.private.take().unwrap().close());
        }
        // Defer creation until after loading. Reserve one unused id so every
        // WebView callback stays bound to its tab, even for a background link.
        if self.prepare_at.is_some_and(|at| at <= now) {
            self.prepare_at = None;
            if self.prefs.prewarm()
                && self.prepared.is_none()
                && !self.tabs[self.active].loading
                && !self
                    .tabs
                    .iter()
                    .any(|t| t.url.is_empty() && t.page.is_some())
                && !self.window.is_minimized()
                && has_memory_headroom()
            {
                let active = self.active;
                if self.tabs[active].url.is_empty() && !self.tabs[active].private {
                    if let Ok(page) = self.create_page(self.tabs[active].id, false) {
                        if self.prefs.saver {
                            let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                            let _ = sleep_silent(&page);
                            self.tabs[active].reduced = true;
                            self.tabs[active].warm_until = Some(BlankView::Input(now + WARM_RENDERER_LIFETIME));
                        }
                        self.tabs[active].page = Some(page);
                    }
                } else if !self.prefs.saver {
                    let mut tab = self.fresh_tab();
                    if let Ok(page) = self.create_page(tab.id, false) {
                        tab.page = Some(page);
                        self.prepared = Some(tab);
                    }
                }
            }
        }
        let active_id = self.tabs[self.active].id;
        let minimized = self.window.is_minimized();
        let loading_visible_page = !hidden && !minimized && self.tabs[self.active].loading;
        for tab in &mut self.tabs {
            if tab.warm_until.is_some_and(|until| until.deadline() <= now) {
                tab.release_blank_view();
            }
        }
        // Count allocated site pages, excluding spare renderers and discarded tabs.
        let live = self.tabs.iter().filter(|t| t.page.is_some() && !t.url.is_empty()).count();
        let mut unloaded_any = false;
        for tab in &mut self.tabs {
            if (!hidden && !minimized && tab.id == active_id)
                || self.player.as_ref().is_some_and(|p| p.source == tab.id)
                || self.probe.is_some_and(|(id, _)| id == tab.id)
            {
                tab.sleep_at = None;
                tab.idle_unload_at = None;
                continue;
            }
            if tab.keep_music_session() && (tab.sleep_at.is_some_and(|at| at <= now)
                || tab.idle_unload_at.is_some_and(|at| at <= now))
            {
                if !tab.reduced && let Some(page) = &tab.page {
                    let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                    tab.reduced = true;
                }
                tab.cancel_discard();
                continue;
            }
            if tab.idle_unload_at.is_some_and(|at| at <= now) {
                tab.idle_unload_at = None;
                let transferring = if tab.private {
                    self.private.as_ref().is_some_and(|p| p.downloads.transferring(tab.id))
                } else {
                    self.downloads.transferring(tab.id)
                };
                if (hidden || self.prefs.saver)
                    && self.prefs.unload_idle
                    && !tab.loading
                    && !tab.playing
                    && !tab.video_active(now)
                    && !transferring
                    && privacy::is_web(&tab.url)
                    && tab.page.as_ref().is_some_and(|p| silent(p))
                {
                    tab.page = None;
                    tab.unloaded = true;
                    tab.playing = false;
                    tab.has_media = false;
                    tab.reduced = false;
                    tab.sleep_at = None;
                    self.unloaded_origin = tab.heap_scope();
                    unloaded_any = true;
                    if hidden && self.park_at.is_none() {
                        self.park_at = Some(now + Duration::from_secs(1));
                    }
                    continue;
                }
            }
            if let Some(deadline) = tab.sleep_at
                && deadline <= now
            {
                let transferring = if tab.private {
                    self.private.as_ref().is_some_and(|p| p.downloads.transferring(tab.id))
                } else {
                    self.downloads.transferring(tab.id)
                };
                if transferring {
                    tab.sleep_at = Some(now + Duration::from_secs(10));
                    continue;
                }
                let video_until = tab.video_active_until.filter(|&until| until > now);
                tab.sleep_at = tab.page.as_ref().and_then(|p| {
                    if video_until.is_some() {
                        video_until
                    } else if tab.playing || !silent(p) {
                        // Audio state changes, rather than a polling timer, restart idle checks.
                        let _ = p.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                        tab.reduced = true;
                        None
                    } else if !tab.reduced {
                        if minimized {
                            let _ = p.set_visible(false);
                        }
                        let _ = p.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                        tab.reduced = true;
                        // A critical pressure notification can affect a shared
                        // renderer. Don't interrupt a new foreground load.
                        if !loading_visible_page && !tab.loading && !tab.has_media && tab.id != active_id {
                            listening::release_caches(p);
                        }
                        // Loading may finish before the probe. Recheck eligibility at that time.
                        let early = !hidden && self.prefs.saver && self.prefs.unload_idle
                            && tab.direct_navigation && !tab.has_media;
                        let delay=match (early,live){
                            (true,3..)=>5,
                            (true,2)=>8,
                            _=>10,
                        };
                        tab.suspend_after=(delay<10).then(||now+Duration::from_secs(10));
                        Some(now+Duration::from_secs(delay))
                    } else if (hidden || self.prefs.saver && (tab.id != active_id || minimized && tab.has_media))
                        && (self.prefs.unload_idle || tab.has_media)
                        && !tab.loading
                        && privacy::is_web(&tab.url)
                        && silent(p)
                    {
                        let proxy = self.proxy.clone();
                        let id = tab.id;
                        let token = now + Duration::from_secs(60);
                        // A stale reply must never unload a reselected tab.
                        let script = if tab.has_media || hidden {
                            "document[Symbol.for('naut.checkIdle')]?.(true)"
                        } else {
                            "document[Symbol.for('naut.checkIdle')]?.(false)"
                        };
                        let _ = p.evaluate_script_with_callback(
                            script,
                            move |value| {
                                let result = if value == "true" {
                                    IdleResult::KeepMedia
                                } else {
                                    match serde_json::from_str::<[i32; 3]>(&value) {
                                        Ok([flag, x, y]) => IdleResult::Page { scroll: Some([x,y]), strict: flag != 0 },
                                        Err(_) => IdleResult::Page { scroll: None, strict: false },
                                    }
                                };
                                let _ = proxy.send_event(Msg::IdleCheck(id, token, result));
                            },
                        );
                        Some(token)
                    } else if !hidden && tab.suspend_after.is_some_and(|d| d>now) {
                        tab.suspend_after.take()
                    } else if hidden && tab.has_media {
                        None
                    } else {
                        if minimized && !tab.loading {
                            let _ = p.set_visible(false);
                        }
                        if tab.loading {
                            Some(now + Duration::from_secs(5))
                        } else if sleep_silent(p) {
                            None
                        } else {
                            Some(now + Duration::from_secs(30))
                        }
                    }
                });
            }
        }
        self.check_memory_watch(now);
        if unloaded_any {
            self.resident_trim_at = Some(now + Duration::from_secs(2));
            self.render();
        }
        self.release_idle_resident_memory(now);
        self.update_video_cache(now);
        let video_hint = self.video_cache_low.and(self.tabs[self.active].video_active_until).filter(|t| *t > now);
        let audio_grace = self.video_cache_low.and(self.tabs[self.active].audio_grace_until).filter(|t| *t > now);
        let snap_tick = self.step_dock_snap();
        self.tabs
            .iter()
            .flat_map(|t| [t.sleep_at, t.warm_until.map(BlankView::deadline), t.idle_unload_at].into_iter().flatten())
            .chain(self.popups.deadline())
            .chain(self.prepare_at)
            .chain(self.listening.deadline())
            .chain(self.park_at)
            .chain(self.tray_verify_at)
            .chain(self.restore_wake_at)
            .chain(self.prune_at)
            .chain(self.startup_cleanup)
            .chain(self.resident_trim_at)
            .chain(self.resize_check_at)
            .chain(self.memory_watch_at)
            .chain(video_hint)
            .chain(audio_grace)
            .chain(self.site_volume.deadline)
            .chain(self.video_progress.deadline)
            .chain(self.video_poll_at)
            .chain(self.recovery.deadline)
            .chain(snap_tick)
            .chain(self.player.as_ref().and_then(|p| p.deadline))
            .min()
            .map(ControlFlow::WaitUntil)
            .unwrap_or(ControlFlow::Wait)
    }
    fn install_link_menu(&self, page: &WebView) -> Result<()> {
        let owner = page.hwnd();
        let env = page.environment().cast::<ICoreWebView2Environment9>()?;
        let mut token = 0;
        unsafe {
            page.webview()
                .cast::<ICoreWebView2_11>()?
                .add_ContextMenuRequested(
                    &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(
                        move |_, args| {
                            let Some(args) = args else { return Ok(()) };
                            let target = args.ContextMenuTarget()?;
                            let mut linked = windows::core::BOOL::default();
                            target.HasLinkUri(&mut linked)?;
                            if !linked.as_bool() {
                                return Ok(());
                            }
                            let mut raw = windows::core::PWSTR::null();
                            target.LinkUri(&mut raw)?;
                            let url = webview2_com::take_pwstr(raw);
                            let Some(clean) = privacy::cleaned_link(&url) else {
                                return Ok(());
                            };
                            let items = args.MenuItems()?;
                            let mut count = 0;
                            items.Count(&mut count)?;
                            let clean_cmd = env.CreateContextMenuItem(
                                windows::core::w!("Copy clean link"),
                                None,
                                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                            )?;
                            let mut clean_token = 0;
                            clean_cmd.add_CustomItemSelected(
                                &webview2_com::CustomItemSelectedEventHandler::create(Box::new(
                                    move |_, _| {
                                        let _ = privacy::copy_to_clipboard(owner, clean.as_str());
                                        Ok(())
                                    },
                                )),
                                &mut clean_token,
                            )?;
                            items.InsertValueAtIndex(count.min(2), &clean_cmd)
                        },
                    )),
                    &mut token,
                )?;
        }
        Ok(())
    }
    // Attach or detach the Tor fingerprinting guard on every open page.
    // Removing it affects future navigations; existing documents are patched
    // until reloaded.
    fn sync_tor_guard(&mut self, on: bool) {
        let scripts = &mut self.tor_scripts;
        let agent = &mut self.tor_user_agent;
        let open: Vec<&Tab> = self
            .tabs
            .iter()
            .chain(self.prepared.iter())
            .chain(self.windows.iter().flat_map(|w|w.tabs.iter().chain(&w.prepared)))
            .collect();
        if on {
            for tab in open {
                if let Some(page) = &tab.page {
                    disguise_tor_page(scripts, agent, tab.id, page);
                }
            }
            for tab in self.popups.pages() {
                if let Some(page) = &tab.page {
                    disguise_tor_page(scripts, agent, tab.id, page);
                }
            }
        } else {
            for tab in open {
                if let Some(page) = &tab.page {
                    restore_tor_page(scripts, agent.as_deref(), tab.id, page);
                }
            }
            for tab in self.popups.pages() {
                if let Some(page) = &tab.page {
                    restore_tor_page(scripts, agent.as_deref(), tab.id, page);
                }
            }
            self.tor_scripts.clear();
            self.tor_user_agent = None;
        }
    }
    fn blocker_enabled(&self) -> bool {
        if self.regular_blocker_pending {
            self.private.as_ref().map_or(self.prefs.ublock, |p| p.blocker.enabled())
        } else {
            self.blocker.enabled()
        }
    }
    fn create_page(&mut self, id: u64, private: bool) -> Result<WebView> {
        let env = if private {
            if self.private.is_none() {
                self.private = Some(profile::PrivateTabs::new(&self.window, &self.prefs)?);
            }
            self.private
                .as_ref()
                .unwrap()
                .blocker
                .anchor()
                .environment()
        } else {
            // An Incognito launch starts with only the private extension.
            // Load and verify the separate regular copy before creating any
            // regular site view, including prewarmed tabs and popups.
            if self.regular_blocker_pending {
                self.blocker.set(self.prefs.ublock)?;
                self.regular_blocker_pending = false;
            }
            self.ui.environment()
        };
        let title = self.proxy.clone();
        let load = self.proxy.clone();
        let perms = self.policy.clone();
        let denied_count = (!private && !self.incognito).then(|| self.counts.denied.clone());
        let media = self.proxy.clone();
        let last_video_hint = std::cell::Cell::new(None::<Instant>);
        let site_script = video_progress::site_script(
            private || self.incognito, self.prefs.saver && self.prefs.save_previews,
        );
        let view = WebViewBuilder::new()
            .with_environment(env)
            .with_profile_name("Sites")
            .with_bounds(self.bounds())
            .with_visible(false)
            .with_focused(false)
            .with_devtools(false)
            .with_general_autofill_enabled(false)
            .with_initialization_script(site_script)
            .with_ipc_handler(move |request| {
                // Site views can send a rate-limited playback hint only. They do not have
                // access to the controls view's commands or to the video progress store.
                if request.body() == "naut-video-active" {
                    let now = Instant::now();
                    if last_video_hint.get().is_none_or(|last| now - last >= Duration::from_secs(4)) {
                        last_video_hint.set(Some(now));
                        let _ = media.send_event(Msg::VideoActivity(id));
                    }
                }
            })
            .with_document_title_changed_handler(move |s| {
                let _ = title.send_event(Msg::Title(id, s));
            })
            .build_as_child(&self.window)?;
        // The generic load handler fetches a URL for both milestones. The
        // event loop already reads the current source after redirects.
        unsafe {
            let core=view.webview();
            let finished=load.clone();
            let mut token=0;
            core.add_ContentLoading(&webview2_com::ContentLoadingEventHandler::create(Box::new(move |_,_|{
                let _=load.send_event(Msg::Loading(id,true));
                Ok(())
            })),&mut token)?;
            core.add_NavigationCompleted(&webview2_com::NavigationCompletedEventHandler::create(Box::new(move |_,_|{
                let _=finished.send_event(Msg::Loading(id,false));
                Ok(())
            })),&mut token)?;
        }
        protocol::install_navigation(&view, self.policy.clone(), private, id, self.proxy.clone())?;
        page_failure::observe(&view, id, self.proxy.clone())?;
        let pending = self.devices.clone();
        let proxy = self.proxy.clone();
        perms.install_permissions(&view, denied_count, move |request| {
            pending.push(id, request, &proxy);
        })?;
        privacy::configure(&view, self.prefs.signals)?;
        downloads::configure_downloads(&view);
        if !private && !self.incognito {
            let _ = self.counts.observe(&view);
        }
        if self.prefs.dark_sites {
            privacy::dark(&view, true)?
        }
        // A reopened tab keeps its id but gets a new view without the guard.
        self.tor_scripts.remove(&id);
        if self.tor.enabled() {
            disguise_tor_page(
                &mut self.tor_scripts,
                &mut self.tor_user_agent,
                id,
                &view,
            );
        }
        view.zoom(self.prefs.zoom as f64 / 100.)?;
        shortcuts(&view, self.proxy.clone(), ShortcutTarget::Tab(id), self.bindings.clone())?;
        self.popups
            .observe(&view, id, self.proxy.clone(), self.gate.clone())?;
        let idm = (!private && !self.incognito).then(|| self.extensions.idm.handoff());
        let winrar = (!private && !self.incognito).then(|| self.winrar.clone());
        self.downloads_for(private).unwrap().observe(
            &view,
            self.proxy.clone(),
            id,
            private,
            idm,
            winrar,
            self.download_protection.clone(),
        )?;
        self.install_link_menu(&view)?;
        if !private {
            self.extensions
                .idm
                .observe_links(&view, self.proxy.clone())?;
            let _ = icons::observe(&view.webview(), id, self.icon_worker.clone());
        }
        unsafe {
            let core = view.webview();
            let audio_view = core.cast::<ICoreWebView2_8>()?;
            audio_view.SetIsMuted(self.muted || self.prefs.master_volume == 0)?;
            let mut token = 0;
            let audio_proxy = self.proxy.clone();
            audio_view.add_IsDocumentPlayingAudioChanged(
                &webview2_com::IsDocumentPlayingAudioChangedEventHandler::create(Box::new(
                    move |sender, _| {
                        let mut playing = windows::core::BOOL::default();
                        if let Some(view) = sender
                            && let Ok(media) = view.cast::<ICoreWebView2_8>()
                            && media.IsDocumentPlayingAudio(&mut playing).is_ok()
                        {
                            let _ = audio_proxy.send_event(Msg::Audio(id, playing.as_bool()));
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
            let dom = self.proxy.clone();
            core.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
                &webview2_com::DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                    let _ = dom.send_event(Msg::Document(id));
                    Ok(())
                })),
                &mut token,
            )?;
            let fs_proxy = self.proxy.clone();
            core.add_ContainsFullScreenElementChanged(
                &ContainsFullScreenElementChangedEventHandler::create(Box::new(
                    move |sender, _| {
                        let mut full = windows::core::BOOL::default();
                        if let Some(view) = sender && view.ContainsFullScreenElement(&mut full).is_ok()
                        {
                            let _ = fs_proxy.send_event(Msg::FullScreen(id, full.as_bool()));
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
            let source = self.proxy.clone();
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, args| {
                    let mut new_document = windows::core::BOOL::default();
                    let same_document = args.is_some_and(|a| {
                        a.IsNewDocument(&mut new_document).is_ok() && !new_document.as_bool()
                    });
                    let _ = source.send_event(Msg::Changed(id, same_document));
                    Ok(())
                })),
                &mut token,
            )?;
            let history = self.proxy.clone();
            core.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                    // SourceChanged already handles the URL, redirects, site
                    // volume and colour. Only refresh navigation controls here.
                    let _ = history.send_event(Msg::HistoryButtons(id));
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(view)
    }
    fn begin_navigation(&mut self, index: usize, mut url: String) -> Result<()> {
        if self.prefs.strip_tracking && let Some(clean) = privacy::cleaned_link(&url) {
            url = clean.into();
        }
        if self.page_fullscreen == Some(self.tabs[index].id) {
            self.exit_page_fullscreen(false);
        }
        if !self.policy.allows(&url)
            || (self.tabs[index].private && self.policy.is_allowed_extension(&url))
        {
            return Err(
                "Address blocked. Check the HTTPS-only setting or enter a web address.".into(),
            );
        }
        let foreground = index == self.active;
        if foreground {
            self.panel.clear();
        }
        // Only Naut-initiated background links reach this path. Web popups
        // retain their own request, including POST bodies and downloads.
        if !foreground
            && self.prefs.saver
            && self.prefs.unload_idle
            && self.tabs[index].url.is_empty()
            && self.tabs[index].page.is_none()
            && privacy::is_web(&url)
        {
            let tab = &mut self.tabs[index];
            tab.volume = self.site_volume.get(&url, tab.private);
            tab.url = url;
            tab.unloaded = true;
            return Ok(());
        }
        let id = self.tabs[index].id;
        let fresh = self.tabs[index].page.is_none();
        if fresh {
            self.tabs[index].history_buttons.set(None);
            let page = self.create_page(id, self.tabs[index].private)?;
            if self.tabs[index].zoom != self.prefs.zoom {
                page.zoom(self.tabs[index].zoom as f64 / 100.)?;
            }
            self.tabs[index].page = Some(page);
            self.tabs[index].pending_dark = None;
            self.tabs[index].pending_zoom = false;
            self.tabs[index].stalled = None;
        }
        if !fresh && self.tabs[index].url != url {
            self.capture_video_progress_tab(index);
        }
        let page = self.tabs[index].page.as_ref().unwrap();
        let level = self.site_volume.get(&url, self.tabs[index].private);
        let master = self.prefs.master_volume;
        // create_page already applies the global mute setting. Only a
        // per-site override can change it on a newly created page.
        // Skip COM setters for ordinary consecutive loads. Restore mute on
        // transitions from a site override, including overridden blank tabs.
        let was_muted=self.muted || master==0 || (!fresh && self.tabs[index].volume==0);
        let needs_mute=self.muted || level==0 || master==0;
        if was_muted != needs_mute || (!fresh && (self.tabs[index].url.is_empty()
            || self.tabs[index].volume!=100 || master!=100)) {
            unsafe {
                page.webview()
                    .cast::<ICoreWebView2_8>()?
                    .SetIsMuted(self.muted || level == 0 || master == 0)?;
            }
        }
        if foreground && !fresh {
            if self.tabs[index].reduced {
                wake(page);
            } else if self.tabs[index].warm_until.is_some() || self.video_cache_low==Some(id) {
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
            }
        }
        page.load_url(&url)?;

        let colour = self.cached_colour(&url);
        let tab = &mut self.tabs[index];
        tab.warm_until = None;
        if foreground {
            tab.reduced = false;
        }
        if tab.is_settings() {
            tab.title.clear();
            tab.opener = None;
        }
        if tab.url != url {
            tab.restore_scroll = None;
            tab.playing = false;
            tab.has_media = false;
            tab.video_active_until = None;
            tab.audio_grace_until = None;
        }
        tab.unloaded = false;
        tab.crashed = false;
        tab.idle_unload_at = None;
        tab.direct_navigation = true;
        tab.awaiting_response = false;
        tab.volume = level;
        tab.url = url;
        tab.colour = colour;
        tab.loading = true;
        let now = Instant::now();
        tab.last_active = now;
        if !foreground && self.prefs.saver {
            tab.sleep_at = Some(now + MEMORY_DELAY);
        }
        Ok(())
    }
    fn navigate(&mut self, url: String) -> Result<()> {
        // Navigation within a visible site keeps the same WebView and bounds.
        // Preserve the full layout path for the first page and all overlays.
        let tab = &self.tabs[self.active];
        let same_view = tab.page.is_some() && privacy::is_web(&tab.url)
            && !tab.reduced && !self.native_active() && self.tray.is_none()
            && self.player.is_none() && self.probe.is_none() && !self.clipped.get()
            && self.extension_panel.is_none() && self.panel.is_empty()
            && !self.is_page_fullscreen() && !self.window.is_minimized()
            && self.resize_check_at.is_none();
        self.begin_navigation(self.active, url)?;
        if same_view {
            self.sync_ui_memory();
        } else {
            self.layout();
        }
        self.focus();
        Ok(())
    }
    fn activate_window(&mut self) {
        if self.tray.is_some() {
            self.restore_window();
        }
        if self.window.is_minimized() {
            self.window.set_minimized(false);
        }
        self.window.set_visible(true);
        unsafe {
            let _ = SetForegroundWindow(self.hwnd());
        }
    }
    fn open_external_url(&mut self, url: String) -> Result<()> {
        if !self.tabs[self.active].private && self.tabs[self.active].url.is_empty() {
            return self.navigate(url);
        }
        let tab = self.fresh_tab();
        let idx = self.tabs.len();
        self.tabs.push(tab);
        self.switch_to(idx, true, Some(url))
    }
    fn save_folder_order(&mut self, order: &[Folder]) -> Result<()> {
        self.writer.order(order)?;
        self.folder_order = order.to_vec();
        self.bookmarks.apply_order(&self.library, order);
        Ok(())
    }
    fn store_library(&mut self, mut library: Library) -> Result<()> {
        library.rebuild_paths();
        let library = std::sync::Arc::new(library);
        let bookmarks = bookmarks::Index::ordered(&library, &self.folder_order);
        let index = self.writer.library(&library, true)?;
        self.writer.icons(bookmarks.origins(&library), &self.shortcut_origins)?;
        self.library = library;
        self.bookmarks = bookmarks;
        self.search_index = index;
        self.revision += 1;
        self.each_frame(|frame| { frame.end_native(); frame.layout(); Ok(()) })?;
        Ok(())
    }
    fn mutate_marks_and_folders<T, F>(&mut self, f: F) -> Result<T>
    where
        F: FnOnce(&mut Library) -> Result<T>,
    {
        // Validate the edit in isolation before publishing it. The previous
        // immutable snapshot may still be finishing its background write.
        let mut scratch = (*self.library).clone();
        let out = f(&mut scratch)?;
        self.store_library(scratch)?;
        Ok(out)
    }
    // Editors and menus can outlive a change in another window. Never use
    // a row number or folder path against a newer library snapshot.
    fn require_library_revision(&self, revision: u64) -> Result<()> {
        if revision != self.revision {
            return Err("The library changed. Reopen the item and try again.".into());
        }
        Ok(())
    }
    fn save_bookmark(&mut self, index: Option<usize>, mark: Bookmark, create: bool, revision: u64) -> Result<()> {
        self.require_library_revision(revision)?;
        self.mutate_marks_and_folders(|lib| {
            if create && let Some((name, parent)) = mark.folder.split_last() {
                lib.folder_change(None, parent.to_vec(), name)?;
            }
            lib.edit_mark(index, mark)
        })
    }
    fn library_rows(&self, kind: &str) -> &[Bookmark] {
        match kind {
            "history" => &self.library.history,
            "tabs" => &self.library.tabs,
            _ => &self.library.marks,
        }
    }
    fn commit_pending_import(&mut self, selection: [bool; 5]) -> Result<()> {
        let logins_target = self.path.with_file_name(logins::NAME);
        self.pending.dedup(&self.library, &logins_target);
        let mut parts = Vec::new();
        let mut lib = (*self.library).clone();
        let before_counts = lib.counts();
        if selection[0] && !self.pending.library.marks.is_empty() {
            let mut merged_icons = icons::Icons::new();
            for dir in &self.pending.icon_sources {
                merged_icons.extend(icons::from_profile(dir, &self.pending.library.marks));
            }
            if !merged_icons.is_empty() {
                let update = icons::index_script(&merged_icons);
                self.icons.write().unwrap().extend(merged_icons);
                self.ui.evaluate_script(&update)?;
            }
        }
        lib.merge(&self.pending.library, [selection[0], selection[1], selection[2]]);
        let after_counts = lib.counts();
        let added_marks = after_counts[0] - before_counts[0];
        let added_hist = after_counts[1] - before_counts[1];
        let added_tabs = after_counts[2] - before_counts[2];
        if added_marks > 0 || added_hist > 0 || added_tabs > 0 {
            self.store_library(lib)?;
        }
        if added_marks > 0 {
            parts.push(format!("{added_marks} bookmarks"));
        }
        if added_hist > 0 {
            parts.push(format!("{added_hist} history"));
        }
        if added_tabs > 0 {
            parts.push(format!("{added_tabs} saved tabs"));
        }
        let mut imported_cookies = 0usize;
        let mut persisted_for_restart = false;
        if selection[3] && !self.pending.cookies.is_empty() {
            match import::inject_cookies(self.blocker.anchor(), &self.pending.cookies) {
                Ok((ok, _)) if ok > 0 => {
                    imported_cookies = ok;
                    parts.push(format!("{ok} cookies"));
                    if !self.saved_profile && !self.incognito {
                        if import::save_pending_cookies(
                            &self.path.with_file_name(import::PENDING_COOKIES),
                            &self.pending.cookies,
                        )
                        .is_ok()
                        {
                            persisted_for_restart = true;
                        }
                        if !self.prefs.remember_sites {
                            self.prefs.remember_sites = true;
                            let _ = self.save_settings();
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    self.warning = format!("Could not import cookies. {e}");
                }
            }
            let _ = self
                .blocker
                .anchor()
                .set_memory_usage_level(wry::MemoryUsageLevel::Low);
            let _ = sleep_silent(self.blocker.anchor());
        }
        if selection[4] && !self.pending.logins.is_empty() {
            match logins::merge_entries(&self.pending.logins, &logins_target) {
                Ok((added, _)) => {
                    if added > 0 {
                        parts.push(format!("{added} logins"));
                    }
                    let (count, sites) = logins::summary(&logins_target);
                    self.login_count = count;
                    self.ui
                        .evaluate_script(&format!("setLoginSites({})", json!(sites)))?;
                }
                Err(e) => {
                    self.warning = format!("Could not save logins. {e}");
                }
            }
        }
        let from = if self.pending.sources.is_empty() {
            String::new()
        } else {
            format!(" from {}", self.pending.sources.join(" + "))
        };
        let app_bound_note = if self.pending.app_bound_cookies > 0 {
            " (Chrome/Edge/Brave cookies are locked by Windows App-Bound Encryption — use Paste cookies or cookies.txt for those.)"
        } else {
            ""
        };
        self.pending.clear();
        self.import_status = if parts.is_empty() {
            format!("Nothing new was imported{from}.{app_bound_note}")
        } else {
            let mut msg = format!("Imported {}{from}.", parts.join(", "));
            if imported_cookies > 0 && persisted_for_restart {
                msg.push_str(" Active now and saved for future launches (\"Keep me signed in\" turned on).");
            } else if imported_cookies > 0 && !self.saved_profile && !self.incognito {
                msg.push_str(" Turn on \"Keep me signed in\" and reopen Naut to keep imported sessions permanently.");
            }
            msg.push_str(app_bound_note);
            msg
        };
        Ok(())
    }
    fn save_settings(&self) -> Result<()> {
        let target = self.path.with_file_name("settings.json");
        save_json(&target, &self.prefs, true)
    }
    fn install_from_store(&mut self, tab: usize, id: String) -> Result<()> {
        if self
            .extensions
            .list()
            .iter()
            .any(|e| e.runtime_id.as_ref() == Some(&id))
        {
            return Err("This extension is already installed.".into());
        }
        let proxy = self.proxy.clone();
        self.ui
            .evaluate_script(&format!("storeProgress({})", json!(id)))?;
        self.store_install = Some((self.tabs[tab].id, id.clone()));
        std::thread::spawn(move || {
            let result = extensions::store::download(&id).map_err(|e| e.to_string());
            let _ = proxy.send_event(Msg::StoreReady(result));
        });
        Ok(())
    }
    // The store's own "Add to Chrome" button was confirmed in tab `source`.
    fn install_requested_by_page(&mut self, source: u64, id: String) -> Result<()> {
        // Any page can start a download, so only trust the store's own listing.
        let tab = self
            .tabs
            .iter()
            .position(|t| {
                t.id == source && extensions::store::listing(&t.url).as_ref() == Some(&id)
            })
            .ok_or("Open the extension's Chrome Web Store page, then choose Add to Naut.")?;
        if self.incognito || self.tabs[tab].private {
            return Err("Extensions can't be added from Incognito. Open this page in a normal tab.".into());
        }
        match &self.store_install {
            None => self.install_from_store(tab, id),
            Some(running) if *running == (source, id) => Ok(()),
            Some(_) => Err("Another extension is still installing. Try again in a moment.".into()),
        }
    }
    fn finish_store_install(
        &mut self,
        source: u64,
        requested: &String,
        result: std::result::Result<extensions::store::Package, String>,
    ) -> Result<Option<extensions::ExtensionInfo>> {
        self.ui.evaluate_script("storeProgress(null)")?;
        if self.tray.is_some()
            || !self.tabs.iter().any(|t| {
                t.id == source
                    && !t.private
                    && extensions::store::listing(&t.url).as_ref() == Some(requested)
            })
        {
            return Ok(None);
        }
        let info = self
            .extensions
            .install_store(self.blocker.anchor(), result?, requested)?;
        self.policy.set_extensions(self.extensions.runtime_ids());
        Ok(Some(info))
    }
    // store_page.js waits for this before the store page shows a result.
    fn report_to_store(&self, source: u64, installed: bool) {
        if let Some(page) = self
            .tabs
            .iter()
            .find(|t| t.id == source)
            .and_then(|t| t.page.as_ref())
        {
            let _ = page.evaluate_script(&format!(
                "dispatchEvent(new CustomEvent('naut-store-result',{{detail:{installed}}}))"
            ));
        }
    }
    fn handle(&mut self, msg: Msg) -> Result<bool> {
        if let Msg::Command(op, arg) = &msg && op == "prepareSite" {
            if let Some((kind, id)) = arg.split_once(':')
                && id.parse::<u64>().ok() == Some(self.tabs[self.active].id)
            {
                match kind {
                    "press" => self.prepare_for_input(true),
                    "input" => self.prepare_for_input(false),
                    "cancel" => self.tabs[self.active].cancel_site_press(),
                    _ => {}
                }
            }
            return Ok(false);
        }
        if let Msg::Command(op,arg)=&msg && op=="nativePlan" {
            self.start_native(arg);
            return Ok(false);
        }
        let select = |op:&str|matches!(op,"select"|"prev"|"next"|"tab1"|"tab2"|"tab3"|"tab4"|"tab5"|"tab6"|"tab7"|"tab8"|"tablast");
        let switching=matches!(&msg,Msg::Shortcut(_,op) if select(op)) || matches!(&msg,Msg::Command(op,_) if select(op));
        if let Msg::HistoryButtons(id)=&msg && let Some(t)=self.tabs.iter().find(|t|t.id==*id){
            t.history_buttons.set(None);
        }
        let passive = match &msg {
            Msg::Command(op,_) if matches!(op.as_str(),"toggleMedia"|"volume")=>true,
            Msg::Colour(id,..) => !self.prefs.match_site || self.tabs[self.active].id != *id,
            Msg::Changed(id,_) | Msg::HistoryButtons(id) => self.tabs[self.active].id != *id || self.native_selection(),
            Msg::Loading(id,_) => self.tabs[self.active].id != *id,
            Msg::LinkStart(_) | Msg::PageStalled(..) | Msg::PageResponded(..) => true,
            Msg::Icon(..) | Msg::InspectorNetwork(..) | Msg::InspectorReport(..) | Msg::Privacy(..) => true,
            Msg::Desktop(token,_) => *token != self.desktop_request,
            _ => false,
        };
        if !switching && !passive && !matches!(&msg, Msg::Title(..)|Msg::Audio(..)|Msg::VideoProgress(..)|Msg::VideoActivity(..)
            |Msg::Listening(..)|Msg::MediaResult(..)|Msg::IdleCheck(..)|Msg::PipProbe(_,_,false)) {
            self.end_native();
        }
        match msg {
            Msg::InWindow(..)|Msg::Landscape(..)=>unreachable!("window loop handles routed events"),
            Msg::StoreRequest(source, id) => {
                if let Err(e) = self.install_requested_by_page(source, id) {
                    self.report_to_store(source, false);
                    return Err(e);
                }
            }
            Msg::StoreReady(result) => {
                let Some((source, requested)) = self.store_install.take() else {
                    return Ok(false);
                };
                let installed = self.finish_store_install(source, &requested, result);
                self.report_to_store(source, matches!(installed, Ok(Some(_))));
                let Some(info) = installed? else {
                    return Ok(false);
                };
                if self.tabs[self.active].id == source && info.action.is_some() {
                    self.open_extension_panel(&info.id)?;
                }
            }
            Msg::TrayQuit => return Ok(true),
            Msg::LibraryError(error) => self.warning = error,
            Msg::TrayOpen => self.restore_window(),
            Msg::PageExited(id, hwnd) => self.page_exited(id, hwnd),
            Msg::PageStalled(id, hwnd) => self.check_stall(id, hwnd),
            Msg::PageResponded(id, token) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
                    && tab.stalled.is_some_and(|(_, at)| at == token)
                {
                    tab.stalled = None;
                }
            }
            Msg::UiCrashed => {
                self.ui_ready = false;
                self.downloads_open = false;
                self.painting.borrow_mut().clear();
                self.allow_ui_load.set(true);
                let _ = self.ui.load_html(&ui_html());
            }
            Msg::ExternalUrl(url) => {
                if !self.ui_ready {
                    if let Some(u) = url {
                        self.pending_external_urls.push(u);
                    }
                    return Ok(false);
                }
                self.activate_window();
                if let Some(u) = url {
                    self.open_external_url(u)?;
                }
            }
            Msg::NewWindow(opener) => self.accept_popup(opener)?,
            Msg::MinVideo(..) => {}
            Msg::TorChanged => {}
            Msg::DevicePrompt => self.display_device_prompt()?,
            Msg::DeviceReset(ok) => {
                if !ok {
                    self.warning = "Could not reset the device permission.".into();
                }
                if ok && !self.tabs[self.active].is_settings() {
                    self.warning = "Permission reset. Reload this page to ask again.".into();
                }
                if self.tabs[self.active].is_settings() && !self.incognito {
                    self.ui.evaluate_script("loadDashboard()")?;
                }
            }
            Msg::Privacy(id, key, data) => {
                if self.tabs[self.active].is_settings() && !self.incognito {
                    self.ui
                        .evaluate_script(&format!("privacyReport({id},'{}',{})", key, data))?;
                }
            }
            Msg::ExtensionUsage(ticket, report) => {
                if !self.incognito {
                    self.ui.evaluate_script(&format!("extensionReport({ticket},{report})"))?;
                }
            }
            Msg::Profiles(id, profiles, exports) => {
                if id == self.scan_id {
                    self.detected = profiles;
                    self.login_exports = exports;
                    let (count, sites) = logins::summary(&self.path.with_file_name(logins::NAME));
                    self.login_count = count;
                    self.ui.evaluate_script(&format!(
                        "showProfiles({},{},{},{})",
                        json!(self.detected),
                        json!(self.login_exports),
                        id,
                        json!(sites)
                    ))?;
                }
            }
            Msg::Player(serial, action) => self.player_action(serial, &action)?,
            Msg::PipProbe(tab_id, serial, has_video) => {
                if self.probe != Some((tab_id, serial)) {
                    return Ok(false);
                }
                self.probe = None;
                if has_video
                    && self.prefs.auto_pip
                    && self.player.is_none()
                    && self.tabs[self.active].id != tab_id
                {
                    if self.start_docked(tab_id).is_err() {
                        self.hide_inactive_tab(tab_id);
                    }
                } else {
                    self.hide_inactive_tab(tab_id);
                }
            }
            Msg::IdleCheck(id, token, result) => {
                if (!self.prefs.saver && self.tray.is_none())
                    || (self.tray.is_none() && self.tabs[self.active].id == id && !self.window.is_minimized())
                    || self.player.as_ref().is_some_and(|p| p.source == id)
                    || self.probe.is_some_and(|(pid, _)| pid == id)
                {
                    return Ok(false);
                }
                let live_count = self
                    .tabs
                    .iter()
                    .filter(|t| t.page.is_some() && !t.url.is_empty())
                    .count();
                let in_tray = self.tray.is_some();
                let can_discard = self.prefs.unload_idle && (in_tray || self.tabs[self.active].id != id);
                let mut unloaded_now = false;
                if let Some(tab) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.sleep_at == Some(token))
                    && !tab.loading
                    && !tab.playing
                    && let Some(page) = &tab.page
                    && silent(page)
                {
                    if tab.keep_music_session() || matches!(result, IdleResult::KeepMedia) {
                        tab.cancel_discard();
                        return Ok(false);
                    }
                    // The media probe also runs when idle unloading is disabled.
                    // In that case it may allow suspension, never disposal.
                    let (scroll, strict) = match result {
                        IdleResult::Page {scroll, strict} if can_discard => (scroll, strict),
                        _ => (None, false),
                    };
                    if self.downloads.transferring(id)
                        || self.private.as_ref().is_some_and(|p| p.downloads.transferring(id))
                    {
                        tab.sleep_at = Some(Instant::now() + Duration::from_secs(10));
                        return Ok(false);
                    }
                    if tab.video_active(Instant::now()) {
                        tab.sleep_at = tab.video_active_until;
                        return Ok(false);
                    }
                    if !in_tray
                        && scroll.is_none()
                        && tab.suspend_after.is_some_and(|d| d > Instant::now())
                    {
                        // An edit, embedded content or media vetoes early disposal.
                        // Leave the page running until the ordinary sleep check.
                        tab.sleep_at = tab.suspend_after.take();
                        return Ok(false);
                    }
                    if strict
                        && scroll.is_some()
                        && tab.direct_navigation
                        && privacy::is_web(&tab.url)
                        && page.url().is_ok_and(|url| url == tab.url)
                        && matches!(page.can_go_back(), Ok(false))
                        && matches!(page.can_go_forward(), Ok(false))
                    {
                        tab.restore_scroll = scroll;
                        tab.page = None;
                        tab.unloaded = true;
                        self.unloaded_origin = tab.heap_scope();
                        unloaded_now = true;
                        if in_tray && self.park_at.is_none() {
                            self.park_at = Some(Instant::now() + Duration::from_secs(1));
                        }
                        tab.playing = false;
                        tab.has_media = false;
                        tab.reduced = false;
                        tab.sleep_at = None;
                        tab.idle_unload_at = None;
                    } else if in_tray && tab.has_media || sleep_silent(page) {
                        tab.sleep_at = None;
                        if scroll.is_some() && privacy::is_web(&tab.url) && !(in_tray && tab.has_media) {
                            tab.restore_scroll = scroll;
                            let grace = if in_tray {
                                15
                            } else if live_count >= 4 {
                                6
                            } else if live_count == 3 {
                                12
                            } else {
                                40
                            };
                            tab.idle_unload_at = Some(Instant::now() + Duration::from_secs(grace));
                        }
                    }
                }
                if unloaded_now {
                    self.resident_trim_at = Some(Instant::now() + Duration::from_secs(2));
                }
            }
            Msg::FullScreen(id, true) => self.enter_page_fullscreen(id),
            Msg::FullScreen(id, false) => {
                if self.page_fullscreen == Some(id) {
                    self.exit_page_fullscreen(false);
                }
            }
            Msg::InspectorAction(token, action, value) => self.inspector_action(token, &action, value)?,
            Msg::InspectorReport(token, kind, value) => self.inspector_report(token, kind, value),
            Msg::InspectorNetwork(token) => self.flush_inspector(token),
            Msg::DownloadBlocked => {
                self.warning = "Download blocked. This file type could run software or scripts.".into();
            }
            Msg::UpdateState(info) => {
                let was_dismissed = self.update.dismissed && self.update.version == info.version;
                self.update = info;
                if was_dismissed && self.update.phase == "available" {
                    self.update.dismissed = true;
                }
            }
            Msg::UpdateReady(exe) => {
                if !self.incognito && (self.prefs.recover_tabs || self.prefs.startup_restore) {
                    let _ = self.recovery.save(&self.tabs, self.active, true);
                }
                self.update_relaunch = Some(exe);
                return Ok(true);
            }
            Msg::DownloadUpdated => {
                self.downloads.release_finished();
                if let Some(private) = &self.private {
                    private.downloads.release_finished();
                }
                if let Some(list) = self.downloads_for(self.tabs[self.active].private) {
                    if self.downloads_open { let _ = list.update(&self.ui,""); }
                    else { let _ = list.update_ring(&self.ui); }
                }
            }
            Msg::Listening(id, token) => self.release_music_memory(id, token),
            Msg::Audio(id, playing) => {
                let mut capture_idx = None;
                let mut poll = false;
                if let Some((idx, tab)) = self.tabs.iter_mut().enumerate().find(|(_, t)| t.id == id && t.page.is_some())
                {
                    // Keep the same cache policy through brief seeks and track
                    // transitions. Never extend playback or suppress a pause.
                    if playing {
                        tab.audio_grace_until = None;
                    } else if tab.playing && self.video_cache_low == Some(id) && !tab.loading {
                        tab.audio_grace_until = Some(Instant::now() + Duration::from_secs(5));
                    }
                    tab.playing = playing;
                    if playing {
                        tab.has_media = true;
                        tab.cancel_discard();
                        if !tab.private {
                            poll = true;
                        }
                    } else {
                        if !tab.private {
                            capture_idx = Some(idx);
                        }
                        if self.prefs.saver || self.tray.is_some() {
                            // Leave time for track transitions and buffering.
                            tab.sleep_at = Some(Instant::now() + Duration::from_secs(30));
                        }
                    }
                }
                self.update_video_cache(Instant::now());
                if poll {
                    self.schedule_video_poll();
                }
                if let Some(idx) = capture_idx {
                    self.capture_video_progress_tab(idx);
                }
            }
            Msg::VideoActivity(id) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.page.is_some()) {
                    tab.video_active_until = Some(Instant::now() + VIDEO_ACTIVITY_LIFETIME);
                    self.update_video_cache(Instant::now());
                    self.schedule_video_poll();
                }
            }
            Msg::VideoProgress(url, time, duration, ended) => {
                if !self.incognito && self.prefs.resume_video {
                    self.video_progress.record(&url, time, duration, ended);
                }
            }
            Msg::MediaResult(id, state) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.page.is_some()) {
                    match state.as_str() {
                        "playing" => {
                            tab.playing = true;
                            tab.has_media = true;
                            tab.cancel_discard();
                        }
                        "paused" => {
                            tab.playing = false;
                        }
                        "none" => {
                            tab.playing = false;
                            tab.has_media = false;
                        }
                        _ => {}
                    }
                }
            }
            Msg::HistoryButtons(_) => {} // The next visible frame lazily reads the invalidated pair.
            Msg::LinkStart(id) => {
                let tab = &mut self.tabs[self.active];
                if tab.id == id && !tab.loading && !tab.unloaded && tab.page.is_some() {
                    tab.awaiting_response = true;
                    tab.loading = true;
                    self.update_video_cache(Instant::now());
                }
            }
            Msg::Document(id) => {
                self.commit_popup(id)?;
                let mut resume_idx = None;
                if let Some((idx, tab)) = self.tabs.iter().enumerate().find(|(_, t)| t.id == id) {
                    if !self.incognito && !tab.unloaded {
                        self.recent.visit(tab);
                        if !tab.private {
                            resume_idx = Some(idx);
                        }
                        if !tab.private
                            && let Some(view) = tab.page.as_ref()
                            && let Some(site) = icons::origin(&tab.url)
                            && self.shortcut_origins.contains(&site)
                            && !matches!(site.as_str(), "https://discord.com" | "https://fmhy.net")
                            && self
                                .icons
                                .read().unwrap()
                                .get(&site)
                                .is_none_or(|v| icons::resolution(v) < 96)
                        {
                            icons::shortcut(view, id, site, self.icon_worker.clone());
                        }
                    }
                    if tab.volume != 100 || self.prefs.master_volume != 100 {
                        let _ = tab.adjust_volume(self.muted, self.prefs.master_volume);
                    }
                    if self.prefs.strip_tracking
                        && let Some(view) = tab.page.as_ref()
                        && let Some(clean_suffix) = privacy::clean_path_suffix(&tab.url)
                    {
                        let _ = view.evaluate_script(&format!(
                            "try{{history.replaceState(history.state,'',{})}}catch{{}}",
                            json!(clean_suffix)
                        ));
                    }
                }
                if let Some(idx) = resume_idx {
                    self.maybe_resume_video(idx);
                    self.schedule_video_poll();
                }
                if self.tabs[self.active].id == id {
                    if !self.tabs[self.active].loading {
                        self.sample_colour();
                    }
                    if !self.prefs.saver {
                        self.schedule_prewarm(Duration::from_millis(250));
                    }
                }
            }
            Msg::Colour(id, url, colour) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id && t.url == url)
                    && !t.private
                    && let Some(colour) = colour
                {
                    if let Some(site) = icons::origin(&url) {
                        if self.colours.len() >= 256 {
                            self.colours.clear();
                        }
                        self.colours.insert(site, colour.clone());
                    }
                    t.colour = Some(colour);
                }
            }
            Msg::Shortcut(id, op) => {
                if self.tabs[self.active].id == id {
                    // Focus the address bar before the next keystroke. A second
                    // queued command can put a fast Ctrl+V back in the site.
                    if op=="close" {
                        return self.handle(Msg::Command(op.into(), id.to_string()));
                    }
                    if matches!(op, "address" | "bookmark") || select(op) {
                        return self.handle(Msg::Command(op.into(), String::new()));
                    }
                    self.window_command(op, "");
                }
            }
            Msg::Icon(id, site, icon) => {
                let valid = self.tabs.iter().any(|t| {
                    t.id == id
                        && t.page
                            .as_ref()
                            .and_then(|p| p.url().ok())
                            .and_then(|url| icons::origin(&url))
                            == Some(site.clone())
                });
                if valid && self.icons.read().unwrap().get(&site) != Some(&icon) {
                    let shortcut = self.shortcut_origins.contains(&site);
                    if shortcut
                        && self
                            .icons
                            .read().unwrap()
                            .get(&site)
                            .is_some_and(|old| icons::resolution(old) > icons::resolution(&icon))
                    {
                        return Ok(false);
                    }
                    if self.icons.read().unwrap().len() > 5000 {
                        return Ok(false);
                    }
                    self.icons.write().unwrap().insert(site.clone(), icon);
                    let origins = self.bookmarks.origins(&self.library);
                    if shortcut || origins.contains(&site) {
                        self.writer.icons(origins, &self.shortcut_origins)?;
                    }
                    if self.tray.is_none() && !self.native_active() {
                        self.ui
                            .evaluate_script(&format!("setIcons({})", json!([site])))?;
                    } else {
                        self.deferred_icons.borrow_mut().insert(site.clone());
                        if self.native_active() && !self.repaint_native_icon(&site) {
                            self.end_native();
                        }
                    }
                }
            }
            Msg::Desktop(token, desktop) => {
                if self.tray.is_none() && token == self.desktop_request {
                    let info = desktop.info();
                    *self.desktop.lock().unwrap() = *desktop;
                    self.ui.evaluate_script(&format!("desktopReady({info})"))?;
                }
            }
            Msg::Video(result) => {
                self.processing = false;
                let file = result?;
                file.persist(self.path.with_file_name(desktop::VIDEO))?;
                self.video += 1;
                self.prefs.wallpaper = "Video".into();
                self.save_settings()?;
            }
            Msg::Picture(result) => {
                self.processing = false;
                let file = result?;
                file.persist(self.path.with_file_name(wallpaper::NAME))?;
                self.picture += 1;
                self.prefs.wallpaper = "Picture".into();
                self.save_settings()?;
            }
            Msg::Command(op, arg) => {
                // A timer belongs to the notice that started it. Do not let
                // an older dismissal close a new message or an open menu.
                if op == "clear" {
                    if self.warning == arg { self.warning.clear(); }
                    return Ok(false);
                }
                if op=="nativeHover"{return Ok(false)}
                if op=="nativeTool"{
                    let (ticket,index,kind):(u64,usize,String)=serde_json::from_str(&arg)?;
                    self.ui.evaluate_script(&format!("window.nativeButton?.({ticket},{index},{})",json!(kind)))?;
                    return Ok(false)
                }
                if op=="nativeTabMenu"{
                    let id=arg.parse::<u64>()?;
                    self.ui.evaluate_script(&format!("slots.get({id})?.firstChild.dispatchEvent(new MouseEvent('contextmenu',{{bubbles:true,cancelable:true,button:2}}))"))?;
                    return Ok(false)
                }
                if op=="nativeWheel"{
                    let (id,delta):(u64,i32)=serde_json::from_str(&arg)?;
                    self.ui.evaluate_script(&format!("slots.get({id})?.dispatchEvent(new WheelEvent('wheel',{{bubbles:true,deltaY:{delta}}}))"))?;
                    return Ok(false)
                }
                if op == "bookmarkPreview" {
                    self.ui.evaluate_script(&bookmark_drop::reply(&arg)?)?;
                    return Ok(false);
                }
                if op == "settingIndex" {
                    self.setting_index.load(&arg)?;
                    return Ok(false);
                }
                if op == "findSetting" {
                    self.ui.evaluate_script(&self.setting_index.reply(&arg)?)?;
                    return Ok(false);
                }
                if op == "desktopScan" {
                    if self.tray.is_some() {
                        return Ok(false);
                    }
                    let requested = self.prefs.desktop_source.clone();
                    if self.prefs.wallpaper == "Desktop" || self.tabs[self.active].is_settings() {
                        let monitor = self
                            .window
                            .current_monitor()
                            .and_then(|m| {
                                if self.window.primary_monitor() == Some(m.clone()) {
                                    Some(0)
                                } else {
                                    self.window
                                        .available_monitors()
                                        .filter(|a| {
                                            Some(a) != self.window.primary_monitor().as_ref()
                                        })
                                        .position(|a| a == m)
                                        .map(|i| i + 1)
                                }
                            })
                            .unwrap_or(0);
                        self.desktop_request += 1;
                        let token = self.desktop_request;
                        let proxy = self.replies();
                        std::thread::spawn(move || {
                            let _ = proxy.send_event(Msg::Desktop(
                                token,
                                Box::new(desktop::scan(&requested, monitor)),
                            ));
                        });
                    }
                    return Ok(false);
                }
                if op == "downloadStarted" {
                    let (source, private, id, name, total): (u64, bool, u64, String, i64) =
                        serde_json::from_str(&arg)?;
                    if let Some(view) = self.popups.take_download(source)
                        && let Some(list) = self.downloads_for(private)
                    {
                        list.hold_popup(source, view);
                    }
                    if self.tabs[self.active].private == private {
                        self.ui.evaluate_script(&format!(
                            "downloadStarted({},{},{})",
                            id,
                            json!(name),
                            total
                        ))?;
                    }
                    return Ok(false);
                }
                if op=="downloadMenu" {
                    self.downloads_open=arg=="open";
                    if self.downloads_open { return Ok(false); }
                }
                if op=="downloadProgress"||op=="downloadMenu" {
                    if let Some(list)=self.downloads_for(self.tabs[self.active].private){
                        list.update_ring(&self.ui)?;
                    }else{self.ui.evaluate_script("updateDownloadRing(null)")?}
                    return Ok(false)
                }
                if op == "downloadList" {
                    if self.prefs.auto_clear_downloads_days > 0 {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs();
                        let max_age = privacy::days_to_secs(self.prefs.auto_clear_downloads_days);
                        if let Some(list) = self.downloads_for(self.tabs[self.active].private) {
                            list.prune_older_than(now, max_age);
                        }
                    }
                    if let Some(list) = self.downloads_for(self.tabs[self.active].private) {
                        list.update(&self.ui, &arg)?;
                    } else {
                        self.ui.evaluate_script("updateDownloads([])")?;
                    }
                    return Ok(false);
                }
                if op == "deviceDecision" {
                    let (token, decision) = serde_json::from_str(&arg)?;
                    self.answer_device(token, decision);
                    return Ok(false);
                }
                if op == "protocolDecision" {
                    let (token, allow): (u64, bool) = serde_json::from_str(&arg)?;
                    self.answer_protocol(token, allow)?;
                    return Ok(false);
                }
                if op == "popupBounds" {
                    let raw: Vec<Vec<i32>> = serde_json::from_str(&arg)?;
                    let rects: Vec<[i32; 5]> = raw
                        .into_iter()
                        .filter_map(|v| match v.as_slice() {
                            [a, b, c, d] => Some([*a, *b, *c, *d, 0]),
                            [a, b, c, d, r] => Some([*a, *b, *c, *d, *r]),
                            _ => None,
                        })
                        .collect();
                    self.menu_region(&rects);
                    return Ok(false);
                }
                if self.clipped.get()
                    && !matches!(
                        op.as_str(),
                        "folderLinks"
                            | "bookmark"
                            | "quickBookmarkSave"
                            | "editEntry"
                            | "suggest"
                            | "catalog"
                            | "rows"
                            | "bookmarkDrop"
                            | "masterVolume"
                            | "mute"
                            | "downloads"
                            | "quickToggle"
                            | "zoomin"
                            | "zoomout"
                            | "zoomreset"
                    )
                {
                    self.menu_region(&[]);
                    self.ui.evaluate_script("closeMenu()")?;
                }
                self.warning.clear();
                let current = self.active;
                let n = self.tabs.len();
                match op.as_str() {
                    "ready" => {
                        self.ui_ready = true;
                        self.painting.borrow_mut().clear();
                        let index = icons::index_script(&self.icons.read().unwrap());
                        self.ui.evaluate_script(&index)?;
                        if !std::mem::take(&mut self.startup) {
                            self.select_tab(self.active, false);
                            self.schedule_video_poll();
                            return Ok(false);
                        }
                        // The launch URL may already be loading in the first
                        // view. Avoid a second layout and focus change.
                        if self.tabs[0].page.is_none() { self.select(0); }
                        self.warning = std::mem::take(&mut self.init_error);
                        if let Some(token) = self.resume_token.take()
                            && let Some(index) = self.recovery.index_of(&token)
                        {
                            self.restore_session(index)?;
                        } else if !self.incognito
                            && self.prefs.startup_restore
                            && !self.recovery.is_empty()
                        {
                            let _ = self.restore_session(0);
                        }
                        if let Some(url) = self.launch_url.take() {
                            self.open_external_url(url)?;
                        }
                        for url in std::mem::take(&mut self.pending_external_urls) {
                            self.open_external_url(url)?;
                        }
                    }
                    "defaultBrowser" if !self.incognito && self.tabs[current].is_settings() => {
                        default_browser::settings()?
                    }
                    "storeInstall"
                        if !self.incognito
                            && !self.tabs[current].private
                            && self.store_install.is_none() =>
                    {
                        let id = extensions::store::listing(&self.tabs[current].url)
                            .filter(|id| *id == arg)
                            .ok_or("The store listing changed. Choose Add to Naut again.")?;
                        self.install_from_store(current, id)?;
                    }
                    "restoreSession" | "forgetSession"
                        if !self.incognito
                            && (self.prefs.recover_tabs || self.prefs.startup_restore)
                            && (self.tabs[current].is_settings()
                                || (!self.tabs[current].private
                                    && self.tabs[current].url.is_empty())) =>
                    {
                        let Some(index) = self.recovery.action_index(arg.parse()?) else {
                            return Ok(false);
                        };
                        if op == "restoreSession" {
                            self.restore_session(index)?
                        } else {
                            self.forget_session(index)?
                        }
                    }
                    "resetSiteDevice" => {
                        let (id, site, device): (u64, String, String) = serde_json::from_str(&arg)?;
                        if self.tabs[current].id == id
                            && let Some(page) = self.page()
                            && page.url().ok().and_then(|u| icons::origin(&u)) == Some(site.clone())
                        {
                            privacy::reset_device(page, &site, &device, self.replies())?;
                        }
                    }
                    "resetDevice" if self.tabs[current].is_settings() && !self.incognito => {
                        let (origin, device): (String, String) = serde_json::from_str(&arg)?;
                        privacy::reset_device(
                            self.blocker.anchor(),
                            &origin,
                            &device,
                            self.replies(),
                        )?;
                    }
                    "privacyReport" if self.tabs[current].is_settings() && !self.incognito => {
                        let id = arg.parse::<u64>()?;
                        self.ui.evaluate_script(&format!(
                            "privacyReport({id},'counts',{})",
                            self.counts.snapshot()
                        ))?;
                        let origin = self
                            .settings_source()
                            .and_then(|tab| icons::origin(&tab.url));
                        unsafe {
                            if let Ok(core) = self.blocker.anchor().webview().cast::<ICoreWebView2_3>() {
                                let _ = core.Resume();
                            }
                        }
                        dashboard::inspect(self.blocker.anchor(), self.replies(), id, origin);
                    }
                    "exit" => unsafe {
                        PostMessageW(Some(self.hwnd()), WM_CLOSE, Default::default(), Default::default())?;
                    },
                    "quit" => return Ok(true),
                    "min" => self.window.set_minimized(true),
                    "max" => {
                        if self.window.fullscreen().is_some() || !resize::toggle_maximize(self.hwnd()) {
                            self.window.set_maximized(!self.window.is_maximized());
                        }
                        self.schedule_resize_check();
                    }
                    "drag" | "resize" => {
                        if self.window.fullscreen().is_none() {
                            let edge = (op == "resize").then_some(arg.as_str());
                            let origin = if edge.is_none() {
                                Some(serde_json::from_str::<[i32; 2]>(&arg)?)
                            } else {
                                None
                            };
                            resize::begin_frame_drag(self.hwnd(), edge, origin)?;
                        }
                    }
                    "httpblocked" => return Err("HTTP link blocked by HTTPS-only mode.".into()),
                    "chooseVideo" if !self.processing && self.tabs[current].is_settings() => {
                        if let Some(source) = rfd::FileDialog::new()
                            .set_parent(&self.window)
                            .set_title("Choose an animated wallpaper")
                            .add_filter("Videos", &["mp4", "webm"])
                            .pick_file()
                        {
                            self.processing = true;
                            let data = self.path.parent().unwrap().to_owned();
                            let proxy = self.proxy.clone();
                            std::thread::spawn(move || {
                                let result = desktop::prepare(&source, &data)
                                    .map_err(|e| format!("Could not save wallpaper. {e}"));
                                let _ = proxy.send_event(Msg::Video(result));
                            });
                        }
                    }
                    "removeVideo" if !self.processing && self.tabs[current].is_settings() => {
                        let path = self.path.with_file_name(desktop::VIDEO);
                        if path.try_exists()? {
                            fs::remove_file(path)?
                        }
                        self.video = 0;
                        if self.prefs.wallpaper == "Video" {
                            self.prefs.wallpaper = Settings::default().wallpaper;
                            self.save_settings()?;
                        }
                    }
                    "chooseSound" if self.tabs[current].is_settings() => {
                        if let Some(source) = rfd::FileDialog::new().set_parent(&self.window)
                            .set_title("Choose a short interface sound")
                            .add_filter("PCM WAV audio", &["wav"])
                            .pick_file()
                        {
                            ui_sound::install(&source, &self.path.with_file_name(ui_sound::FILE))?;
                            self.sound = self.sound.saturating_add(1).max(1);
                            self.prefs.tone = "Custom".into();
                            self.save_settings()?;
                        }
                    }
                    "removeSound" if self.tabs[current].is_settings() => {
                        let file = self.path.with_file_name(ui_sound::FILE);
                        if file.try_exists()? { fs::remove_file(file)?; }
                        self.sound = 0;
                        if self.prefs.tone == "Custom" {
                            self.prefs.tone = Settings::default().tone;
                            self.save_settings()?;
                        }
                    }
                    "choosePicture" if !self.processing && self.tabs[current].is_settings() => {
                        if let Some(source) = rfd::FileDialog::new()
                            .set_parent(&self.window)
                            .set_title("Choose a new tab background")
                            .add_filter("Pictures", &["jpg", "jpeg", "png", "webp"])
                            .pick_file()
                        {
                            self.processing = true;
                            let data = self.path.parent().unwrap().to_owned();
                            let proxy = self.proxy.clone();
                            std::thread::spawn(move || {
                                let result = wallpaper::prepare(&source, &data)
                                    .map_err(|e| format!("Could not load this picture. {e}"));
                                let _ = proxy.send_event(Msg::Picture(result));
                            });
                        }
                    }
                    "removePicture" if !self.processing && self.tabs[current].is_settings() => {
                        match fs::remove_file(self.path.with_file_name(wallpaper::NAME)) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                return Err(e.into());
                            }
                            _ => {}
                        }
                        self.picture = 0;
                        if self.prefs.wallpaper == "Picture" {
                            self.prefs.wallpaper = Settings::default().wallpaper;
                            self.save_settings()?;
                        }
                    }
                    "loginImport" if self.tabs[current].is_settings() => {
                        let path = if arg.is_empty() {
                            rfd::FileDialog::new()
                                .set_parent(&self.window)
                                .set_title("Choose a password CSV exported from your browser")
                                .add_filter("Password CSV", &["csv"])
                                .pick_file()
                        } else {
                            let (id, index): (u64, usize) = serde_json::from_str(&arg)?;
                            let selected=self.login_exports.get(index).filter(|_|id==self.scan_id)
                                .and_then(detection::LoginExport::selected_path).ok_or("The selected export changed. Refresh Import and select it again.")?;
                            Some(selected.to_owned())
                        };
                        if let Some(path) = path {
                            let target = self.path.with_file_name(logins::NAME);
                            let status = logins::import(&path, &target)
                                .unwrap_or_else(|_|"Could not import. Choose a valid password CSV under 8 MB. Existing logins were kept.".into());
                            let (count, sites) = logins::summary(&target);
                            self.login_count = count;
                            self.ui.evaluate_script(&format!(
                                "setLoginSites({});loginStatus({})",
                                json!(sites),
                                json!(status)
                            ))?;
                        }
                    }
                    "showLogin" if self.tabs[current].is_settings() => {
                        let (url, index) = if let Ok((site, idx)) =
                            serde_json::from_str::<(String, usize)>(&arg)
                        {
                            (site, idx)
                        } else {
                            let url = self
                                .settings_source()
                                .and_then(|t| {
                                    let live = t.page.as_ref()?.url().ok()?;
                                    (live == t.url).then_some(live)
                                })
                                .unwrap_or_default();
                            (url, arg.parse()?)
                        };
                        match logins::show(&self.path.with_file_name(logins::NAME), &url, index) {
                            Ok(script) => self.ui.evaluate_script(&script)?,
                            Err(_) => self.ui.evaluate_script("loginStatus('No accessible login for this exact site. Choose a saved site or open the sign-in address first.')")?,
                        }
                    }
                    "clearLogins" if self.tabs[current].is_settings() => {
                        let target = self.path.with_file_name(logins::NAME);
                        if target.try_exists()? {
                            fs::remove_file(target)?;
                        }
                        self.login_count = 0;
                        self.ui.evaluate_script(
                            "setLoginSites([]);loginStatus('Imported logins removed from Naut.')",
                        )?;
                    }
                    "detectProfiles" if self.tabs[current].is_settings() => {
                        let folder = if arg == "custom" {
                            let Some(path) = rfd::FileDialog::new()
                                .set_parent(&self.window)
                                .set_title(
                                    "Choose a profile, browser data or portable browser folder",
                                )
                                .pick_folder()
                            else {
                                return Ok(false);
                            };
                            self.ui.evaluate_script("scanningProfiles()")?;
                            Some(path)
                        } else {
                            None
                        };
                        self.scan_id += 1;
                        let id = self.scan_id;
                        let proxy = self.replies();
                        std::thread::spawn(move || {
                            let profiles = folder
                                .as_deref()
                                .map_or_else(detection::discover, detection::custom);
                            let exports = detection::login_exports();
                            let _ = proxy.send_event(Msg::Profiles(id, profiles, exports));
                        });
                    }
                    "pick" if self.tabs[current].is_settings() => {
                        let logins_target = self.path.with_file_name(logins::NAME);
                        if let Some(password) = arg.strip_prefix("unlock:") {
                            let existing_sources = self.pending.source_paths.clone();
                            self.pending.clear();
                            for (label, path) in existing_sources {
                                if let Err(e) = self.pending.stage(
                                    Some(&label),
                                    &path,
                                    &self.library,
                                    &logins_target,
                                    password,
                                ) {
                                    self.pending.notes.push(format!("{label}: {e}"));
                                }
                            }
                            if !self.pending.needs_password && !self.pending.is_empty() {
                                self.commit_pending_import([true, true, true, true, true])?;
                            } else {
                                self.import_status = self.pending.status_message();
                            }
                        } else {
                            let stack = arg.starts_with("add_");
                            let mode = arg.strip_prefix("add_").unwrap_or(&arg);
                            let dialog = rfd::FileDialog::new().set_parent(&self.window);
                            let mut batch: Vec<(Option<String>, PathBuf)> = Vec::new();
                            if let Some(rest) = mode.strip_prefix("detected:") {
                                let indices: Vec<usize> = if rest.starts_with('[') {
                                    serde_json::from_str(rest)?
                                } else {
                                    vec![rest.parse::<usize>()?]
                                };
                                for idx in indices {
                                    let profile = self
                                        .detected
                                        .get(idx)
                                        .ok_or("Please refresh detected profiles.")?;
                                    batch.push((
                                        Some(format!("{} · {}", profile.browser, profile.name)),
                                        profile.path.clone(),
                                    ));
                                }
                            } else if mode == "folder" {
                                if let Some(path) = dialog
                                    .set_title("Choose a browser profile folder")
                                    .pick_folder()
                                {
                                    let label = self
                                        .detected
                                        .iter()
                                        .find(|p| p.path == path)
                                        .map(|p| format!("{} · {}", p.browser, p.name));
                                    batch.push((label, path));
                                }
                            } else if let Some(path) = dialog
                                .set_title("Choose a bookmarks, history, tabs, cookies or passwords export")
                                .add_filter(
                                    "Browser exports",
                                    &["html", "htm", "json", "jsonlz4", "csv", "txt", "sqlite"],
                                )
                                .add_filter("All files", &["*"])
                                .pick_file()
                            {
                                batch.push((None, path));
                            }
                            if !batch.is_empty() {
                                if !stack {
                                    self.pending.clear();
                                }
                                let mut last_err = None;
                                for (label, path) in batch {
                                    if let Err(e) = self.pending.stage(
                                        label.as_deref(),
                                        &path,
                                        &self.library,
                                        &logins_target,
                                        "",
                                    ) {
                                        last_err = Some(e.to_string());
                                    }
                                }
                                self.import_status = if let Some(err) = last_err
                                    && self.pending.is_empty()
                                {
                                    format!("Import failed. {err}")
                                } else {
                                    self.pending.status_message()
                                };
                            }
                        }
                    }
                    "quickImport" if self.tabs[current].is_settings() => {
                        #[derive(Deserialize)]
                        struct QuickReq {
                            indices: Vec<usize>,
                            selection: [bool; 5],
                        }
                        let req: QuickReq = serde_json::from_str(&arg)?;
                        if req.indices.is_empty() || !req.selection.iter().any(|&b| b) {
                            return Ok(false);
                        }
                        let logins_target = self.path.with_file_name(logins::NAME);
                        self.pending.clear();
                        let mut last_err = None;
                        for idx in req.indices {
                            let profile = self
                                .detected
                                .get(idx)
                                .ok_or("Please refresh the browser list.")?;
                            let label = format!("{} · {}", profile.browser, profile.name);
                            let path = profile.path.clone();
                            if let Err(e) = self.pending.stage(
                                Some(&label),
                                &path,
                                &self.library,
                                &logins_target,
                                "",
                            ) {
                                last_err = Some(e.to_string());
                            }
                        }
                        if self.pending.needs_password && req.selection[4] {
                            self.import_status = self.pending.status_message();
                        } else if self.pending.is_empty() {
                            self.import_status = if let Some(err) = last_err {
                                format!("Import failed. {err}")
                            } else {
                                self.pending.status_message()
                            };
                        } else {
                            self.commit_pending_import(req.selection)?;
                        }
                    }
                    "pasteCookies" if self.tabs[current].is_settings() => {
                        if arg.len() > 16 * 1024 * 1024 {
                            return Err("Pasted cookie data exceeds 16 MB.".into());
                        }
                        let logins_target = self.path.with_file_name(logins::NAME);
                        self.pending.clear();
                        match self
                            .pending
                            .stage_cookie_text(&arg, &self.library, &logins_target)
                        {
                            Ok(_) => self.commit_pending_import([false, false, false, true, false])?,
                            Err(e) => self.import_status = format!("Import failed. {e}"),
                        }
                    }
                    "cancel_import" => {
                        self.pending.clear();
                        self.import_status.clear();
                    }
                    "import" => {
                        let selection: [bool; 5] =
                            if let Ok(sel5) = serde_json::from_str::<[bool; 5]>(&arg) {
                                sel5
                            } else {
                                let sel3: [bool; 3] = serde_json::from_str(&arg)?;
                                [sel3[0], sel3[1], sel3[2], false, false]
                            };
                        self.commit_pending_import(selection)?;
                    }
                    "library" => {
                        self.panel = "bookmarks".into();
                        self.layout();
                        self.ui.focus()?;
                    }
                    "rows" => {
                        let (kind, query, page, folder): (String, String, usize, Folder) =
                            serde_json::from_str(&arg)?;
                        if kind=="marks" && query.is_empty() {
                            let (batch,more,children)=self.bookmarks.page(&self.library,&folder,page);
                            let data=serde_json::to_string(&(kind,query,page,batch,more,folder,children,self.revision))?;
                            self.ui.evaluate_script(&format!("showRows({data})"))?;
                            return Ok(false);
                        }
                        let search = query.to_lowercase();
                        let mut matches = self
                            .library_rows(&kind)
                            .iter()
                            .enumerate()
                            .filter(|(_, m)| {
                                (search.is_empty() && (kind != "marks" || m.folder == folder))
                                    || (!search.is_empty()
                                        && (m.title.to_lowercase().contains(&search)
                                            || m.url.to_lowercase().contains(&search)))
                            })
                            .skip(page.saturating_mul(50));
                        let batch = matches.by_ref().take(50).collect::<Vec<_>>();
                        self.ui.evaluate_script(&format!(
                            "showRows({})",
                            json!([kind, query, page, batch, matches.next().is_some(), folder, [], self.revision])
                        ))?;
                        return Ok(false);
                    }
                    "undoBookmark" => self.undo_deletion(arg.parse()?)?,
                    "forget" => {
                        let (kind, i, revision): (String, usize, u64) = serde_json::from_str(&arg)?;
                        self.require_library_revision(revision)?;
                        let mut lib = (*self.library).clone();
                        let list = match kind.as_str() {
                            "tabs" => std::sync::Arc::make_mut(&mut lib.tabs),
                            "history" => std::sync::Arc::make_mut(&mut lib.history),
                            "marks" => &mut lib.marks,
                            _ => return Ok(false),
                        };
                        if i < list.len() {
                            let deleted = list.remove(i);
                            self.store_library(lib)?;
                            if kind == "marks" {
                                self.remember_deletion(bookmark_undo::Deletion::mark(i, deleted));
                            }
                        }
                    }
                    "clear_imported" => {
                        let mut lib = (*self.library).clone();
                        lib.history = Default::default();
                        lib.tabs = Default::default();
                        self.store_library(lib)?;
                        self.import_status =
                            "Imported history and saved tabs cleared. Bookmarks kept.".into();
                    }
                    "settings" | "reset" | "quickToggle" => {
                        let prefs: Settings = match op.as_str() {
                            "reset" => Settings::default(),
                            // Apply successive clicks to the latest saved state, even
                            // if the previous render hasn't reached the toolbar yet.
                            "quickToggle" => {
                                let mut next = self.prefs.clone();
                                match arg.as_str() {
                                    "ublock" => next.ublock = !self.blocker_enabled(),
                                    "idm"
                                        if !self.tabs[current].private
                                            && !self.incognito
                                            && self.extensions.idm.available()
                                            && !self.prefs.protect_downloads =>
                                    {
                                        next.idm = !self.extensions.idm.enabled()
                                    }
                                    "saver" => next.saver = !next.saver,
                                    "dark_sites" => next.dark_sites = !next.dark_sites,
                                    "wallpaper_saver" => {
                                        next.wallpaper_saver = !next.wallpaper_saver
                                    }
                                    "minimise_pip" => next.minimise_pip = !next.minimise_pip,
                                    "background" if !self.incognito => {
                                        next.background = !next.background
                                    }
                                    "auto_pip" => next.auto_pip = !next.auto_pip,
                                    "match_site" => next.match_site = !next.match_site,
                                    "tor" => next.tor = !next.tor,
                                    "tor_kill_switch" => {
                                        next.tor_kill_switch = !next.tor_kill_switch
                                    }
                                    "sounds" => next.sounds = !next.sounds,
                                    _ => return Err("Unknown quick setting.".into()),
                                }
                                next
                            }
                            _ => self.prefs.patched(&arg)?,
                        };
                        if !prefs.validate()
                            || (prefs.wallpaper == "Video" && self.video == 0)
                            || (prefs.wallpaper == "Picture" && self.picture == 0)
                        {
                            return Err("Invalid settings.".into());
                        }
                        if !self.incognito
                            && self.extensions.idm.available()
                            && self.prefs.use_idm() != prefs.use_idm()
                        {
                            self.extensions.idm.set(
                                self.blocker.anchor(),
                                self.path.parent().unwrap(),
                                prefs.use_idm(),
                            )?;
                            self.policy.set_extensions(self.extensions.runtime_ids());
                        }
                        if self.prefs.idm_min_mb != prefs.idm_min_mb {
                            self.extensions.idm.set_min_mb(prefs.idm_min_mb);
                        }
                        if !self.incognito {
                            self.winrar
                                .apply(prefs.auto_extract(), prefs.winrar_delete);
                        }
                        if !self.regular_blocker_pending && (self.prefs.ublock != prefs.ublock
                            || (op == "reset" && !self.blocker.enabled()))
                        {
                            self.blocker
                                .set(prefs.ublock)
                                .map_err(|e| format!("uBlock Origin change failed. {e}"))?;
                        }
                        if prefs.strict != self.prefs.strict {
                            privacy::tracking(self.blocker.anchor(), prefs.strict)?;
                        }
                        if let Some(session) = &mut self.private {
                            if prefs.ublock != self.prefs.ublock {
                                session.blocker.set(prefs.ublock)?;
                            }
                            if prefs.strict != self.prefs.strict {
                                privacy::tracking(session.blocker.anchor(), prefs.strict)?;
                            }
                        }
                        self.each_frame(|app|app.prepare_preferences(&prefs))?;
                        self.policy.apply(&prefs);
                        let tint = prefs.match_site != self.prefs.match_site;
                        let resized = prefs.compact != self.prefs.compact
                            || prefs.touch_density != self.prefs.touch_density
                            || prefs.toolbar_title != self.prefs.toolbar_title
                            || prefs.stream_border != self.prefs.stream_border
                            || prefs.stream_border_mode != self.prefs.stream_border_mode
                            || prefs.stream_border_width != self.prefs.stream_border_width;
                        let reborder = resized
                            || prefs.theme_colours().0 != self.prefs.theme_colours().0
                            || prefs.stream_border_colour != self.prefs.stream_border_colour;
                        let master_changed = prefs.master_volume != self.prefs.master_volume;
                        let shortcuts = prefs.shortcut_origins();
                        if shortcuts != self.shortcut_origins {
                            self.shortcut_origins = shortcuts;
                            self.writer.icons(self.bookmarks.origins(&self.library), &self.shortcut_origins)?;
                        }
                        let stop_auto = !prefs.auto_pip;
                        let prune_changed = (prefs.auto_clear_downloads_days > 0
                            && prefs.auto_clear_downloads_days
                                != self.prefs.auto_clear_downloads_days)
                            || (prefs.auto_clear_history_days > 0
                                && prefs.auto_clear_history_days
                                    != self.prefs.auto_clear_history_days);
                        let saver_changed = self.prefs.saver != prefs.saver;
                        let tor_was_on = self.prefs.tor;
                        self.download_protection.set(prefs.protect_downloads);
                        self.bindings.apply(&prefs.key_bindings);
                        self.prefs = prefs;
                        self.tor.apply(
                            self.prefs.tor,
                            self.prefs.tor_kill_switch,
                            self.prefs.cloudflare_dns,
                        );
                        if self.prefs.tor != tor_was_on {
                            self.sync_tor_guard(self.prefs.tor);
                        }
                        self.prune_at = (self.prefs.auto_clear_downloads_days > 0
                            || self.prefs.auto_clear_history_days > 0)
                            .then(|| Instant::now() + Duration::from_secs(900));
                        if prune_changed {
                            self.prune_expired_lists(true);
                        }
                        self.each_frame(|app|{
                            app.refresh_preferences(saver_changed,master_changed,stop_auto,reborder,resized,tint);
                            Ok(())
                        })?;
                        self.save_settings()?;
                    }
                    "new" | "open" | "incognito" => {
                        if op == "open" && !privacy::is_web(&arg) {
                            return Ok(false);
                        }
                        let private =
                            op == "incognito" || (op == "open" && self.tabs[current].private);
                        let tab = self.new_tab(private);
                        self.tabs.push(tab);
                        if op == "open" && !self.prefs.new_foreground {
                            self.begin_navigation(n, arg)?;
                        } else if op == "open" {
                            self.switch_to(n, true, Some(arg))?;
                        } else {
                            self.select(n);
                        }
                    }
                    "reopen" => {
                        if let Some(saved) = self.closed.pop() {
                            let idx = saved.index.min(self.tabs.len());
                            let mut tab = self.fresh_tab();
                            tab.title = saved.title;
                            self.tabs.insert(idx, tab);
                            if self.active >= idx {
                                self.active += 1;
                            }
                            self.switch_to(idx, true, Some(saved.url))?;
                        }
                    }
                    "duplicate" => {
                        let tab = &self.tabs[current];
                        if privacy::is_web(&tab.url) {
                            let url = tab.url.clone();
                            let idx = current + 1;
                            let fresh = self.new_tab(tab.private);
                            self.tabs.insert(idx, fresh);
                            self.switch_to(idx, true, Some(url))?;
                        }
                    }
                    "moveTab" => {
                        let (id, to): (u64, usize) = serde_json::from_str(&arg)?;
                        move_tab(&mut self.tabs, &mut self.active, id, to);
                    }
                    "select" => {
                        if let Some(i) = tab_target(&self.tabs, &arg) {
                            self.select(i)
                        }
                    }
                    "tab1" | "tab2" | "tab3" | "tab4" | "tab5" | "tab6" | "tab7" | "tab8" => {
                        let idx = (op.as_bytes()[3] - b'1') as usize;
                        if idx < n {
                            self.select(idx);
                        }
                    }
                    "tablast" => self.select(n - 1),
                    "next" => self.select((current + 1) % n),
                    "prev" => self.select((current + n - 1) % n),
                    "zoomin" | "zoomout" | "zoomreset" => {
                        let tab = &mut self.tabs[current];
                        if let Some(page) = &tab.page
                            && !tab.url.is_empty()
                        {
                            let next = match op.as_str() {
                                "zoomreset" => self.prefs.zoom,
                                "zoomin" => ZOOM_STEPS
                                    .iter()
                                    .copied()
                                    .find(|&z| z > tab.zoom)
                                    .unwrap_or(*ZOOM_STEPS.last().unwrap()),
                                _ => ZOOM_STEPS
                                    .iter()
                                    .rev()
                                    .copied()
                                    .find(|&z| z < tab.zoom)
                                    .unwrap_or(ZOOM_STEPS[0]),
                            };
                            page.zoom(next as f64 / 100.)?;
                            tab.zoom = next;
                        }
                    }
                    "fullscreen" => {
                        if self.page_fullscreen.is_some() {
                            self.user_fullscreen = false;
                            self.exit_page_fullscreen(true);
                        } else {
                            self.user_fullscreen = !self.user_fullscreen;
                            let next = self
                                .user_fullscreen
                                .then(|| Fullscreen::Borderless(self.window.current_monitor()));
                            self.window.set_fullscreen(next);
                            self.sync_border();
                            self.layout();
                            self.schedule_resize_check();
                        }
                    }
                    "devtools" if self.prefs.devtools => self.toggle_inspector()?,
                    "lockPlayer" => self.toggle_player_lock(),
                    "extensionUsage" if !self.incognito && self.tabs[current].is_settings() => {
                        let ticket = arg.parse()?;
                        if extension_usage::request(self, ticket).is_err() {
                            self.ui.evaluate_script(&format!("extensionReport({ticket},null)"))?;
                        }
                    }
                    "extInstall" if self.tabs[current].is_settings() => {
                        let dialog = rfd::FileDialog::new().set_parent(&self.window);
                        let picked = if arg == "folder" {
                            dialog
                                .set_title("Choose an unpacked Chromium extension folder")
                                .pick_folder()
                        } else {
                            dialog
                                .set_title("Choose a Chromium extension (.crx or .zip)")
                                .add_filter("Chromium Extensions", &["crx", "zip"])
                                .pick_file()
                        };
                        if let Some(path) = picked {
                            let info = self.extensions.install(self.blocker.anchor(), &path)?;
                            self.policy.set_extensions(self.extensions.runtime_ids());
                            self.ui.evaluate_script(&format!(
                                "extStatus({})",
                                json!(format!(
                                    "Installed {} ({}). Reload open tabs to apply.",
                                    info.name, info.version
                                ))
                            ))?;
                        }
                    }
                    "bindCapture" if self.tabs[current].is_settings() || arg == "0" => {
                        self.bindings.recording.set(arg == "1");
                    }
                    "checkBinding" if self.tabs[current].is_settings() && self.bindings.recording.get()=>{
                        let (ticket,action,chord):(u32,String,bindings::Chord)=serde_json::from_str(&arg)?;
                        let reason=bindings::rejection(&self.prefs.key_bindings,&action,chord);
                        self.ui.evaluate_script(&format!("checkedBinding({ticket},{})",json!(reason)))?;
                    }
                    "settingsSection"
                        if matches!(
                            arg.as_str(),
                            "puzzle" | "palette" | "shield" | "globe" | "download" | "sound" | "menu" | "toolbar"
                        ) =>
                    {
                        self.open_settings();
                        self.render();
                        self.ui
                            .evaluate_script(&format!("openSection({})", json!(arg)))?;
                    }
                    "extAction" if !self.incognito && !self.tabs[current].private => {
                        self.toggle_extension(&arg)?
                    }
                    "extToggle" if !self.incognito && !self.tabs[current].private => {
                        let (id, on): (String, bool) = serde_json::from_str(&arg)?;
                        if !on
                            && self
                                .extension_panel
                                .as_ref()
                                .is_some_and(|(open, _)| open == &id)
                        {
                            self.clear_extension_panel();
                            self.layout();
                        }
                        self.extensions
                            .set_enabled(self.blocker.anchor(), &id, on)?;
                        self.policy.set_extensions(self.extensions.runtime_ids());
                    }
                    "extRemove" if self.tabs[current].is_settings() => {
                        if self
                            .extension_panel
                            .as_ref()
                            .is_some_and(|(open, _)| open == &arg)
                        {
                            self.clear_extension_panel();
                            self.layout();
                        }
                        self.extensions.remove(&arg)?;
                        self.policy.set_extensions(self.extensions.runtime_ids());
                    }
                    "extOptions" if !self.incognito && !self.tabs[current].private => {
                        if let Some(url) = self.extensions.options_url(&arg) {
                            let tab = self.fresh_tab();
                            self.tabs.push(tab);
                            self.switch_to(n, true, Some(url))?;
                        }
                    }
                    "close" => {
                        // Only a shortcut from the controls has no explicit target.
                        let i = if arg.is_empty() {
                            current
                        } else if let Some(index) = tab_target(&self.tabs, &arg) {
                            index
                        } else {
                            return Ok(false);
                        };
                        if self.probe.is_some_and(|(id, _)| id == self.tabs[i].id) {
                            self.probe = None;
                        }
                        if self.page_fullscreen == Some(self.tabs[i].id) {
                            self.exit_page_fullscreen(false);
                        }
                        if self
                            .player
                            .as_ref()
                            .is_some_and(|p| p.source == self.tabs[i].id)
                        {
                            self.end_player();
                        }
                        if !self.tabs[i].private && privacy::is_web(&self.tabs[i].url) {
                            self.closed.push(ClosedTab {
                                title: self.tabs[i].title.clone(),
                                url: self.tabs[i].url.clone(),
                                index: i,
                            });
                            if self.closed.len() > 25 {
                                self.closed.remove(0);
                            }
                        }
                        if (n > 1 || !self.prefs.close_last) && self.tabs[i].page.is_some()
                            && let Some(origin) = self.tabs[i].heap_scope()
                        {
                            self.unloaded_origin = Some(origin);
                            self.schedule_resident_trim(Instant::now());
                        }
                        if n == 1 {
                            if !self.prefs.close_last {
                                self.tabs[0] = self.fresh_tab();
                                self.select_tab(0, false);
                                return Ok(false);
                            }
                            self.recovery.save(&[], 0, true)?;
                            self.tabs[0].url.clear();
                            return Ok(true);
                        }
                        let closed = self.tabs.remove(i);
                        self.active = if i == current {
                            closed
                                .opener
                                .and_then(|id| self.tabs.iter().position(|t| t.id == id))
                                .unwrap_or(i.min(n - 2))
                        } else if current > i {
                            current - 1
                        } else {
                            current
                        };
                        if i == current {
                            self.select_tab(self.active, false);
                        }
                    }
                    "go" if arg
                        .trim()
                        .trim_end_matches('/')
                        .eq_ignore_ascii_case(SETTINGS_URL) =>
                    {
                        self.open_settings()
                    }
                    "go" => {
                        if protocol::lookup(&arg).is_some() {
                            self.open_protocol_prompt(self.tabs[current].id, arg.trim().to_owned());
                        } else {
                            self.navigate(
                                privacy::resolve(&arg, &self.prefs.engine)
                                    .ok_or("Enter a search or an HTTP or HTTPS address.")?,
                            )?;
                        }
                    }
                    "back" => {
                        if let Some(p) = self.page() {
                            p.go_back()?
                        }
                    }
                    "forward" => {
                        if let Some(p) = self.page() {
                            p.go_forward()?
                        }
                    }
                    "reload" | "hardreload" if self.tabs[current].crashed || self.tabs[current].still_stalled() => {
                        if let Some((hwnd, _)) = self.tabs[current].stalled.take() {
                            self.page_exited(self.tabs[current].id, hwnd);
                        }
                        self.navigate(self.tabs[current].url.clone())?;
                    }
                    "reload" => {
                        self.capture_video_progress_tab(current);
                        if let Some(p) = self.page() {
                            p.reload()?
                        }
                    }
                    "hardreload" => {
                        self.capture_video_progress_tab(current);
                        if let Some(p) = self.page() {
                            unsafe {
                                p.webview().CallDevToolsProtocolMethod(
                                    windows::core::w!("Page.reload"),
                                    windows::core::w!(r#"{"ignoreCache":true}"#),
                                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                                        Box::new(|_, _| Ok(())),
                                    ),
                                )?;
                            }
                        }
                    }
                    "stop" => {
                        if let Some(p) = self.page() {
                            unsafe { p.webview().Stop()? }
                        }
                    }
                    "address" => {
                        self.set_ui_low(false);
                        self.ui.focus()?;
                        self.ui.evaluate_script("addressFocus()")?;
                        self.prepare_for_input(true);
                    }
                    "stream" => {
                        let on = !privacy::protected(self.hwnd());
                        if !privacy::capture(self.hwnd(), on)
                            || self.player.as_ref().is_some_and(|p| !p.protect(on))
                        {
                            if on
                                && let Some(p) = &self.player
                                && let Some(w) = p.window()
                            {
                                w.set_visible(false);
                                self.window_command("player", "");
                            }
                            self.sync_border();
                            self.layout();
                            return Err("Windows could not confirm capture protection. Check before sharing.".into());
                        }
                        self.sync_border();
                        self.layout();
                    }
                    "toggleMedia" => {
                        let id: u64 = arg.parse()?;
                        let is_active = self.tabs[current].id == id;
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
                            && let Some(page) = &tab.page
                        {
                            if tab.reduced || !tab.playing {
                                wake(page);
                                tab.reduced = false;
                            }
                            tab.idle_unload_at = None;
                            let want_pause = tab.playing;
                            if !is_active && self.prefs.saver {
                                tab.sleep_at = want_pause.then(|| Instant::now() + MEMORY_DELAY);
                            }
                            let proxy = self.proxy.clone();
                            let script = include_str!("toggle_media.js")
                                .replace("WANT_PAUSE", if want_pause { "true" } else { "false" });
                            let _ = page.evaluate_script_with_callback(&script, move |value| {
                                if let Ok(state) = serde_json::from_str::<String>(&value) {
                                    let _ = proxy.send_event(Msg::MediaResult(id, state));
                                }
                            });
                        }
                    }
                    "volume" => {
                        let (id, level, url): (u64, u8, String) = serde_json::from_str(&arg)?;
                        if let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.id == id && !t.is_settings())
                            && tab.url == url
                            && tab.volume != level.min(100)
                        {
                            tab.volume = level.min(100);
                            self.site_volume.record(&tab.url, tab.private, tab.volume);
                            tab.adjust_volume(self.muted, self.prefs.master_volume)?;
                        }
                        return Ok(false);
                    }
                    "masterVolume" => {
                        let (level, persist): (u16, bool) = serde_json::from_str(&arg)?;
                        let clamped = level.min(200);
                        // A drag preview may already have applied the final value.
                        if self.prefs.master_volume == clamped && !(clamped > 0 && self.muted) {
                            if persist {
                                self.save_settings()?;
                            }
                            return Ok(false);
                        }
                        self.prefs.master_volume = clamped;
                        if clamped > 0 && self.muted {
                            self.muted = false;
                            unsafe {
                                self.ui
                                    .webview()
                                    .cast::<ICoreWebView2_8>()?
                                    .SetIsMuted(false)?;
                            }
                        }
                        for tab in self.tabs.iter().chain(&self.prepared) {
                            let _ = tab.adjust_volume(self.muted, clamped);
                        }
                        for frame in &self.windows {
                            for tab in frame.tabs.iter().chain(&frame.prepared) {
                                let _ = tab.adjust_volume(frame.muted, clamped);
                            }
                        }
                        if persist {
                            self.save_settings()?;
                        }
                    }
                    "mute" => {
                        let mute = !self.muted;
                        for tab in self.tabs.iter().chain(&self.prepared) {
                            if let Some(p) = &tab.page {
                                unsafe {
                                    p.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(
                                        mute || tab.volume == 0 || self.prefs.master_volume == 0,
                                    )?;
                                }
                            }
                        }
                        unsafe {
                            self.ui
                                .webview()
                                .cast::<ICoreWebView2_8>()?
                                .SetIsMuted(mute)?;
                        }
                        self.muted = mute;
                    }
                    "idmDownload" if !self.incognito && self.prefs.use_idm() && self.policy.allows(&arg) => {
                        if tor::direct_traffic_blocked() {
                            return Err("IDM cannot use Tor. Turn off Tor network to download with IDM.".into());
                        }
                        self.extensions.idm.download(&arg)?;
                    }
                    "downloads" => {
                        self.ui.focus()?;
                        self.ui.evaluate_script("toggleDownloads()")?
                    }
                    "downloadsFolder" => {
                        std::process::Command::new("explorer.exe")
                            .arg("shell:Downloads")
                            .spawn()?;
                    }
                    "privacy" => self.open_settings(),
                    "history" => {
                        self.open_settings();
                        self.render();
                        self.ui.evaluate_script("openHistory()")?;
                    }
                    "historyRows" if self.tabs[current].is_settings() => {
                        let (request, imported, query, page): (u64, bool, String, usize) =
                            serde_json::from_str(&arg)?;
                        if !imported && self.prefs.auto_clear_history_days > 0 {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            self.recent.prune_older_than(
                                now,
                                privacy::days_to_secs(self.prefs.auto_clear_history_days),
                            );
                        }
                        let source = imported.then_some(self.library.history.as_slice());
                        let (rows, more) = self.recent.page(source, &query, page);
                        self.ui.evaluate_script(&format!(
                            "showHistory({})",
                            json!([request, rows, more])
                        ))?;
                    }
                    "forgetVisit" if self.tabs[current].is_settings() => {
                        let (imported, url): (bool, Option<String>) = serde_json::from_str(&arg)?;
                        if imported {
                            let mut lib = (*self.library).clone();
                            if let Some(url) = url {
                                std::sync::Arc::make_mut(&mut lib.history).retain(|m| m.url != url)
                            } else {
                                lib.history = Default::default();
                            }
                            self.store_library(lib)?;
                        } else {
                            self.recent.forget(url.as_deref());
                        }
                    }
                    "bookmarks" | "dismiss" => {
                        self.clear_extension_panel();
                        self.panel = if op == "dismiss" || self.panel == op {
                            String::new()
                        } else {
                            op
                        };
                        self.layout();
                        if self.panel.is_empty() {
                            self.sample_colour();
                            self.focus()
                        } else {
                            self.ui.focus()?
                        }
                    }
                    "bookmark" => {
                        let tab = &self.tabs[current];
                        if privacy::is_web(&tab.url) {
                            let found = self.bookmarks.find(&self.library, &tab.url);
                            let payload = if let Some((i, m)) = found {
                                json!([tab.id, tab.url, i, m, self.revision])
                            } else {
                                json!([tab.id, tab.url, null, {"title":tab.title,"url":tab.url}, self.revision])
                            };
                            self.set_ui_low(false);
                            self.ui.focus()?;
                            self.ui
                                .evaluate_script(&format!("showQuickBookmark(...{payload})"))?;
                        }
                    }
                    "quickBookmarkSave" => {
                        let (ticket, tab, url, index, mark, create, revision):
                            (u64, u64, String, Option<usize>, Bookmark, bool, u64) = serde_json::from_str(&arg)?;
                        let error = if self.tabs[current].id != tab || self.tabs[current].url != url {
                            Some("The page changed. Reopen the bookmark menu.".to_owned())
                        } else {
                            self.save_bookmark(index, mark, create, revision).err().map(|e| e.to_string())
                        };
                        self.ui.evaluate_script(&format!("bookmarkSaved({ticket},{})", json!(error)))?;
                    }
                    "editEntry" => {
                        // Resolve against the current library, including the parent path:
                        // the same URL can be bookmarked in more than one folder.
                        let request: serde_json::Value = serde_json::from_str(&arg)?;
                        let payload = if let Some(path) = request.get("path") {
                            let path: Folder = serde_json::from_value(path.clone())?;
                            if !self.library.folders.contains(&path) {
                                return Ok(false);
                            }
                            json!({"path":path,"revision":self.revision})
                        } else {
                            let mark: Bookmark = serde_json::from_value(request["mark"].clone())?;
                            let Some(id) = self.bookmarks.unchanged(&self.library, &mark) else {
                                return Ok(false);
                            };
                            json!({"id":id,"mark":self.library.marks[id],"revision":self.revision})
                        };
                        let token = request["token"].as_u64().unwrap_or_default();
                        self.ui
                            .evaluate_script(&format!("markActions({token},{payload})"))?;
                    }
                    "suggest" => {
                        let (seq, id, q): (u64, String, String) = serde_json::from_str(&arg)?;
                        if !q.is_empty() {
                            self.prepare_for_input(false);
                        }
                        if !self.incognito && !self.tabs[current].private {
                            let open_tabs: Vec<(&str, &str)> = self
                                .tabs
                                .iter()
                                .filter(|t| !t.private)
                                .map(|t| (t.title.as_str(), t.url.as_str()))
                                .collect();
                            let quick: Vec<(&str, &str)> = self
                                .prefs
                                .quick_links
                                .iter()
                                .flatten()
                                .map(|l| (l.name.as_str(), l.url.as_str()))
                                .collect();
                            let index = self.search_index.get_or_init(|| history::SearchIndex::build(&self.library));
                            let rows = self.recent.suggestions_indexed(
                                &q,
                                &self.library,
                                index,
                                &open_tabs,
                                &quick,
                            );
                            self.ui.evaluate_script(&format!(
                                "suggestions({seq},{},{})",
                                json!(id),
                                serde_json::to_string(&rows)?
                            ))?;
                        }
                        return Ok(false);
                    }
                    "folderLinks" => {
                        let (depth, folder): (usize, Folder) = serde_json::from_str(&arg)?;
                        let (links, children) = self.bookmarks.menu(&self.library, &folder);
                        let response = serde_json::to_string(&(depth, folder, links, children, self.revision))?;
                        self.ui
                            .evaluate_script(&format!("folderLinks({response})"))?;
                        return Ok(false);
                    }
                    "bookmarkDrop" => {
                        let Some(mut req) = bookmark_drop::resolve(&arg)? else { return Ok(false) };
                        if let Some(source) = req.source.take() {
                            let mut order = self.folder_order.clone();
                            let anchor = req.target_folder.as_ref();
                            let reordered = req.bar && anchor.is_some_and(|target|
                                self.bookmarks.reorder_bar(&self.library, &source, target, req.after, &mut order));
                            if !reordered {
                                let on_bar = req.bar.then(|| self.bookmarks.bar_order(&self.library));
                                self.mutate_marks_and_folders(|lib| {
                                    lib.drop_folder(source.clone(), req.dest.clone(), anchor, req.after, &mut order)?;
                                    if let Some(visible) = on_bar {
                                        let mut moved = req.dest;
                                        moved.push(source.last().unwrap().clone());
                                        bookmarks::insert_on_bar(visible, &source, moved, anchor, req.after, &mut order);
                                    }
                                    Ok(())
                                })?;
                            }
                            self.save_folder_order(&order)?;
                            if reordered {
                                self.revision += 1;
                                self.each_frame(|frame| {frame.end_native(); Ok(())})?;
                            }
                        } else {
                            if req.bar {
                                self.bookmarks.anchor_bar_link(&self.library, &mut req);
                            }
                            self.mutate_marks_and_folders(|lib| lib.drop_bookmark(req))?;
                        }
                    }
                    "catalog" => {
                        let catalog = self.bookmarks.catalog(&self.library);
                        let matched = if arg.is_empty() {
                            None
                        } else {
                            let (ticket, original): (u64, Bookmark) = serde_json::from_str(&arg)?;
                            Some((ticket, self.bookmarks.unchanged(&self.library, &original)))
                        };
                        self.ui.evaluate_script(&format!(
                            "catalog({},{},{})",
                            serde_json::to_string(&catalog)?, self.revision, json!(matched)
                        ))?;
                        return Ok(false);
                    }
                    "folder" => {
                        let (old, dest, title, revision): (Option<Folder>, Folder, String, u64) =
                            serde_json::from_str(&arg)?;
                        self.require_library_revision(revision)?;
                        let renamed = old.clone().map(|old| {
                            let mut new = dest.clone();
                            new.push(title.trim().to_owned());
                            (old, new)
                        });
                        self.mutate_marks_and_folders(|lib| lib.folder_change(old, dest, &title))?;
                        // Keep the folder's place on the bookmarks bar.
                        if let Some((old, new)) = renamed {
                            let mut order = self.folder_order.clone();
                            if folders::rename_in_order(&mut order, &old, &new) {
                                self.save_folder_order(&order)?;
                            }
                        }
                        self.ui.evaluate_script("editorDone()")?;
                    }
                    "dropfolder" => {
                        let (path, revision): (Folder, u64) = serde_json::from_str(&arg)?;
                        if revision != self.revision {
                            return Err("Bookmarks changed. Reopen the folder to delete it.".into());
                        }
                        let deleted = bookmark_undo::Deletion::folder(&self.library, &self.folder_order, &path);
                        self.mutate_marks_and_folders(|lib| lib.remove_folder(&path))?;
                        self.remember_deletion(deleted);
                        if self.folder_order.iter().any(|p| p.starts_with(&path)) {
                            self.folder_order.retain(|p| !p.starts_with(&path));
                            self.writer.order(&self.folder_order)?;
                        }
                        self.ui.evaluate_script(&format!("folderDeleted({})", json!(path)))?;
                    }
                    "edit" => {
                        let (index, m, create, revision): (Option<usize>, Bookmark, bool, u64) =
                            serde_json::from_str(&arg)?;
                        self.save_bookmark(index, m, create, revision)?;
                        self.ui.evaluate_script("editorDone()")?;
                    }
                    "startupUpdate" if self.incognito || !self.prefs.auto_update
                        || self.update.phase!="idle" || tor::direct_traffic_blocked()=>{}
                    "checkUpdate" | "startupUpdate" if !self.incognito => {
                        if self.prefs.tor || self.prefs.tor_kill_switch {
                            self.update = updater::Info {
                                current: updater::CURRENT_VERSION.into(),
                                phase: "error".into(),
                                message: "Turn off Tor network to check GitHub for updates.".into(),
                                ..Default::default()
                            };
                        } else if self.update.phase != "checking"
                            && self.update.phase != "downloading"
                        {
                            self.update = updater::Info {
                                current: updater::CURRENT_VERSION.into(),
                                phase: "checking".into(),
                                message: "Checking GitHub Releases…".into(),
                                ..Default::default()
                            };
                            let proxy = self.proxy.clone();
                            std::thread::spawn(move || {
                                let next = match updater::check_latest() {
                                    Ok(Some(info)) => info,
                                    Ok(None) => updater::Info {
                                        current: updater::CURRENT_VERSION.into(),
                                        phase: "upToDate".into(),
                                        message: format!(
                                            "Naut v{} is up to date.",
                                            updater::CURRENT_VERSION
                                        ),
                                        ..Default::default()
                                    },
                                    Err(e) => updater::Info {
                                        current: updater::CURRENT_VERSION.into(),
                                        phase: "error".into(),
                                        message: format!("{e}"),
                                        ..Default::default()
                                    },
                                };
                                let _ = proxy.send_event(Msg::UpdateState(next));
                            });
                        }
                    }
                    "installUpdate" if !self.incognito => {
                        if tor::direct_traffic_blocked() {
                            self.warning = "Turn off Tor network to download the update from GitHub.".into();
                        } else if self.update.phase == "available" && !self.update.asset_url.is_empty() {
                            self.update.phase = "downloading".into();
                            self.update.progress = 0;
                            self.update.dismissed = false;
                            let info = self.update.clone();
                            let proxy = self.proxy.clone();
                            std::thread::spawn(move || {
                                let p_cb = proxy.clone();
                                let base = info.clone();
                                match updater::download_and_replace(&info, move |pct| {
                                    let mut prog = base.clone();
                                    prog.phase = "downloading".into();
                                    prog.progress = pct;
                                    let _ = p_cb.send_event(Msg::UpdateState(prog));
                                }) {
                                    Ok(exe) => {
                                        let _ = proxy.send_event(Msg::UpdateReady(exe));
                                    }
                                    Err(e) => {
                                        let mut err = info;
                                        err.phase = "error".into();
                                        err.message = format!("{e}");
                                        let _ = proxy.send_event(Msg::UpdateState(err));
                                    }
                                }
                            });
                        }
                    }
                    "dismissUpdate" => {
                        self.update.dismissed = true;
                    }
                    "togglebar" => {
                        let mut prefs = self.prefs.clone();
                        prefs.bar = !prefs.bar;
                        self.window_command("settings", &serde_json::to_string(&prefs)?);
                    }
                    _ => {}
                }
            }
            Msg::Changed(id, _) | Msg::Title(id, _) | Msg::Loading(id, _) => {
                // WebView2 reports ContentLoading here, after the response
                // commits but before parser-blocking scripts delay DOMContentLoaded.
                // Leave downloads hidden and retain Document as a fallback.
                if matches!(msg, Msg::Loading(_, true)) {
                    self.commit_popup(id)?;
                }
                if self.probe.is_some_and(|(pid, _)| pid == id)
                    && matches!(msg, Msg::Loading(_, true))
                {
                    self.cancel_probe();
                }
                if self.player.as_ref().is_some_and(|p| p.source == id)
                    && matches!(msg, Msg::Loading(_, true))
                {
                    self.end_player();
                }
                let mut sample = false;
                let mut resume_spa = false;
                let mut settled = false;
                let foreground = self.tabs[self.active].id == id && self.tray.is_none();
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                    if tab.unloaded || tab.crashed {
                        return Ok(false);
                    }
                    if let Msg::Title(_, ref s) = msg {
                        tab.title = s.chars().filter(|c| !c.is_control()).take(160).collect();
                        self.recent.title_changed(tab);
                    } else {
                        if let Msg::Loading(_, value) = msg {
                            tab.stalled = None;
                            if value {
                                tab.video_active_until = None;
                                tab.audio_grace_until = None;
                            }
                            if value && (!tab.loading || tab.awaiting_response) {
                                tab.direct_navigation = false;
                                tab.restore_scroll = None;
                                if !tab.playing {
                                    tab.has_media = false;
                                }
                            }
                            tab.awaiting_response = false;
                            tab.loading = value;
                            if !value
                                && let Some([x, y]) = tab.restore_scroll.take()
                                && let Some(page) = &tab.page
                                && page.url().is_ok_and(|url| url == tab.url)
                            {
                                let _ = page.evaluate_script(&format!("window.scrollTo({x},{y})"));
                            }
                            if !value
                                && self.tray.is_none()
                                && !self.prefs.saver
                                && self.prefs.prewarm()
                                && self.prepared.is_none()
                                && !tab.url.is_empty()
                            {
                                self.prepare_at = Some(Instant::now() + Duration::from_millis(400));
                            }
                            if !value && self.tray.is_some() && !tab.playing {
                                tab.sleep_at = Some(Instant::now() + Duration::from_secs(2));
                            }
                            if !value && self.prefs.saver && !tab.url.is_empty() {
                                if foreground {
                                    settled = true;
                                } else {
                                    let soon = Instant::now() + MEMORY_DELAY;
                                    if tab.sleep_at.is_none_or(|at| at > soon) {
                                        tab.sleep_at = Some(soon);
                                    }
                                }
                            }
                            sample = !value;
                            // Install before the first interaction, then refresh on load completion.
                            if tab.volume != 100 || self.prefs.master_volume != 100 {
                                tab.adjust_volume(self.muted, self.prefs.master_volume)?;
                            }
                        }
                        if let Some(page) = &tab.page {
                            let url = page.url()?;
                            if tab.url != url && privacy::is_web(&url) {
                                let origin = icons::origin(&url);
                                if origin != icons::origin(&tab.url) {
                                    if foreground && self.prefs.saver && tab.music_site() {
                                        let _ = page
                                            .set_memory_usage_level(wry::MemoryUsageLevel::Normal);
                                    }
                                    let level = self.site_volume.get(&url, tab.private);
                                    if level != tab.volume {
                                        tab.volume = level;
                                        tab.adjust_volume(self.muted, self.prefs.master_volume)?;
                                    }
                                }
                                tab.colour =
                                    origin.and_then(|site| self.colours.get(&site).cloned());
                                if !tab.loading {
                                    tab.direct_navigation = false;
                                }
                                // A playlist or hash change can leave the paused player alive.
                                if !matches!(msg, Msg::Changed(_, true)) {
                                    tab.has_media = tab.playing;
                                }
                                tab.warm_until = None;
                                tab.url = url;
                                sample = !tab.loading;
                                if matches!(msg, Msg::Changed(_, true)) && !tab.private {
                                    resume_spa = true;
                                }
                            }
                            if !self.incognito && matches!(msg, Msg::Changed(_, true)) {
                                self.recent.visit(tab);
                            }
                        }
                    }
                }
                if resume_spa
                    && let Some(idx) = self.tabs.iter().position(|t| t.id == id)
                {
                    self.maybe_resume_video(idx);
                    self.schedule_video_poll();
                }
                if self.tabs[self.active].id == id && matches!(msg, Msg::Loading(_, false)) {
                    self.refresh_inspector_document();
                }
                if settled {
                    self.schedule_resident_trim(Instant::now());
                }
                if sample && self.tabs[self.active].id == id {
                    self.sample_colour();
                }
            }
        }
        Ok(false)
    }
}

// A click can be queued behind a reorder, close or window transfer. Resolve
// the identity against the receiving window, never a previous strip index.
fn tab_target(tabs: &[Tab], arg: &str) -> Option<usize> {
    let id = arg.parse::<u64>().ok()?;
    tabs.iter().position(|tab| tab.id == id)
}

#[test]
fn queued_tab_clicks_follow_moves_and_ignore_removed_tabs() {
    let mut tabs = vec![Tab::new(1), Tab::new(2), Tab::new(3)];
    let mut active = 0;
    move_tab(&mut tabs, &mut active, 1, 2);
    assert_eq!(tab_target(&tabs, "1"), Some(2));
    tabs.remove(0);
    assert_eq!(tab_target(&tabs, "1"), Some(1));
    for stale in ["2", "0", "", "x", "-1"] {
        assert_eq!(tab_target(&tabs, stale), None);
    }
}

fn move_tab(tabs: &mut [Tab], active: &mut usize, id: u64, to: usize) {
    let Some(from) = tabs.iter().position(|t| t.id == id) else {
        return;
    };
    if to >= tabs.len() || from == to {
        return;
    }
    let selected = tabs[*active].id;
    if from < to {
        tabs[from..=to].rotate_left(1)
    } else {
        tabs[to..=from].rotate_right(1)
    }
    *active = tabs.iter().position(|t| t.id == selected).unwrap();
}

fn hex_colorref(hex: &str) -> Option<u32> {
    if hex.len() != 7 || !hex.starts_with('#') {
        return None;
    }
    let r = u32::from_str_radix(&hex[1..3], 16).ok()?;
    let g = u32::from_str_radix(&hex[3..5], 16).ok()?;
    let b = u32::from_str_radix(&hex[5..7], 16).ok()?;
    Some((b << 16) | (g << 8) | r)
}
pub fn set_border_colour(hwnd: HWND, hex: Option<&str>) {
    unsafe {
        use windows::Win32::Graphics::Dwm::*;
        let colour = hex.and_then(hex_colorref).unwrap_or(DWMWA_COLOR_NONE);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&colour as *const u32).cast(), 4);
    }
}
fn set_window_corners(hwnd: HWND, rounded: bool) {
    unsafe {
        use windows::Win32::Graphics::Dwm::*;
        let pref = if rounded {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            4,
        );
    }
}
fn frame_style(hwnd: HWND, prefs: &Settings) {
    set_window_corners(hwnd, true);
    set_frame_colours(hwnd, prefs);
}

fn set_caption_colour(hwnd: HWND, caption: u32) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Dwm::*;
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&caption as *const u32).cast(), 4)
    }
}

fn set_frame_colours(hwnd: HWND, prefs: &Settings) {
    // DWM still blends the caption into the rounded top corners on activation,
    // even with a hidden border. Match the backing colour to Naut's strip.
    if let Some(caption) = hex_colorref(prefs.theme_colours().0) {
        let _ = set_caption_colour(hwnd, caption);
    }
    set_border_colour(hwnd, None);
}
// Install the Tor fingerprinting guard and uniform user agent on a page.
fn disguise_tor_page(
    scripts: &mut std::collections::HashMap<u64, String>,
    agent: &mut Option<String>,
    id: u64,
    page: &WebView,
) {
    if !scripts.contains_key(&id)
        && let Ok(Some(script)) = tor::install_guard(page)
    {
        scripts.insert(id, script);
    }
    if let Ok(Some(previous)) = tor::disguise_user_agent(page)
        && agent.is_none()
    {
        *agent = Some(previous);
    }
}

fn restore_tor_page(
    scripts: &std::collections::HashMap<u64, String>,
    agent: Option<&str>,
    id: u64,
    page: &WebView,
) {
    if let Some(script) = scripts.get(&id) {
        tor::remove_guard(page, script);
    }
    if let Some(agent) = agent {
        tor::restore_user_agent(page, agent);
    }
}

fn browser_arguments(prefs: &Settings) -> String {
    let mut disabled = String::from(
        "msWebOOUI,msPdfOOUI,msEdgeMouseGestureDefaultEnabled,msEdgeShoppingAssistant,msEdgeSidebarV2,msEdgeCollections,msEdgeWorkspaces,msEdgeDiscover,msEdgeSplitScreen,msEdgeDrop,msEdgeHubApps,msEdgeMiniMenu,msEdgeWebSelect,msEdgeImageEditor,msEdgeVisualSearch,msEdgeCopilot,msEdgePerformanceDetector,msEdgeReadingView,msEdgeReadAloud,msEdgeWebCapture,msEdgeSuperDragDrop,msEdgeTranslate,AutofillServerCommunication,AutofillEnableAccountWalletStorage,InterestFeedContentSuggestions,LiveCaption,Spellcheck,ReadingList,SidePanel,GlobalMediaControls,TabSearch,MediaRouter,OptimizationHints,OptimizationGuideModelDownloading,Translate,MediaEngagementBypassAutoplayPolicies,PreloadMediaEngagementData,LensOverlay,PrivacySandboxSettings4",
    );
    let mut enabled = String::from(
        "ParallelDownloading,QuickIntensiveWakeUpThrottlingAfterLoading,UseDnsHttpsSvcbAlpn,PreconnectToSearch,PartitionAllocMemoryReclaimer,UseEcoQoSForBackgroundProcess",
    );
    if prefs.saver {
        // BFCache and Prerender2 keep extra full DOMs, JS heaps, and GPU tile textures resident in RAM.
        disabled.push_str(",BackForwardCache,SpareRendererForSitePerProcess,Prerender2,NoStatePrefetch");
    } else {
        enabled.push_str(",BackForwardCache");
    }
    let mut browser_args = format!(
        "--disable-features={disabled} --enable-features={enabled} --disable-domain-reliability --disable-breakpad --disable-crash-reporter --disable-background-networking --disable-component-update --disable-sync --disable-default-apps --disable-speech-api"
    );
    if prefs.saver {
        browser_args.push_str(" --process-per-site --renderer-process-limit=3 --num-raster-threads=1 --js-flags=\"--heap-growing-percent=15 --max-semi-space-size=8 --max-old-space-size=512\" --gpu-program-cache-size-kb=2048 --force-gpu-mem-available-mb=64 --max-tiles-for-interest-area=64 --disk-cache-size=67108864 --media-cache-size=33554432");
        if prefs.video_low_memory {
            // WebView2 ignores the shorter "buffer-size" spellings. These
            // limit encoded MSE data, leaving resolution and decoding alone.
            browser_args.push_str(" --mse-video-buffer-size-limit-mb=64 --mse-audio-buffer-size-limit-mb=8");
        }
    }
    if prefs.cloudflare_dns {
        browser_args.push_str(
            " --dns-over-https-mode=secure --dns-over-https-templates=https://cloudflare-dns.com/dns-query",
        );
    }
    // When the Tor service is running, WebView2 sends every request to Naut's
    // local proxy. Chromium never resolves origin hostnames itself (the proxy
    // resolves directly, through Cloudflare DoH, or through the Tor exit).
    let port = tor::proxy_port();
    if port != 0 {
        browser_args.push_str(&format!(
            " --proxy-server=http://127.0.0.1:{port} --proxy-bypass-list=<-loopback> --disable-quic --dns-prefetch-disable --host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE 127.0.0.1\""
        ));
    }
    browser_args
}
// A damaged library must not stop the browser from opening. Keep the unreadable
// file beside the new one so the bookmarks in it can still be recovered.
fn load_library(data: &std::path::Path) -> Result<(Library, String)> {
    for (name, legacy) in [("library.json", false), ("bookmarks.json", true)] {
        let path = data.join(name);
        if !path.exists() {
            continue;
        }
        let raw = fs::read(&path)?;
        let parsed = if legacy {
            serde_json::from_slice(&raw).map(|marks| Library {
                marks,
                ..Default::default()
            })
        } else {
            serde_json::from_slice::<Library>(&raw)
        };
        if let Ok(library) = parsed {
            return Ok((library, String::new()));
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let kept = format!("{name}.damaged-{stamp}");
        fs::rename(&path, data.join(&kept))?;
        return Ok((
            Library::default(),
            format!("Your bookmarks file was damaged. It was kept as {kept} in Naut's data folder. "),
        ));
    }
    Ok((Library::default(), String::new()))
}
fn run() -> Result<()> {
    updater::handle_startup_args();
    default_browser::set_app_id();
    let first = std::env::args_os().nth(1);
    if first.as_deref() == Some(std::ffi::OsStr::new("--register-browser")) {
        return default_browser::register();
    }
    let launch_url = instance::parse_launch_url(std::env::args_os().skip(1));
    let custom_data = std::env::args_os().find_map(|s| {
        let text = s.to_str()?;
        let rest = text.strip_prefix("--data-dir=")?.trim();
        (!rest.is_empty()).then(|| PathBuf::from(rest))
    });
    run_profile(custom_data, launch_url)
}

fn run_profile(custom_data: Option<PathBuf>, launch_url: Option<String>) -> Result<()> {
    #[cfg(test)]
    let mut bench = (custom_data.is_some() && launch_url.is_some()).then(ui_test::PublicPages::new);
    let data = if let Some(dir) = custom_data.clone() {
        dir
    } else {
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA missing")?);
        let legacy = base.join("Vesper");
        if legacy.join("settings.json").exists()
            || legacy.join("library.json").exists()
            || legacy.join("SavedProfile").is_dir()
        {
            legacy
        } else {
            base.join("Naut")
        }
    };
    let incognito = std::env::args_os().any(|a| a == "--incognito");
    let new_window = std::env::args_os().any(|a| a == "--new-window");
    let resume_token = if incognito {
        None
    } else {
        std::env::args_os().find_map(|s| {
            s.to_str()?
                .strip_prefix("--resume-naut=")
                .map(str::to_owned)
        })
    };
    if !incognito && !new_window && resume_token.is_none() {
        if instance::handoff(&data, launch_url.as_deref()) {
            return Ok(());
        }
        if launch_url.is_none() && tray::reopen(&data) {
            return Ok(());
        }
    }
    if !incognito && custom_data.is_none() {
        default_browser::sync_if_registered();
        jumplist::install();
    }
    // Isolate browser data as well as WebView2 storage. Incognito windows never
    // replace the main profile's preferences, library, icons or extension files.
    let private_root = incognito
        .then(|| tempfile::Builder::new().prefix("Naut-Private-").tempdir())
        .transpose()?;
    let data = private_root
        .as_ref()
        .map(|d| d.path().to_owned())
        .unwrap_or(data);
    fs::create_dir_all(&data)?;
    let path = data.join("library.json");
    let (mut library, library_notice) = load_library(&data)?;
    library.rebuild_paths();
    let mut prefs: Settings = fs::read(data.join("settings.json"))
        .ok()
        .and_then(|raw| {
            let value = serde_json::from_slice::<serde_json::Value>(&raw).ok()?;
            let legacy = value.get("stream_defaults_updated").is_none();
            let first_recovery = value.get("recover_tabs").is_none();
            let old_clear_dl = value.get("auto_clear_downloads_days").is_none()
                && value
                    .get("auto_clear_downloads")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            let old_clear_hist = value.get("auto_clear_history_days").is_none()
                && value
                    .get("auto_clear_history")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            let mut settings = serde_json::from_value::<Settings>(value).ok()?;
            // Do not discard unrelated preferences when an older profile
            // contains a custom binding for a tool that no longer exists.
            bindings::retain_supported(&mut settings.key_bindings);
            if first_recovery {
                settings.recover_tabs = settings.remember_sites;
            }
            if old_clear_dl {
                settings.auto_clear_downloads_days = 2;
            }
            if old_clear_hist {
                settings.auto_clear_history_days = 2;
            }
            if legacy {
                settings.stream_start = false;
                if settings.stream_border_width == 2 {
                    settings.stream_border_width = 1;
                }
            }
            Some(settings)
        })
        .filter(Settings::validate)
        .unwrap_or_default();
    let desktop = std::sync::Arc::new(std::sync::Mutex::new(desktop::Desktop::default()));
    let video = u64::from(data.join(desktop::VIDEO).is_file());
    if video == 0 && prefs.wallpaper == "Video" {
        prefs.wallpaper = Settings::default().wallpaper;
    }
    let picture_path = data.join(wallpaper::NAME);
    let picture = u64::from(picture_path.is_file());
    let sound = u64::from(data.join(ui_sound::FILE).is_file());
    if sound == 0 && prefs.tone == "Custom" { prefs.tone = Settings::default().tone; }
    if picture == 0 && prefs.wallpaper == "Picture" {
        prefs.wallpaper = Settings::default().wallpaper;
    }
    let session = profile::Profile::open(&data, prefs.remember_sites)?;
    let prepare = (!incognito && prefs.ublock
        && !session
            .path()
            .join("extension/uBlock0.chromium/manifest.json")
            .is_file())
    .then(|| {
        let dir = session.path().join("extension");
        let temporary = !prefs.remember_sites;
        std::thread::spawn(move || ublock::unpack(&dir, temporary))
    });
    let mut builder = EventLoopBuilder::<Msg>::with_user_event();
    #[cfg(test)]
    tao::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut builder, true);
    let mut events = builder.build();
    let proxy = events.create_proxy();
    // Route all WebView2 traffic through Naut's local Tor-capable proxy.
    let tor_notify = std::sync::Mutex::new(proxy.clone());
    let tor = tor::Service::start(&data, move || {
        let event = tor_notify.lock().ok().and_then(|p| p.send_event(Msg::TorChanged).ok());
        let _ = event;
    });
    tor.apply(prefs.tor, prefs.tor_kill_switch, prefs.cloudflare_dns);
    let window = tearoff::builder(incognito).build(&events)?;
    let hwnd = HWND(window.hwnd() as _);
    let mut receiver = if incognito {
        None
    } else {
        instance::Receiver::new(hwnd, &data, proxy.clone()).ok()
    };
    frame_style(hwnd, &prefs);
    let capture_failed = prefs.stream_start && !privacy::capture(hwnd, true);
    let icons = icons::SharedIcons::new(std::sync::RwLock::new(icons::load(&data.join(icons::FILE))));
    let mut ctx = WebContext::new(Some(session.path().join("Runtime")));
    let browser_args = browser_arguments(&prefs);
    // The idle GDI bar approximates Chromium glyphs and rounds their bounds.
    // Keep one renderer across pointer/focus changes unless explicitly testing it.
    let native = if std::env::args_os().any(|a| a == "--native-controls")
        && !std::env::args_os().any(|a| a == "--classic-controls")
    {
        native_bar::Host::new(hwnd)
    } else {
        None
    };
    let bindings = bindings::Bindings::new(prefs.key_bindings.clone());
    let (ui, allow_ui_load) = tearoff::controls(
        WebViewBuilder::new_with_web_context(&mut ctx).with_additional_browser_args(&browser_args),
        &window,native.is_some(),&proxy,&bindings,icons.clone(),data.clone(),desktop.clone(),
    )?;
    let anchor = WebViewBuilder::new()
        .with_environment(ui.environment())
        .with_profile_name("Sites")
        .with_visible(false)
        .with_focused(false)
        .with_bounds(rect(0, 0, 1, 1))
        .build_as_child(&window)?;
    privacy::tracking(&anchor, prefs.strict)?;
    downloads::configure_downloads(&anchor);
    if let Some(job) = prepare {
        job.join()
            .map_err(|_| "Could not unpack uBlock Origin.")??;
    }
    let mut blocker = ublock::Blocker::new(anchor, session.path());
    let mut init_error = library_notice;
    let installed = extensions::installed(blocker.anchor(), prefs.remember_sites)
        .or_else(|_| extensions::installed(blocker.anchor(), prefs.remember_sites))
        .unwrap_or_else(|e| {
            init_error.push_str(&format!("Could not read saved extensions. {e} "));
            Vec::new()
        });
    if let Err(e) = blocker.attach(!incognito && prefs.ublock, prefs.remember_sites, &installed) {
        init_error.push_str(&format!("uBlock Origin unavailable. {e} "));
        prefs.ublock = false;
    }
    let mut extensions = extensions::Manager::load(&data);
    extensions.attach(blocker.anchor(), installed);
    if !incognito && let Err(e) = extensions.bundled(blocker.anchor()) {
        init_error.push_str(&format!("Bundled extensions unavailable. {e} "));
    }
    if !incognito
        && let Err(e) = extensions
            .idm
            .start(blocker.anchor(), &data, prefs.use_idm(), prefs.idm_min_mb)
    {
        init_error.push_str(&format!("IDM integration unavailable. {e} "));
        prefs.idm = false;
    }
    if !incognito && prefs.remember_sites {
        let queued = import::take_pending_cookies(&data.join(import::PENDING_COOKIES));
        if !queued.is_empty() {
            let _ = import::inject_cookies(blocker.anchor(), &queued);
        }
    }
    // The extension profile host is permanently hidden and displays no page.
    let _ = blocker
        .anchor()
        .set_memory_usage_level(wry::MemoryUsageLevel::Low);
    let _ = sleep_silent(blocker.anchor());
    let policy = privacy::Policy::default();
    policy.apply(&prefs);
    policy.set_extensions(extensions.runtime_ids());
    unsafe {
        ui.webview()
            .cast::<ICoreWebView2_8>()?
            .SetIsMuted(prefs.mute_start)?;
    }
    let mut first_tab = Tab::new(1);
    first_tab.private = incognito;
    first_tab.zoom = prefs.zoom;
    let mut recovery = recovery::Recovery::new(&data);
    if (prefs.recover_tabs || prefs.startup_restore)
        && !incognito
        && let Err(e) = recovery.configure(true)
    {
        init_error.push_str(&format!("Session recovery unavailable. {e} "));
        prefs.recover_tabs = false;
        prefs.startup_restore = false;
    }
    if !incognito && let Err(e)=recovery.import_update(resume_token.as_deref()) {
        init_error.push_str(&format!("Could not reopen update session. {e} "));
    }
    let winrar = winrar::AutoExtract::detect(!incognito && prefs.auto_extract(), prefs.winrar_delete);
    let download_protection = downloads::Protection::new(prefs.protect_downloads);
    if !incognito
        && (prefs.auto_clear_downloads_days > 0 || prefs.auto_clear_history_days > 0)
    {
        let _ = privacy::clear_old_browsing_data(
            blocker.anchor(),
            prefs.auto_clear_downloads_days,
            prefs.auto_clear_history_days,
        );
    }
    let prune_at = (prefs.auto_clear_downloads_days > 0 || prefs.auto_clear_history_days > 0)
        .then(|| Instant::now() + Duration::from_secs(900));
    let library = std::sync::Arc::new(library);
    let notify = proxy.clone();
    let writer = library_writer::Writer::new(path.clone(), icons.clone(), incognito, move |error| {
        let _ = notify.send_event(Msg::LibraryError(error));
    })?;
    let search_index = writer.library(&library, false)?;
    let folder_order = bookmarks::read_order(&path);
    let bookmarks = bookmarks::Index::ordered(&library, &folder_order);
    let mut app = Browser {
        windows: Vec::new(),
        startup: true,
        recovery,
        counts: Default::default(),
        min_probe: None,
        tabs: vec![first_tab],
        bindings,
        closed: Vec::new(),
        prepared: None,
        prepare_at: None,
        listening: Default::default(),
        player: None,
        probe: None,
        dock_anchor: [1., 1.],
        dock_width: 384.,
        gate: Default::default(),
        colours: Default::default(),
        icon_worker: icons::worker(proxy.clone()),
        icons,
        deferred_icons: Default::default(),
        active: 0,
        counter: 1,
        panel: String::new(),
        incognito,
        site_volume: site_volume::Levels::load(&data, incognito),
        video_progress: video_progress::Store::load(&data, incognito),
        video_poll_at: None,
        saved_profile: prefs.remember_sites,
        picture,
        video,
        sound,
        video_cache_low: None,
        desktop,
        desktop_request: 0,
        processing: false,
        muted: prefs.mute_start,
        shortcut_origins: prefs.shortcut_origins(),
        prefs,
        blocker,
        regular_blocker_pending: incognito,
        downloads: Default::default(),
        downloads_open:false,
        download_protection,
        winrar,
        private: None,
        cleanup_jobs: Vec::new(),
        popups: Default::default(),
        extensions,
        extension_panel: None,
        inspector: None,
        inspector_height: 320,
        policy,
        tor,
        update: updater::Info::idle(),
        tor_scripts: Default::default(),
        tor_user_agent: None,
        devices: Default::default(),
        init_error: if capture_failed {
            format!("Capture protection failed. Check before sharing. {init_error}")
        } else { init_error },
        warning: String::new(),
        search_index,
        writer,
        folder_order,
        bookmarks,
        library,
        recent: Default::default(),
        pending: import::PendingImport::default(),
        import_status: String::new(),
        detected: Vec::new(),
        scan_id: 0,
        login_exports: Vec::new(),
        login_count: logins::summary(&data.join(logins::NAME)).0,
        revision: 0,
        bookmark_undo: Default::default(),
        path,
        proxy,
        painting: Default::default(),
        setting_index: Default::default(),
        menu_holes: Default::default(),
        clipped: Default::default(),
        ui_low: Default::default(),
        native,
        ui,
        window: std::rc::Rc::new(window),
        tray: None,
        tray_maximized: false,
        tray_verify_at: None,
        allow_ui_load,
        update_relaunch: None,
        park_at: None,
        restore_wake_at: None,
        launch_url,
        ui_ready: false,
        pending_external_urls: Vec::new(),
        store_install: None,
        resume_token,
        page_fullscreen: None,
        user_fullscreen: false,
        pending_protocol: None,
        protocol_serial: 0,
        prune_at,
        startup_cleanup: Some(Instant::now() + Duration::from_secs(12)),
        resident_trim_at: None,
        resize_check_at: None,
        unloaded_origin: None,
        last_shared_cleanup: None,
        last_resident_trim: None,
        memory_watch_at: None,
    };
    resize::install(hwnd, Some(app.proxy.clone()));
    app.sync_border();
    app.layout();
    #[cfg(test)]
    if custom_data.is_some() && bench.is_none() {
        let checked = ui_test::exercise_windows(&mut app, &mut events);
        resize::detach(app.hwnd());
        app.tor.clear_proxy_port();
        return checked;
    }
    app.window.set_visible(true);
    // Overlap external navigation with the first controls render, except
    // when session restoration owns the initial tab selection.
    if app.resume_token.is_none() && (incognito || !app.prefs.startup_restore || app.recovery.is_empty())
        && let Some(url) = app.launch_url.take()
        && let Err(error) = app.open_external_url(url)
    {
        app.init_error.push_str(&error.to_string());
    }
    // Reuse the existing startup cleanup deadline instead of running disk
    // maintenance alongside the first navigation or keeping a thread idle.
    let mut sweep_sessions = (!incognito).then(|| {
        let sweep_root = data.clone();
        let active_session = session.path().to_path_buf();
        move || {
            let Ok(entries) = fs::read_dir(&sweep_root) else {
                return;
            };
            let cutoff = std::time::SystemTime::now()
                .checked_sub(Duration::from_secs(3600))
                .unwrap_or(std::time::UNIX_EPOCH);
            for entry in entries.flatten() {
                let path = entry.path();
                if path == active_session {
                    continue;
                }
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("Session-")
                    && entry.metadata().is_ok_and(|m| {
                        m.is_dir() && m.modified().is_ok_and(|t| t < cutoff)
                    })
                {
                    // Another window can use a temporary profile for hours.
                    // Windows refuses to rename a folder with open files, so
                    // only an abandoned session gets past this step.
                    let stale = path.with_extension("stale");
                    if fs::rename(&path, &stale).is_ok() {
                        let _ = fs::remove_dir_all(&stale);
                    }
                }
            }
        }
    });
    app.schedule_prewarm(Duration::from_millis(700));
    if !incognito && app.prefs.auto_update && !app.prefs.tor && !app.prefs.tor_kill_switch {
        let proxy = app.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            // Tor can be turned on during the wait.
            // Use the same state machine as a manual check so errors appear
            // in Settings and a late startup result cannot replace a download.
            send(&proxy,"startupUpdate","");
        });
    }
    let mut sizes=std::collections::HashMap::new();
    let mut dirty = false;
    let mut local = std::collections::HashMap::<_, WindowRefresh>::new();
    let mut background_dirty = true;
    let mut park = false;
    let mut next_wake = ControlFlow::Wait;
    events.run_return(|event, target, flow| {
        *flow=next_wake;
        let slot=app.recipient(&event);
        if let Some(i)=slot{app.switch_frame(i)}
        let event=match event {
            Event::UserEvent(Msg::InWindow(id, message)) if app.window.id()==id=>Event::UserEvent(*message),
            Event::UserEvent(Msg::InWindow(..))=>return, // queued after the window closed
            other=>other,
        };
        let owner=app.window.id();
        let (mut was_maximised,mut was_minimised,mut wallpaper_monitor)=sizes.remove(&owner)
            .unwrap_or_else(||(false,false,app.window.current_monitor()));
        let mut close_only=false;
        let mut merged_into = None;
        if let Some(p)=&app.player && p.deadline.is_some_and(|d|d<=Instant::now()){
            let silent = p.auto;
            app.end_player();
            if !silent {
                app.warning="Could not start the media player.".into();
            }
            dirty=true;
        }
        *flow=next_wake;
        if let Event::UserEvent(msg) = &event {
            if local_message(msg) {
                let refresh = local.entry(owner).or_default();
                refresh.background |= !matches!(msg, Msg::Title(..) | Msg::Colour(..) | Msg::Icon(..)
                    | Msg::InspectorReport(..) | Msg::InspectorNetwork(..));
            } else if !matches!(msg, Msg::Command(op,_) if op=="nativePlan") {
                background_dirty = true;
            }
        }
        background_dirty |= matches!(&event,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, ..
            });
        match event {
            Event::WindowEvent {
                window_id, event, ..
            } if window_id != app.window.id() => {
                if let Some(player) = &app.player
                    && let Some(window) = player.window()
                    && window_id == window.id()
                {
                    match event {
                        WindowEvent::CloseRequested=>{let _=app.proxy.send_event(Msg::Player(player.serial,"close".into()));},
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                            player.resize()
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(Msg::MinVideo(id,token,found))=>{
                if app.min_probe==Some((id,token)){
                    app.min_probe=None;
                    if found&&app.prefs.minimise_pip&&app.window.is_minimized()&&app.player.is_none()&&app.tabs[app.active].id==id{
                        app.float_automatically(target,id);
                        dirty=true;
                    }
                }
            }
            Event::UserEvent(Msg::Command(ref op, ref arg)) if op=="tearOff"=>{
                if let Ok(id)=arg.parse(){
                    if let Some(dest) = app.drop_window() {
                        match app.merge_tab(id, dest) {
                            Ok(true) => {
                                merged_into = Some(app.windows[dest].window.clone());
                                close_only = true;
                            }
                            Ok(false) => {}
                            Err(error) => app.warning = error.to_string(),
                        }
                    } else if let Err(error)=app.detach_tab(target,id) {app.warning=error.to_string();}
                    dirty=true;
                }
            }
            Event::UserEvent(Msg::Command(ref op, ref arg)) if op=="landscape"=>{
                if let Some(request)=landscape::Request::parse(arg) {
                    let proxy=app.proxy.clone();
                    std::thread::spawn(move||{
                        let _=proxy.send_event(Msg::InWindow(owner,Box::new(Msg::Landscape(request.id,request.compute()))));
                    });
                }
            }
            Event::UserEvent(Msg::Landscape(id,data))=>{
                let _=landscape::present(&app.ui,id,&data);
            }
            Event::UserEvent(Msg::Command(ref op, _)) if op == "player" && app.tray.is_none() => {
                app.warning.clear();
                if let Err(error) = app.toggle_player(target) {
                    app.warning = error.to_string();
                }
                app.render();
            }
            Event::UserEvent(Msg::Player(serial, ref op)) if op == "detach" => {
                app.warning.clear();
                if let Err(error) = app.detach_player(target, serial) {
                    app.warning = error.to_string();
                }
                app.render();
            }
            Event::WindowEvent { event: WindowEvent::Moved(_), .. }
                if !was_minimised => {
                let monitor = app.window.current_monitor();
                if monitor != wallpaper_monitor {
                    wallpaper_monitor = monitor;
                    if app.prefs.desktop_source == "Auto" &&
                        (app.prefs.wallpaper == "Desktop" || app.tabs[app.active].is_settings()) {
                        let _ = app.ui.evaluate_script("window.refreshDesktop?.()");
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if !app.windows.is_empty(){close_only=true}
                else {match app.close_window(target){
                    Ok(true)=>*flow=ControlFlow::Exit,
                    Err(e)=>{app.warning=e.to_string();dirty=true;}
                    _=>{}
                }}
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                app.end_native();
                app.menu_region(&[]);
                let min = app.window.is_minimized();
                if app.tray.as_ref().is_some_and(tray::Tray::is_settled)
                    && !min
                    && unsafe { IsWindowVisible(app.hwnd()) }.as_bool()
                {
                    app.restore_window();
                    was_minimised = false;
                    was_maximised = resize::maximized(app.hwnd());
                    dirty = true;
                }
                let restored = !min && was_minimised;
                if app.tray.is_none() && min != was_minimised {
                    was_minimised = min;
                    app.minimise_player(target,min);
                    app.set_minimised(min);
                    dirty=true;
                }
                let max = resize::maximized(app.hwnd());
                app.schedule_resize_check();
                if !min && (restored || app.extension_panel.is_some() || max != was_maximised
                    || matches!(event,Event::WindowEvent{event:WindowEvent::ScaleFactorChanged{..},..})
                    || !resize::current(app.hwnd(), app.window.inner_size()))
                {
                    app.layout();
                }
                if max != was_maximised {
                    was_maximised = max;
                    app.sync_border();
                    app.render();
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(false),
                ..
            } => {
                // Changing foreground windows must not change the toolbar's
                // text renderer. Only the interactive controls can have a menu.
                if !app.native_active() {
                    app.menu_region(&[]);
                    let _ = app.ui.evaluate_script("window.closeMenu?.()");
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(true),
                ..
            } => {
                if app.tray.is_some() && unsafe { IsWindowVisible(app.hwnd()) }.as_bool() {
                    app.restore_window();
                    was_minimised = app.window.is_minimized();
                    was_maximised = resize::maximized(app.hwnd());
                    dirty = true;
                }
                if app.tray.is_none() {
                    if !app.native_active() {
                        app.resume_controls();
                        let _ = app.ui.set_visible(true);
                        // The layout timer may have expired while inactive.
                        let _ = app.ui.evaluate_script("window.planNative?.()");
                    }
                    if let Some(p) = app.page() {
                        if is_suspended(p) {
                            wake(p);
                        }
                        let _ = p.set_visible(true);
                    }
                }
                app.render();
            }
            Event::UserEvent(msg) => {
                let quiet=matches!(&msg,Msg::Command(op,_) if matches!(op.as_str(),"prepareSite"|"downloadProgress"|"downloadMenu"|"bookmarkPreview"|"settingIndex"|"findSetting"|"nativePlan"|"nativeHover"|"nativeWheel"|"nativeTool"|"nativeTabMenu")) ||
                    matches!(&msg,Msg::Desktop(..)|Msg::Privacy(..)|Msg::Icon(..)|Msg::DownloadUpdated|Msg::InspectorAction(..)|Msg::InspectorReport(..)|Msg::InspectorNetwork(..)|Msg::VideoProgress(..)|Msg::VideoActivity(..)|Msg::PipProbe(_,_,false)) ||
                    matches!(&msg,Msg::Player(_,op) if matches!(op.as_str(),"drag-start"|"drag-move"|"drag-end"|"size-move"|"size-end") || op.starts_with("size-start:")) ||
                    matches!(&msg,Msg::Command(op,_) if matches!(op.as_str(),"suggest"|"editEntry"|"desktopScan"|"privacyReport"|"volume"|"popupBounds"|"downloadList"|"downloadStarted"|"protocolDecision"|"catalog"|"rows"|"historyRows"|"folderLinks"|"drag"|"resize") && app.warning.is_empty());
                // A track title or audio change does not change the session URLs.
                let tab_event=matches!(&msg,Msg::Audio(..)|Msg::Listening(..)|Msg::Title(..)|Msg::Colour(..)|Msg::MediaResult(..)|Msg::IdleCheck(..)|Msg::LinkStart(..)|Msg::HistoryButtons(..));
                // Ordinary navigation changes tab activity and session URLs.
                // Avoid polling extensions and resending configuration for each
                // load stage. A popup or player can also change the panel state.
                let navigation = (matches!(&msg, Msg::Changed(..) | Msg::Document(..) | Msg::Loading(..))
                    || matches!(&msg, Msg::Command(op,_) if op=="go" && app.panel.is_empty() && !app.tabs[app.active].is_settings()))
                    && app.player.is_none() && app.popups.pages().next().is_none();
                let scoped = local_message(&msg);
                let tray_restore=matches!(&msg,Msg::TrayOpen|Msg::ExternalUrl(_));
                match app.handle(msg) {
                    Ok(true) if !app.windows.is_empty() && app.update_relaunch.is_none() => close_only=true,
                    Ok(true) => *flow = ControlFlow::Exit,
                    Err(e) => {app.warning = e.to_string();dirty=true;}
                    _ if scoped && !quiet => {
                        let refresh = local.entry(owner).or_default();
                        refresh.render = true;
                        refresh.recovery |= !tab_event;
                        refresh.full |= !tab_event && !navigation;
                    }
                    _ =>dirty|=!quiet
                }
                if tray_restore && app.tray.is_none() {
                    was_minimised = app.window.is_minimized();
                    was_maximised = resize::maximized(app.hwnd());
                }
            }
            Event::MainEventsCleared=>{
                let sweep = background_dirty || dirty ||
                    matches!(next_wake, ControlFlow::WaitUntil(at) if at <= Instant::now());
                if dirty {
                    let _ = app.each_frame(|frame| {
                        frame.recovery.schedule();
                        if frame.ui_ready { frame.render_frame(false); }
                        Ok(())
                    });
                }
                for (id, refresh) in local.drain() {
                    if (dirty || !refresh.render) && (sweep || !refresh.background) { continue; }
                    let other = if app.window.id() == id {
                        None
                    } else if let Some(index) = app.windows.iter().position(|frame| frame.window.id()==id) {
                        app.switch_frame(index);
                        Some(index)
                    } else {
                        continue; // Closed during this event batch.
                    };
                    if !dirty && refresh.render {
                        if refresh.recovery { app.recovery.schedule(); }
                        if app.ui_ready { app.render_frame(!refresh.full); }
                    }
                    // Preserve the earliest deadline of every untouched window.
                    // A due deadline or shared setting still triggers a full pass.
                    if !sweep && refresh.background
                        && let ControlFlow::WaitUntil(at) = app.check_background()
                        && !matches!(next_wake, ControlFlow::WaitUntil(old) if old <= at)
                    {
                        next_wake = ControlFlow::WaitUntil(at);
                        *flow = next_wake;
                    }
                    if let Some(index) = other { app.switch_frame(index); }
                }
                dirty = false;
                if !matches!(*flow, ControlFlow::ExitWithCode(_)) && sweep {
                    background_dirty = false;
                    next_wake = app.background_all();
                    if app.startup_cleanup.is_none() && let Some(sweep) = sweep_sessions.take() {
                        std::thread::spawn(sweep);
                    }
                    if app.windows.is_empty() && app.can_park() {
                        park = true;
                        *flow = ControlFlow::Exit;
                    } else {
                        *flow = next_wake;
                    }
                }
            }
            _ => {}
        }
        if close_only {
            dirty=true;
            match app.close_frame(slot.unwrap_or(0)) {
                Ok(())=>{
                    sizes.remove(&owner);
                    local.remove(&owner);
                    if slot.is_none() && !incognito {
                        drop(receiver.take());
                        receiver=instance::Receiver::new(app.hwnd(),&data,app.proxy.clone()).ok();
                    }
                    if let Some(window) = merged_into { window.set_focus(); }
                    return
                }
                Err(e)=>app.warning=e.to_string(),
            }
        }
        sizes.insert(owner,(was_maximised,was_minimised,wallpaper_monitor));
        if let Some(i)=slot{app.switch_frame(i)}
        #[cfg(test)]
        if let Some(b) = &mut bench { b.tick(&mut app, flow); }
    });
    #[cfg(test)]
    if let Some(b) = bench { assert_eq!(b.passed, b.count()); }
    for i in 0..app.windows.len(){
        app.switch_frame(i);
        app.capture_all_video_progress_sync();
        app.end_player();
        app.recovery.save(&app.tabs,app.active,true)?;
        resize::detach(app.hwnd());
        app.window.set_visible(false);
        app.switch_frame(i);
    }
    app.capture_all_video_progress_sync();
    app.end_player();
    resize::detach(app.hwnd());
    app.window.set_visible(false);
    let private = app.private.take();
    let mut jobs = std::mem::take(&mut app.cleanup_jobs);
    let saved_library = app.writer.finish();
    let saved_volume = app.site_volume.flush();
    let saved_video = app.video_progress.flush();
    let saved_tabs = app.recovery.save(&app.tabs, app.active, true);
    let update_relaunch = app.update_relaunch.take();
    let restore_after_update=if update_relaunch.is_some(){
        app.recovery.update_token(&app.tabs,app.active)
    }else{Ok(None)};
    let idle = if park {
        app.tray
            .take()
            .map(|tray| (app.window.clone(), tray, app.recovery.resume_token()))
    } else {
        drop(receiver.take());
        drop(app.tray.take());
        None
    };
    drop(app);
    if let Some(session) = private {
        jobs.push(session.close())
    }
    for job in jobs {
        let _ = job.join();
    }
    drop(ctx);
    session.close()?;
    if let Some(dir) = private_root {
        dir.close()?;
    }
    saved_library?;
    saved_tabs?;
    saved_volume?;
    saved_video?;
    if let Some((window, tray, token)) = idle {
        background::wait_in_tray(
            &mut events,
            window,
            tray,
            receiver.take(),
            token,
            custom_data.as_deref(),
        )?;
    } else {
        drop(receiver);
        if let Some(exe) = update_relaunch {
            updater::relaunch(&exe,restore_after_update?.as_deref())?;
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(e.to_string()),
                windows::core::w!("Naut"),
                MB_ICONERROR,
            );
        }
    }
}

#[cfg(test)]
mod ui_test;
#[cfg(test)]
mod perf_tests {
    use super::*;
    #[test]
    fn damaged_library_is_kept_and_does_not_block_startup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("library.json");
        fs::write(&path, b"{\"marks\":[{\"title\":")?;
        let (library, notice) = load_library(dir.path())?;
        assert!(library.marks.is_empty() && notice.contains("damaged"));
        assert!(!path.exists());
        let kept = fs::read_dir(dir.path())?.flatten().next().unwrap();
        assert!(kept.file_name().to_string_lossy().starts_with("library.json.damaged-"));
        assert_eq!(fs::read(kept.path())?, b"{\"marks\":[{\"title\":");
        save_json(&path, &library, false)?;
        assert!(load_library(dir.path())?.1.is_empty());
        Ok(())
    }
    #[test]
    fn memory_watch_cancels_even_an_overdue_wakeup() {
        let start = Instant::now();
        let mut deadline = None;
        assert!(!memory_watch_due(&mut deadline, true, start));
        assert_eq!(deadline, Some(start + MEMORY_WATCH_INTERVAL));
        let later = start + MEMORY_WATCH_INTERVAL * 2;
        assert!(!memory_watch_due(&mut deadline, false, later));
        assert_eq!(deadline, None);
        assert!(!memory_watch_due(&mut deadline, true, later));
        assert!(memory_watch_due(&mut deadline, true, later + MEMORY_WATCH_INTERVAL));
        assert_eq!(deadline, Some(later + MEMORY_WATCH_INTERVAL * 2));
    }
    #[test]
    fn shared_heap_cleanup_requires_matching_origin_and_profile() {
        let mut a = Tab::new(1);
        let mut b = Tab::new(2);
        assert!(a.heap_scope().is_none());
        a.url = "https://example.org:443/a".into();
        b.url = "https://example.org/b".into();
        assert!(a.heap_scope().is_some());
        assert_eq!(a.heap_scope(), b.heap_scope());
        b.private = true;
        assert_ne!(a.heap_scope(), b.heap_scope());
        b.private = false;
        b.url = "https://example.org:444/b".into();
        assert_ne!(a.heap_scope(), b.heap_scope());
    }
    #[test]
    fn only_music_pages_with_playback_history_skip_sleep() {
        for host in ["music.youtube.com","open.spotify.com","soundcloud.com","www.soundcloud.com"] {
            let mut tab = Tab::new(1);
            tab.url = format!("https://{host}/playlist");
            assert!(!tab.keep_music_session());
            tab.has_media = true;
            assert!(tab.keep_music_session());
            tab.url = format!("https://{host}.example.org/");
            assert!(!tab.keep_music_session());
        }
    }
    #[test]
    fn playback_cache_grace_respects_expiry_and_settings() {
        let now = Instant::now();
        let mut tab = Tab::new(1);
        let mut prefs = Settings::default();
        tab.audio_grace_until = Some(now + Duration::from_secs(5));
        assert!(tab.playback_cache_active(&prefs, now));
        tab.loading = true;
        assert!(!tab.playback_cache_active(&prefs, now));
        tab.loading = false;
        assert!(!tab.playback_cache_active(&prefs, now + Duration::from_secs(5)));
        assert!(!tab.playing && !tab.video_active(now));
        prefs.video_low_memory = false;
        assert!(!tab.playback_cache_active(&prefs, now));
        tab.url = "https://music.youtube.com/".into();
        assert!(tab.playback_cache_active(&prefs, now));
        prefs.music_memory = false;
        assert!(!tab.playback_cache_active(&prefs, now));
        assert!(!prefs.steady_playback);
    }
    #[test]
    fn browser_arguments_enable_fast_navigation_without_v8_throttle() {
        let mut s = Settings::default();
        let saver_args = browser_arguments(&s);
        assert!(saver_args.contains("UseDnsHttpsSvcbAlpn"));
        assert!(saver_args.contains("PartitionAllocMemoryReclaimer"));
        assert!(saver_args.contains("UseEcoQoSForBackgroundProcess"));
        assert!(saver_args.contains("Prerender2"));
        assert!(saver_args.contains("--renderer-process-limit=3"));
        assert!(saver_args.contains("--num-raster-threads=1"));
        assert!(saver_args.contains("--max-old-space-size=512"));
        assert!(saver_args.contains("--max-semi-space-size=8"));
        assert!(saver_args.contains("--force-gpu-mem-available-mb=64"));
        assert!(saver_args.contains("--max-tiles-for-interest-area=64"));
        assert!(saver_args.contains("--disk-cache-size=67108864"));
        assert!(saver_args.contains("--mse-video-buffer-size-limit-mb=64"));
        assert!(saver_args.contains("--mse-audio-buffer-size-limit-mb=8"));
        s.video_low_memory=false;
        assert!(!browser_arguments(&s).contains("--mse-"));
        s.video_low_memory=true;
        assert!(!saver_args.contains("--disable-client-side-phishing-detection"));
        assert!(!saver_args.contains("msEdgeSmartScreen"));
        assert!(!saver_args.contains("--optimize-for-size"));
        assert!(!saver_args.contains("--num-raster-threads=2"));
        s.saver = false;
        let full_args = browser_arguments(&s);
        assert!(!full_args.contains("--mse-") && !full_args.contains("heap-growing-percent"));
        assert!(full_args.contains("--enable-features=") && full_args.contains("BackForwardCache"));
    }
}
fn ui_html() -> String {
    const START: &str = include_str!(concat!(env!("OUT_DIR"), "/controls-start.html"));
    const END: &str = include_str!(concat!(env!("OUT_DIR"), "/controls-end.html"));
    let menus = serde_json::to_string(&menu_plan::plan(&Settings::default())).unwrap();
    let mut page = String::with_capacity(START.len() + menus.len() + END.len());
    page.push_str(START);
    page.push_str(&menus);
    page.push_str(END);
    page
}
