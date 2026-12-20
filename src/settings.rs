use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub struct QuickLink {
    pub name: String,
    pub url: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub base_colour: String,
    pub accent_colour: String,
    pub picture_fit: String,
    pub picture_dim: u8,
    pub desktop_dim: u8,
    pub wallpaper: String,
    pub engine: String,
    pub remember_sites: bool,
    pub match_site: bool,
    pub compact: bool,
    pub saver: bool,
    pub music_memory: bool,
    pub unload_idle: bool,
    pub warm: bool,
    pub bar: bool,
    pub motion: bool,
    pub shortcuts: bool,
    pub quick_hidden: Vec<String>,
    pub quick_links: Option<Vec<QuickLink>>,
    pub clock: bool,
    pub sounds: bool,
    pub tone: String,
    pub volume: u8,
    pub master_volume: u16,
    pub zoom: u16,
    pub idm: bool,
    pub idm_min_mb: u32,
    pub winrar_extract: bool,
    pub winrar_delete: bool,
    pub auto_clear_downloads_days: u16,
    pub auto_clear_history_days: u16,
    pub strip_tracking: bool,
    pub devtools: bool,
    pub ublock: bool,
    pub signals: bool,
    pub strict: bool,
    pub ask: bool,
    pub camera_prompt: bool,
    pub microphone_prompt: bool,
    pub https: bool,
    pub cloudflare_dns: bool,
    pub stream_defaults_updated: bool,
    pub stream_start: bool,
    pub stream_border: bool,
    pub stream_border_mode: String,
    pub stream_border_colour: String,
    pub stream_border_width: u8,
    pub mute_start: bool,
    pub close_last: bool,
    pub new_foreground: bool,
    pub resume_video: bool,
    pub auto_pip: bool,
    pub minimise_pip: bool,
    pub background: bool,
    pub dark_sites: bool,
    pub recover_tabs: bool,
    pub startup_restore: bool,
    pub desktop_source: String,
    pub wallpaper_saver: bool,
    pub wallpaper_motion: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "Dusk".into(),
            base_colour: "#171526".into(),
            accent_colour: "#c2acff".into(),
            picture_fit: "Fill".into(),
            picture_dim: 25,
            desktop_dim: 0,
            wallpaper: "Alpine".into(),
            engine: "DuckDuckGo".into(),
            remember_sites: false,
            match_site: false,
            compact: false,
            saver: true,
            music_memory: true,
            unload_idle: true,
            warm: true,
            bar: true,
            motion: true,
            shortcuts: true,
            quick_hidden: Vec::new(),
            quick_links: None,
            clock: false,
            sounds: true,
            tone: "Chime".into(),
            volume: 24,
            master_volume: 100,
            zoom: 100,
            idm: true,
            idm_min_mb: 500,
            winrar_extract: true,
            winrar_delete: true,
            auto_clear_downloads_days: 0,
            auto_clear_history_days: 0,
            strip_tracking: true,
            devtools: false,
            ublock: true,
            signals: true,
            strict: true,
            ask: false,
            camera_prompt: true,
            microphone_prompt: true,
            https: false,
            cloudflare_dns: false,
            stream_defaults_updated: true,
            stream_start: false,
            stream_border: true,
            stream_border_mode: "Protected".into(),
            stream_border_colour: "#ff3b5c".into(),
            stream_border_width: 1,
            mute_start: false,
            close_last: true,
            new_foreground: true,
            resume_video: true,
            auto_pip: true,
            minimise_pip: true,
            background: true,
            dark_sites: false,
            recover_tabs: false,
            startup_restore: false,
            desktop_source: "Auto".into(),
            wallpaper_saver: true,
            wallpaper_motion: true,
        }
    }
}
impl Settings {
    pub fn shortcut_origins(&self) -> std::collections::HashSet<String> {
        self.quick_links
            .iter()
            .flatten()
            .filter_map(|q| crate::icons::origin(&q.url))
            .collect()
    }
    pub fn prewarm(&self) -> bool {
        self.warm
    }
    pub fn validate(&self) -> bool {
        let colour = |s: &str| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        };
        self.quick_hidden.len() <= 32
            && self.quick_hidden.iter().all(|s| s.len() <= 40)
            && self.quick_links.as_ref().is_none_or(|links| {
                links.len() <= 10
                    && links.iter().all(|link| {
                        !link.name.trim().is_empty()
                            && link.name.chars().count() <= 32
                            && link.url.len() <= 2048
                            && crate::privacy::is_web(&link.url)
                    })
            })
            && colour(&self.base_colour)
            && colour(&self.accent_colour)
            && colour(&self.stream_border_colour)
            && matches!(
                self.stream_border_mode.as_str(),
                "Protected" | "Unprotected"
            )
            && matches!(self.stream_border_width, 1..=4)
            && matches!(self.picture_fit.as_str(), "Fill" | "Fit")
            && self.picture_dim <= 85
            && self.desktop_dim <= 85
            && (matches!(self.desktop_source.as_str(), "Auto" | "Windows")
                || self
                    .desktop_source
                    .strip_prefix("Monitor")
                    .is_some_and(|v| v.parse::<u8>().is_ok()))
            && matches!(
                self.theme.as_str(),
                "Dusk" | "Ocean" | "Forest" | "Rose" | "Graphite" | "Daylight" | "Custom"
            )
            && matches!(
                self.wallpaper.as_str(),
                "Alpine"
                    | "Aurora"
                    | "Sunset"
                    | "Midnight"
                    | "Solid"
                    | "Picture"
                    | "Desktop"
                    | "Video"
            )
            && matches!(
                self.engine.as_str(),
                "DuckDuckGo" | "Brave" | "Google" | "Bing" | "Startpage" | "Wikipedia"
            )
            && self.volume <= 100
            && self.master_volume <= 200
            && matches!(self.tone.as_str(), "Chime" | "Bubble" | "Arcade")
            && matches!(self.zoom, 75 | 80 | 90 | 100 | 110 | 125 | 150 | 175 | 200)
            && matches!(self.idm_min_mb, 0 | 100 | 250 | 500 | 1024)
            && matches!(self.auto_clear_downloads_days, 0 | 1 | 2 | 7 | 30)
            && matches!(self.auto_clear_history_days, 0 | 1 | 2 | 7 | 30)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_validation() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.prewarm());
        s.warm = false;
        assert!(!s.prewarm());
        s.warm = true;
        assert!(
            s.validate()
                && s.ublock
                && s.winrar_extract
                && s.winrar_delete
                && s.idm_min_mb == 500
                && s.auto_clear_downloads_days == 0
                && s.auto_clear_history_days == 0
                && s.strip_tracking
                && !s.devtools
                && !s.startup_restore
                && s.strict
                && s.signals
                && s.resume_video
                && s.auto_pip
                && !s.stream_start
                && s.stream_border_width == 1
                && s.stream_border
                && s.master_volume == 100
        );
        s.master_volume = 201;
        assert!(!s.validate());
        s.master_volume = 200;
        assert!(s.validate());
        s.stream_border_colour = "red".into();
        assert!(!s.validate());
        s.stream_border_colour = "#ff3b5c".into();
        s.stream_border_width = 9;
        assert!(!s.validate());
        s.stream_border_width = 2;
        assert!(!s.remember_sites);
        s.theme = "Custom".into();
        s.wallpaper = "Picture".into();
        assert!(s.validate());
        s.base_colour = "#1234ab;".into();
        assert!(!s.validate());
        s.base_colour = "#1234ab".into();
        s.picture_dim = 86;
        assert!(!s.validate());
        s.picture_dim = 32;
        s.zoom = 0;
        assert!(!s.validate());
    }
}
