//! A dead top-level renderer can be replaced without restarting the browser.
//! Do not discard pages on a hang, subframe failure or GPU restart.
use super::*;

pub fn observe(view: &WebView, id: u64, proxy: Proxy) -> Result<()> {
    let hwnd = view.hwnd().0 as isize;
    let mut token = 0;
    unsafe {
        view.webview().add_ProcessFailed(
            &webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                        let _ = proxy.send_event(Msg::PageExited(id, hwnd));
                    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE {
                        let _ = proxy.send_event(Msg::PageStalled(id, hwnd));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn clear_renderer(tab: &mut Tab) {
    tab.stalled = None;
    tab.page = None;
    tab.loading = false;
    tab.awaiting_response = false;
    tab.unloaded = false;
    tab.crashed = !tab.url.is_empty();
    tab.warm_until = None;
    tab.sleep_at = None;
    tab.idle_unload_at = None;
    tab.suspend_after = None;
    tab.playing = false;
    tab.has_media = false;
    tab.video_active_until = None;
    tab.audio_grace_until = None;
    tab.reduced = false;
}

impl Tab {
    pub(super) fn still_stalled(&self) -> bool {
        self.stalled.is_some_and(|(hwnd, at)| {
            at.elapsed() >= Duration::from_secs(1)
                && privacy::is_web(&self.url)
                && self.page.as_ref().is_some_and(|p| p.hwnd().0 as isize == hwnd)
        })
    }
}

impl Browser {
    // One outstanding probe per native hang report, no polling. Never
    // replace a live document unless the user explicitly requests reload.
    pub(super) fn check_stall(&mut self, id: u64, hwnd: isize) {
        let tab = &mut self.tabs[self.active];
        if tab.id != id || tab.reduced || tab.stalled.is_some() { return; }
        let Some(page) = tab.page.as_ref().filter(|p| p.hwnd().0 as isize == hwnd) else { return };
        let token = Instant::now();
        let proxy = self.proxy.clone();
        if page.evaluate_script_with_callback("true", move |response| {
            if response == "true" { let _ = proxy.send_event(Msg::PageResponded(id, token)); }
        }).is_ok() {
            tab.stalled = Some((hwnd, token));
        }
    }

    pub fn page_exited(&mut self, id: u64, hwnd: isize) {
        // A delayed failure from a discarded view must not remove its replacement.
        let owns =
            |t: &Tab| t.id == id && t.page.as_ref().is_some_and(|v| v.hwnd().0 as isize == hwnd);
        if self.prepared.as_ref().is_some_and(owns) {
            self.prepared = None;
            return;
        }
        let Some(index) = self.tabs.iter().position(owns) else {
            return;
        };
        if self.player.as_ref().is_some_and(|p| p.source == id) {
            self.end_player();
        }
        if self.probe.is_some_and(|(source, _)| source == id) {
            self.probe = None;
        }
        if self.min_probe.is_some_and(|(source, _)| source == id) {
            self.min_probe = None;
        }
        if self.video_cache_low == Some(id) {
            self.video_cache_low = None;
        }
        if self
            .pending_protocol
            .as_ref()
            .is_some_and(|(_, source, _)| *source == id)
        {
            self.pending_protocol = None;
        }
        clear_renderer(&mut self.tabs[index]);
        self.tor_scripts.remove(&id);
        if self.active == index {
            self.clipped.set(false);
            self.clear_extension_panel();
            self.exit_page_fullscreen(false);
            self.panel.clear();
            self.layout();
            self.render();
            if self.tray.is_none() && self.window.is_focused() {
                self.focus();
            }
        }
    }
}

#[test]
fn failure_keeps_target_and_privacy_but_clears_playback() {
    let mut tab = Tab::new(41);
    tab.private = true;
    tab.url = "https://example.org/".into();
    tab.playing = true;
    tab.loading = true;
    tab.zoom = 125;
    tab.volume = 57;
    tab.sleep_at = Some(Instant::now());
    clear_renderer(&mut tab);
    assert!(tab.crashed && tab.private && !tab.unloaded && !tab.playing && !tab.loading);
    assert_eq!((tab.id, tab.zoom, tab.volume), (41, 125, 57));
    assert!(tab.sleep_at.is_none());
    assert_eq!(tab.url, "https://example.org/");
    tab.url.clear();
    clear_renderer(&mut tab);
    assert!(!tab.crashed);
}
