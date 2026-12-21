//! Return resident pages to Windows once per foreground listening session.
//! This doesn't reduce committed bytes. Actively used pages can come back immediately.
use super::*;
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::EmptyWorkingSet,
        Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        },
    },
};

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

    pub fn trim_suspended_renderers(&self, now: Instant) {
        let main = self.ui.environment();
        let mut regular = Vec::new();
        let mut private = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if index == self.active
                || tab.loading
                || tab.playing
                || tab.video_active(now)
                || self.player.as_ref().is_some_and(|player| player.source == tab.id)
            {
                continue;
            }
            if let Some(page) = &tab.page
                && is_suspended(page)
            {
                if tab.private {
                    private.push(page.webview());
                } else {
                    regular.push(page.webview());
                }
            }
        }
        let anchor = self.blocker.anchor();
        if is_suspended(anchor) {
            regular.push(anchor.webview());
        }
        if self.tray.is_some() && is_suspended(&self.ui) {
            regular.push(self.ui.webview());
        }
        request_renderer_trim(&main, regular);
        if let Some(profile) = &self.private {
            let anchor = profile.blocker.anchor();
            if is_suspended(anchor) {
                private.push(anchor.webview());
            }
            request_renderer_trim(&anchor.environment(), private);
        }
    }
}

// Verify that a process still belongs to a renderer in this environment.
fn renderer_owned(env: &ICoreWebView2Environment8, pid: u32) -> windows::core::Result<bool> {
    unsafe {
        let list = env.GetProcessInfos()?;
        let mut count = 0;
        list.Count(&mut count)?;
        for i in 0..count {
            let info = list.GetValueAtIndex(i)?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if kind == COREWEBVIEW2_PROCESS_KIND_RENDERER {
                let mut renderer = 0;
                info.ProcessId(&mut renderer)?;
                if renderer as u32 == pid {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn request_renderer_trim(environment: &ICoreWebView2Environment, frozen: Vec<ICoreWebView2>) {
    if frozen.is_empty() {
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
            if status.is_ok()
                && let Some(processes) = processes
            {
                let _ = trim_frozen_processes(&live, &processes, &frozen);
            }
            Ok(())
        },
    ));
    unsafe {
        let _ = snapshot.GetProcessExtendedInfos(&callback);
    }
}

fn trim_frozen_processes(
    live: &ICoreWebView2Environment8,
    processes: &ICoreWebView2ProcessExtendedInfoCollection,
    frozen: &[ICoreWebView2],
) -> windows::core::Result<()> {
    let mut frozen_roots = std::collections::HashSet::new();
    // Selection can resume a controller between requesting and receiving the snapshot.
    for page in frozen {
        unsafe {
            let mut suspended = windows::core::BOOL::default();
            let paused = page
                .cast::<ICoreWebView2_3>()
                .is_ok_and(|view| view.IsSuspended(&mut suspended).is_ok() && suspended.as_bool());
            if paused {
                let mut id = 0;
                if page.cast::<ICoreWebView2_20>().is_ok_and(|view| view.FrameId(&mut id).is_ok()) {
                    frozen_roots.insert(id);
                }
            }
        }
    }
    if frozen_roots.is_empty() {
        return Ok(());
    }
    unsafe {
        let mut count = 0;
        processes.Count(&mut count)?;
        for i in 0..count {
            let process = processes.GetValueAtIndex(i)?;
            let info = process.ProcessInfo()?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER
                || !process.AssociatedFrameInfos().is_ok_and(|frames| {
                    frames_belong_to_frozen_tabs(&frames, &frozen_roots).unwrap_or(false)
                })
            {
                continue;
            }
            let mut pid = 0;
            info.ProcessId(&mut pid)?;
            if pid > 0 {
                trim_process(live, pid as u32);
            }
        }
    }
    Ok(())
}

fn frames_belong_to_frozen_tabs(
    frames: &ICoreWebView2FrameInfoCollection,
    frozen_roots: &std::collections::HashSet<u32>,
) -> windows::core::Result<bool> {
    unsafe {
        let iter = frames.GetIterator()?;
        let mut current = windows::core::BOOL::default();
        iter.HasCurrent(&mut current)?;
        let mut has_frames = false;
        while current.as_bool() {
            has_frames = true;
            if !frame_root(iter.GetCurrent()?).is_some_and(|root| frozen_roots.contains(&root)) {
                return Ok(false);
            }
            iter.MoveNext(&mut current)?;
        }
        Ok(has_frames)
    }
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


fn trim_process(env: &ICoreWebView2Environment8, pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
            false,
            pid,
        ) {
            // Revalidate ownership after acquiring the handle in case a process exited.
            if renderer_owned(env, pid).unwrap_or(false) {
                let _ = EmptyWorkingSet(h);
            }
            let _ = CloseHandle(h);
        }
    }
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
