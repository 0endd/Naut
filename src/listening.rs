//! Return resident pages to Windows once per foreground listening session.
//! This doesn't reduce committed bytes. Actively used pages can come back immediately.
use super::*;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        ProcessStatus::{EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        },
    },
};

pub fn trim_current_process() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

fn collect_retired_objects(view: &WebView) {
    unsafe {
        let _ = view.webview().CallDevToolsProtocolMethod(
            windows::core::w!("HeapProfiler.collectGarbage"),
            windows::core::w!("{}"),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                |_, _| Ok(()),
            )),
        );
    }
}

// Let Chromium release caches on unused views without forcing a heap
// collection for each background tab.
pub fn release_caches(view: &WebView) {
    unsafe {
        let _ = view.webview().CallDevToolsProtocolMethod(
            windows::core::w!("Memory.simulatePressureNotification"),
            windows::core::w!(r#"{"level":"critical"}"#),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                |_, _| Ok(()),
            )),
        );
    }
}

#[derive(Default)]
pub(super) struct Listening {
    pending: Option<(u64, Instant)>,
    probed: Option<(u64, Instant)>,
    last: Option<(u64, Instant)>,
}

impl Listening {
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.map(|(_, at)| at)
    }
    fn schedule(&mut self, source: Option<u64>, now: Instant) -> Option<(u64, Instant)> {
        if self.probed.map(|p| p.0) != source {
            self.probed = None;
        }
        if self.pending.map(|p| p.0) != source {
            self.pending = None;
        }
        let id = source?;
        // No periodic trims. Ignore track changes, pause/resume and quick switches.
        if self.probed.is_some()
            || self.last.is_some_and(|(old, at)| {
                old == id || now.duration_since(at) < Duration::from_secs(300)
            })
        {
            return None;
        }
        let (_, at) = *self
            .pending
            .get_or_insert((id, now + Duration::from_secs(8)));
        if now < at {
            return None;
        }
        self.probed = self.pending.take();
        self.probed
    }
}

impl Browser {
    fn listening_tab(&self) -> Option<u64> {
        let t = &self.tabs[self.active];
        if !self.prefs.saver
            || !self.prefs.music_memory
            || !t.playing
            || !t.music_site()
            || t.loading
            || self.tray.is_some()
            || self.player.is_some()
            || self.window.is_minimized()
            || self
                .tabs
                .iter()
                .any(|other| other.id != t.id && (other.playing || other.loading))
        {
            return None;
        }
        Some(t.id)
    }
    pub fn check_listening(&mut self, now: Instant) {
        let source = self.listening_tab();
        if let Some((id, token)) = self.listening.schedule(source, now)
            && let Some(page) = self.page()
        {
            let proxy = self.proxy.clone();
            let _=page.evaluate_script_with_callback(
                "(()=>{const live=[...document.querySelectorAll('audio,video')].filter(m=>!m.paused&&!m.ended);return !document.hidden&&live.length>0&&live.every(m=>m.readyState>=3&&m.currentTime>0&&!m.videoWidth)})()",
                move |value|{if value=="true"{let _=proxy.send_event(Msg::Listening(id,token));}});
        }
    }
    pub fn release_music_memory(&mut self, id: u64, token: Instant) {
        if self.listening.probed != Some((id, token)) || self.listening_tab() != Some(id) {
            return;
        }
        let now = Instant::now();
        self.listening.last = Some((id, now));
        if self.can_trim_profile() {
            self.trim_suspended_renderers(now);
        }
    }

    pub fn total_working_set_mb(&self) -> u64 {
        let mut seen = Vec::with_capacity(16);
        let mut total_bytes = 0u64;
        unsafe {
            let self_pid = GetCurrentProcessId();
            seen.push(self_pid);
            total_bytes += process_working_set_bytes(GetCurrentProcess());
        }
        let main = self.ui.environment();
        total_bytes += env_working_set_bytes(&main, &mut seen);
        if let Some(profile) = &self.private {
            let penv = profile.blocker.anchor().environment();
            total_bytes += env_working_set_bytes(&penv, &mut seen);
        }
        total_bytes / (1024 * 1024)
    }

    pub fn trim_suspended_renderers(&self, now: Instant) {
        // Positive selection only. A renderer can host multiple views, including
        // a floating player, an open extension, or a site's cross-origin iframe.
        let mut regular = Vec::new();
        let mut private = Vec::new();
        let mut consider = |view: &WebView, is_private: bool| {
            if is_suspended(view) {
                if is_private {
                    private.push(view.webview());
                } else {
                    regular.push(view.webview());
                }
            }
        };
        consider(self.blocker.anchor(), false);
        if let Some(profile) = &self.private {
            consider(profile.blocker.anchor(), true);
        }
        for (index, tab) in self.tabs.iter().enumerate() {
            if index != self.active && tab.reduced && !tab.loading && !tab.playing
                && !tab.video_active(now)
                && self.player.as_ref().is_none_or(|p| p.source != tab.id)
                && let Some(view) = &tab.page
            {
                consider(view, tab.private);
            }
        }
        request_renderer_trim(&self.ui.environment(), regular);
        if let Some(profile) = &self.private {
            request_renderer_trim(&profile.blocker.anchor().environment(), private);
        }
    }

    pub fn trim_idle_processes(&mut self, now: Instant, hidden: bool) {
        self.trim_suspended_renderers(now);
        // Trimming working sets during playback trades a momentary drop in
        // resident bytes for repeated page faults. Leave active processes alone.
        if self.player.is_some()
            || self.tabs.iter().any(|t| t.playing || t.video_active(now)
                || t.audio_grace_until.is_some_and(|at| at > now))
        {
            return;
        }
        // Only release startup artwork and page resources on first use,
        // when hidden, or after an actual unload.
        if !hidden && self.last_resident_trim.is_some() && self.unloaded_origin.is_none() {
            return;
        }
        // Process-per-site can retain a discarded document in a sibling
        // tab's heap. Coalesce discards and leave steady playback alone.
        if !self.prefs.steady_playback
            && self.unloaded_origin.is_some()
            && self.last_shared_cleanup.is_none_or(|last| now.duration_since(last) >= RESIDENT_TRIM_COOLDOWN)
            && self.tabs[self.active].heap_scope() == self.unloaded_origin
            && let Some(page) = self.page()
        {
            collect_retired_objects(page);
            self.last_shared_cleanup = Some(now);
        }
        release_caches(self.blocker.anchor());
        release_caches(&self.ui);
        if self.ui_low.get() {
            collect_retired_objects(&self.ui);
        }
        trim_current_process();
        trim_helper_processes(&self.ui.environment());
        if let Some(profile) = &self.private {
            trim_helper_processes(&profile.blocker.anchor().environment());
        }
    }
}

fn process_working_set_bytes(handle: HANDLE) -> u64 {
    let (total, private) = resident_bytes(handle);
    private.unwrap_or(total)
}

// Shared runtime pages can appear in many WebView working sets. Count
// private resident bytes where supported, never private commit.
pub(super) fn resident_bytes(handle: HANDLE) -> (u64, Option<u64>) {
    let mut mem = PROCESS_MEMORY_COUNTERS_EX2::default();
    mem.cb = std::mem::size_of_val(&mem) as u32;
    if unsafe { GetProcessMemoryInfo(handle, (&raw mut mem).cast(), mem.cb) }.is_ok() {
        let total = mem.WorkingSetSize as u64;
        let private = mem.PrivateWorkingSetSize as u64;
        return (total, (private > 0 && private <= total).then_some(private));
    }
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        GetProcessMemoryInfo(
            handle,
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    if ok.is_ok() {
        (counters.WorkingSetSize as u64, None)
    } else {
        (0, None)
    }
}

fn env_working_set_bytes(environment: &ICoreWebView2Environment, seen: &mut Vec<u32>) -> u64 {
    let Ok(live) = environment.cast::<ICoreWebView2Environment8>() else {
        return 0;
    };
    let mut total = 0u64;
    unsafe {
        let Ok(list) = live.GetProcessInfos() else {
            return 0;
        };
        let mut count = 0;
        if list.Count(&mut count).is_err() {
            return 0;
        }
        for i in 0..count {
            let Ok(info) = list.GetValueAtIndex(i) else {
                continue;
            };
            let mut pid = 0;
            if info.ProcessId(&mut pid).is_err() || pid <= 0 {
                continue;
            }
            let pid = pid as u32;
            if seen.contains(&pid) {
                continue;
            }
            seen.push(pid);
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                total += process_working_set_bytes(h);
                let _ = CloseHandle(h);
            }
        }
    }
    total
}

fn trim_helper_processes(environment: &ICoreWebView2Environment) {
    let Ok(live) = environment.cast::<ICoreWebView2Environment8>() else {
        return;
    };
    unsafe {
        let Ok(list) = live.GetProcessInfos() else {
            return;
        };
        let mut count = 0;
        if list.Count(&mut count).is_err() {
            return;
        }
        for i in 0..count {
            let Ok(info) = list.GetValueAtIndex(i) else {
                continue;
            };
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            if info.Kind(&mut kind).is_err() {
                continue;
            }
            let eligible = kind == COREWEBVIEW2_PROCESS_KIND_SANDBOX_HELPER
                || kind == COREWEBVIEW2_PROCESS_KIND_BROWSER
                || kind == COREWEBVIEW2_PROCESS_KIND_UTILITY
                || kind == COREWEBVIEW2_PROCESS_KIND_GPU;
            if !eligible {
                continue;
            }
            let mut pid = 0;
            if info.ProcessId(&mut pid).is_ok() && pid > 0 {
                trim_owned_process(&live, pid as u32, kind);
            }
        }
    }
}

fn trim_owned_process(env: &ICoreWebView2Environment8, pid: u32, expected: COREWEBVIEW2_PROCESS_KIND) {
    unsafe {
        if let Ok(h) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
            false,
            pid,
        ) {
            if process_owned_with_kind(env, pid, expected).unwrap_or(false) {
                let _ = EmptyWorkingSet(h);
            }
            let _ = CloseHandle(h);
        }
    }
}

fn process_owned_with_kind(
    env: &ICoreWebView2Environment8,
    pid: u32,
    expected: COREWEBVIEW2_PROCESS_KIND,
) -> windows::core::Result<bool> {
    unsafe {
        let list = env.GetProcessInfos()?;
        let mut count = 0;
        list.Count(&mut count)?;
        for i in 0..count {
            let info = list.GetValueAtIndex(i)?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if kind == expected {
                let mut found = 0;
                info.ProcessId(&mut found)?;
                if found as u32 == pid {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn request_renderer_trim(
    environment: &ICoreWebView2Environment,
    candidates: Vec<ICoreWebView2>,
) {
    if candidates.is_empty() {
        return;
    }
    let (Ok(snapshot), Ok(live)) = (
        environment.cast::<ICoreWebView2Environment13>(),
        environment.cast::<ICoreWebView2Environment8>(),
    ) else {
        return;
    };
    let callback = webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(
        move |status, processes| {
            if status.is_ok() && let Some(processes) = processes {
                let _ = trim_suspended(&live, &processes, &candidates);
            }
            Ok(())
        },
    ));
    unsafe {
        let _ = snapshot.GetProcessExtendedInfos(&callback);
    }
}

fn trim_suspended(
    live: &ICoreWebView2Environment8,
    processes: &ICoreWebView2ProcessExtendedInfoCollection,
    candidates: &[ICoreWebView2],
) -> windows::core::Result<()> {
    // A tab can resume between the request and this callback.
    let mut roots = std::collections::HashSet::new();
    unsafe {
        for page in candidates {
            let mut suspended = windows::core::BOOL::default();
            let mut id = 0;
            if page.cast::<ICoreWebView2_3>().is_ok_and(|v| v.IsSuspended(&mut suspended).is_ok())
                && suspended.as_bool()
                && page.cast::<ICoreWebView2_20>().is_ok_and(|v| v.FrameId(&mut id).is_ok())
            {
                roots.insert(id);
            }
        }
        if roots.is_empty() {
            return Ok(());
        }
        let mut count = 0;
        processes.Count(&mut count)?;
        for i in 0..count {
            let process = processes.GetValueAtIndex(i)?;
            let info = process.ProcessInfo()?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER {
                continue;
            }
            let frames = process.AssociatedFrameInfos()?;
            let iter = frames.GetIterator()?;
            let mut current = windows::core::BOOL::default();
            iter.HasCurrent(&mut current)?;
            if !current.as_bool() {
                continue;
            }
            while current.as_bool() {
                if !frame_root(iter.GetCurrent()?).is_some_and(|root| roots.contains(&root)) {
                    break;
                }
                iter.MoveNext(&mut current)?;
            }
            if !current.as_bool() {
                let mut pid = 0;
                info.ProcessId(&mut pid)?;
                if pid > 0 {
                    trim_owned_process(live, pid as u32, kind);
                }
            }
        }
    }
    Ok(())
}

fn frame_root(mut frame: ICoreWebView2FrameInfo) -> Option<u32> {
    // Iframes may be hosted in a different renderer from their top-level page.
    // Unknown frames, workers with no frame, and mixed renderers are left alone.
    for _ in 0..32 {
        let details = frame.cast::<ICoreWebView2FrameInfo2>().ok()?;
        unsafe {
            let mut kind = COREWEBVIEW2_FRAME_KIND::default();
            details.FrameKind(&mut kind).ok()?;
            if kind == COREWEBVIEW2_FRAME_KIND_MAIN_FRAME {
                let mut id = 0;
                details.FrameId(&mut id).ok()?;
                return Some(id);
            }
            frame = details.ParentFrameInfo().ok()?;
        }
    }
    None
}


#[test]
fn quiet_playback_only_once() {
    let start = Instant::now();
    let mut listener = Listening::default();
    let mut step = |id, t| listener.schedule(id, start + Duration::from_secs(t));
    assert!(step(Some(1), 0).is_none());
    assert!(step(None, 5).is_none());
    assert!(step(Some(2), 8).is_none());
    assert!(step(Some(2), 15).is_none());
    assert_eq!(step(Some(2), 16).unwrap().0, 2);
    assert!(step(Some(2), 19).is_none());
    listener.last = Some((2, start + Duration::from_secs(16)));
    assert!(
        listener
            .schedule(None, start + Duration::from_secs(18))
            .is_none()
    );
    assert!(
        listener
            .schedule(Some(3), start + Duration::from_secs(21))
            .is_none()
    );
    assert!(listener.deadline().is_none());
    assert!(
        listener
            .schedule(Some(2), start + Duration::from_secs(520))
            .is_none()
    );
    assert!(listener.deadline().is_none());
}
