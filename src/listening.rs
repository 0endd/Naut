//! Return resident pages to Windows once per foreground listening session.
//! This doesn't reduce committed bytes. Actively used pages can come back immediately.
use super::*;
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::EmptyWorkingSet,
        Threading::{
            GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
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
        self.listening.last = Some((id, Instant::now()));
        if let Some(page) = self.page()
            && let Ok(env) = page.environment().cast::<ICoreWebView2Environment8>()
        {
            let _ = release_resident_pages(&env);
        }
    }
}

// Only WebView2 processes belonging to this environment. Never trim the audio
// service or enumerate unrelated processes. Unsupported runtimes simply skip it.
fn process_ids(env: &ICoreWebView2Environment8) -> windows::core::Result<Vec<u32>> {
    unsafe {
        let list = env.GetProcessInfos()?;
        let mut count = 0;
        list.Count(&mut count)?;
        let mut ids = Vec::new();
        for i in 0..count {
            let info = list.GetValueAtIndex(i)?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if matches!(
                kind,
                COREWEBVIEW2_PROCESS_KIND_RENDERER
                    | COREWEBVIEW2_PROCESS_KIND_GPU
                    | COREWEBVIEW2_PROCESS_KIND_BROWSER
            ) {
                let mut pid = 0;
                info.ProcessId(&mut pid)?;
                if pid > 0 {
                    ids.push(pid as u32);
                }
            }
        }
        Ok(ids)
    }
}
pub fn trim_environment(view: &WebView) {
    if let Ok(env) = view.environment().cast::<ICoreWebView2Environment8>() {
        let _ = release_resident_pages(&env);
    }
}
pub fn trim_self() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
fn release_resident_pages(env: &ICoreWebView2Environment8) -> windows::core::Result<()> {
    let ids = process_ids(env)?;
    for pid in ids {
        unsafe {
            if let Ok(h) = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                false,
                pid,
            ) {
                // Revalidate ownership after acquiring the handle in case a process exited.
                if process_ids(env).is_ok_and(|live| live.contains(&pid)) {
                    let _ = EmptyWorkingSet(h);
                }
                let _ = CloseHandle(h);
            }
        }
    }
    Ok(())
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
