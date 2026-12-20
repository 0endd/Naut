use super::*;
use std::rc::Rc;
use tao::event_loop::EventLoop;

impl Browser {
    // A private window closes normally. A mixed window keeps only its regular tabs.
    pub fn close_window(&mut self) -> Result<bool> {
        if self.tray.is_some() {
            return Ok(false);
        }
        if !self.prefs.background || self.incognito || self.tabs.iter().all(|t| t.private) {
            return Ok(true);
        }
        let tray = tray::Tray::new(self.hwnd(), self.path.parent().unwrap(), self.proxy.clone())
            .map_err(|_| "Windows could not create a tray icon. Press Ctrl+Shift+Q to quit.")?;
        self.exit_page_fullscreen(true);
        self.min_probe = None;
        self.cancel_probe();
        for i in 0..self.tabs.len() {
            self.capture_video_progress_tab(i);
        }
        self.end_player();
        self.menu_region(&[]);
        let active_id = self.tabs[self.active].id;
        self.tabs.retain(|t| !t.private);
        self.active = self
            .tabs
            .iter()
            .position(|t| t.id == active_id)
            .unwrap_or(0);
        self.prepared = None;
        self.prepare_at = None;
        self.extension_panel = None;
        self.tray = Some(tray);
        self.window.set_visible(false);
        self.panel.clear();
        // Tell the controls to release the wallpaper before freezing their renderer.
        let _ = self
            .ui
            .evaluate_script("window.closeMenu?.();window.setMinimised?.(true)");
        let _ = self.ui.set_visible(false);
        self.set_ui_low(true);
        purge_memory(&self.ui);
        sleep_silent(&self.ui);
        let _ = self.blocker.anchor().set_memory_usage_level(wry::MemoryUsageLevel::Low);
        let _ = sleep_silent(self.blocker.anchor());
        // The live resize hook otherwise retains a controller for the active page.
        resize::track(self.hwnd(), &self.ui, None, None, self.margins(), None);
        let now = Instant::now();
        for tab in &mut self.tabs {
            if tab.url.is_empty() {
                tab.page = None;
            }
            tab.sleep_at = None;
            if let Some(page) = &tab.page {
                let _ = page.set_visible(false);
                let _ = page.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                tab.reduced = true;
                // Do not force GC or suspend a player during the transition.
                if !tab.playing && silent(page) {
                    purge_memory(page);
                    gc(page);
                    tab.sleep_at = Some(now + Duration::from_secs(2));
                }
            }
        }
        listening::trim_environment(&self.ui);
        listening::trim_self();
        self.park_at = Some(now + Duration::from_secs(4));
        Ok(false)
    }
    pub fn restore_window(&mut self) {
        if self.tray.take().is_none() {
            return;
        }
        self.park_at = None;
        self.painting.borrow_mut().clear();
        self.ui_low.set(false);
        wake(&self.ui);
        let _ = self.ui.set_visible(true);
        self.window.set_visible(true);
        self.window.set_minimized(false);
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if i != self.active && !self.prefs.saver {
                if let Some(page) = &tab.page {
                    wake(page);
                }
                tab.reduced = false;
                tab.sleep_at = None;
            }
        }
        if !self.deferred_icons.is_empty() {
            let icons: std::collections::BTreeMap<_, _> = self
                .deferred_icons
                .drain()
                .filter_map(|key| self.icons.get(&key).map(|value| (key, value)))
                .collect();
            if let Ok(json) = serde_json::to_string(&icons) {
                let _ = self.ui.evaluate_script(&format!("setIcons({json})"));
            }
        }
        self.select_tab(self.active, false);
        self.render();
        self.set_minimised(false);
        unsafe {
            let _ = SetForegroundWindow(self.hwnd());
        }
    }
    pub fn can_park(&mut self) -> bool {
        if self.tray.is_none() || self.park_at.is_none_or(|t| t > Instant::now()) {
            return false;
        }
        self.park_at = None;
        if self.pending.counts() != [0, 0, 0] {
            return false;
        }
        if self.processing || self.downloads.busy() {
            self.park_at = Some(Instant::now() + Duration::from_secs(15));
            return false;
        }
        // Only drop the browser runtime when all sites have passed the usual
        // idle-page checks. Keep temporary profiles, music and form edits live.
        if self
            .tabs
            .iter()
            .any(|t| t.page.is_some() || t.loading || t.playing || t.is_settings())
        {
            return false;
        }
        if self.tabs.iter().all(|t| t.url.is_empty()) {
            return true;
        }
        self.saved_profile
            && self.prefs.recover_tabs
            && self.tabs.len() <= 500
            && self.tabs.iter().all(|t| {
                t.url.is_empty() || t.unloaded && privacy::is_web(&t.url) && t.url.len() <= 8192
            })
            && self.recovery.save(&self.tabs, self.active, false).is_ok()
            && self.recovery.resume_token().is_some()
    }
}

// At rest only the native event loop, window and icon remain. No polling.
pub fn wait_in_tray(
    events: &mut EventLoop<Msg>,
    window: Rc<Window>,
    tray: tray::Tray,
    receiver: Option<crate::instance::Receiver>,
    token: Option<String>,
) -> Result<()> {
    let mut restore = false;
    let mut open_url: Option<String> = None;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Msg::TrayOpen) => {
                restore = true;
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(Msg::ExternalUrl(url)) => {
                restore = true;
                open_url = url;
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(Msg::TrayQuit)
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(receiver);
    drop(tray);
    drop(window);
    if restore {
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        if let Some(token) = token {
            cmd.arg(format!("--resume-naut={token}"));
        }
        if let Some(url) = open_url {
            cmd.arg(url);
        }
        cmd.spawn()?;
    }
    Ok(())
}
