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
    pub toolbar_config: String,
    pub remember_sites: bool,
    pub match_site: bool,
    pub compact: bool,
    pub touch_density: bool,
    pub toolbar_title: bool,
    pub toolbar_overflow: Vec<String>,
    pub save_previews: bool,
    pub saver: bool,
    pub music_memory: bool,
    pub video_low_memory: bool,
    pub steady_playback: bool,
    pub popout_quality: u16,
    pub unload_idle: bool,
    pub warm: bool,
    pub prepare_input: bool,
    pub bar: bool,
    pub motion: bool,
    pub shortcuts: bool,
    #[serde(deserialize_with = "quick_items")]
    pub quick_hidden: Vec<String>,
    #[serde(deserialize_with = "quick_items")]
    pub quick_order: Vec<String>,
    pub key_bindings: crate::bindings::Map,
    pub toolbar_order: Vec<String>,
    pub toolbar_hidden: Vec<String>,
    pub toolbar_links: Vec<QuickLink>,
    pub quick_links: Option<Vec<QuickLink>>,
    pub clock: bool,
    pub sounds: bool,
    pub tone: String,
    pub volume: u8,
    pub master_volume: u16,
    pub zoom: u16,
    pub protect_downloads: bool,
    pub idm: bool,
    pub idm_min_mb: u32,
    pub winrar_extract: bool,
    pub winrar_delete: bool,
    pub auto_clear_downloads_days: u16,
    pub auto_clear_history_days: u16,
    pub strip_tracking: bool,
    pub devtools: bool,
    pub auto_update: bool,
    pub ublock: bool,
    pub signals: bool,
    pub strict: bool,
    pub ask: bool,
    pub camera_prompt: bool,
    pub microphone_prompt: bool,
    pub https: bool,
    pub cloudflare_dns: bool,
    pub tor: bool,
    pub tor_kill_switch: bool,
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
// Keep legacy menu layouts valid after moving uBlock into Extensions.
fn quick_items<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<String>, D::Error> {
    let mut keys = Vec::<String>::deserialize(de)?;
    keys.retain(|k| k != "ublock");
    Ok(keys)
}

impl Settings {
    // Only edited values cross the bridge. Apply the entire edit to a copy
    // of the newest state, including preferences changed in other windows.
    pub fn patched(&self, input: &str) -> crate::Result<Self> {
        let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(input)?;
        let mut next = self.clone();
        for (key, value) in fields {
            macro_rules! assign {
                ($($field:ident),*) => {
                    match key.as_str() {
                        $(stringify!($field) => next.$field=serde_json::from_value(value)?,)*
                        _ => return Err("Unknown setting.".into())
                    }
                }
            }
            assign!(
                theme,
                base_colour,
                accent_colour,
                picture_fit,
                picture_dim,
                desktop_dim,
                wallpaper,
                engine,
                toolbar_config,
                remember_sites,
                match_site,
                compact,
                touch_density,
                toolbar_title,
                toolbar_overflow,
                save_previews,
                saver,
                music_memory,
                video_low_memory,
                steady_playback,
                popout_quality,
                unload_idle,
                warm,
                prepare_input,
                bar,
                motion,
                shortcuts,
                quick_hidden,
                quick_order,
                key_bindings,
                toolbar_order,
                toolbar_hidden,
                toolbar_links,
                quick_links,
                clock,
                sounds,
                tone,
                volume,
                zoom,
                protect_downloads,
                idm,
                idm_min_mb,
                winrar_extract,
                winrar_delete,
                auto_clear_downloads_days,
                auto_clear_history_days,
                strip_tracking,
                devtools,
                auto_update,
                ublock,
                signals,
                strict,
                ask,
                camera_prompt,
                microphone_prompt,
                https,
                cloudflare_dns,
                tor,
                tor_kill_switch,
                stream_start,
                stream_border,
                stream_border_mode,
                stream_border_colour,
                stream_border_width,
                mute_start,
                close_last,
                new_foreground,
                resume_video,
                auto_pip,
                minimise_pip,
                background,
                dark_sites,
                recover_tabs,
                startup_restore,
                desktop_source,
                wallpaper_saver,
                wallpaper_motion
            );
        }
        Ok(next)
    }
}
impl Settings {
    /// Tab strip and accent, shared by the Windows frame and media player.
    pub fn theme_colours(&self) -> (&str, &str) {
        match self.theme.as_str() {
            "Custom" => (&self.base_colour, &self.accent_colour),
            "Ocean" => ("#0b1c2d", "#73ccff"),
            "Forest" => ("#0d211e", "#8ce4ba"),
            "Rose" => ("#281623", "#ffa2cc"),
            "Graphite" => ("#141517", "#ced1dc"),
            "Daylight" => ("#dfe1ee", "#6441c1"),
            _ => ("#14131e", "#c2acff"),
        }
    }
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
            toolbar_config: String::new(),
            remember_sites: false,
            match_site: false,
            compact: false,
            touch_density: false,
            toolbar_title: false,
            toolbar_overflow: Vec::new(),
            save_previews: true,
            saver: true,
            music_memory: true,
            video_low_memory: true,
            steady_playback: false,
            popout_quality: 720,
            unload_idle: true,
            warm: false,
            prepare_input: true,
            bar: true,
            motion: true,
            shortcuts: true,
            quick_hidden: Vec::new(),
            quick_order: Vec::new(),
            key_bindings: Default::default(),
            toolbar_order: Vec::new(),
            toolbar_hidden: vec![
                "history".into(),
                "library".into(),
                "volume".into(),
                "boost".into(),
                "mute".into(),
                "zoom".into(),
            ],
            toolbar_links: Vec::new(),
            quick_links: None,
            clock: false,
            sounds: true,
            tone: "Chime".into(),
            volume: 24,
            master_volume: 100,
            zoom: 100,
            protect_downloads: true,
            idm: true,
            idm_min_mb: 500,
            winrar_extract: true,
            winrar_delete: true,
            auto_clear_downloads_days: 0,
            auto_clear_history_days: 0,
            strip_tracking: true,
            devtools: false,
            auto_update: true,
            ublock: true,
            signals: true,
            strict: true,
            ask: false,
            camera_prompt: true,
            microphone_prompt: true,
            https: false,
            cloudflare_dns: false,
            tor: false,
            tor_kill_switch: false,
            stream_defaults_updated: true,
            stream_start: false,
            stream_border: true,
            stream_border_mode: "Protected".into(),
            stream_border_colour: "#38e59b".into(),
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
    pub fn use_idm(&self) -> bool {
        self.idm && !self.protect_downloads
    }
    pub fn auto_extract(&self) -> bool {
        self.winrar_extract && !self.protect_downloads
    }
    pub fn prewarm(&self) -> bool {
        self.warm && !(self.saver && self.prepare_input)
    }
    pub fn validate(&self) -> bool {
        let colour = |s: &str| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        };
        let valid_keys = |keys: &[String], valid: &[&str]| {
            let mut seen = std::collections::HashSet::new();
            keys.len() <= valid.len()
                && keys
                    .iter()
                    .all(|key| valid.contains(&key.as_str()) && seen.insert(key))
        };
        const TOOLS: &[&str] = &[
            "back",
            "forward",
            "reload",
            "extensions",
            "downloads",
            "incognito",
            "stream",
            "player",
            "history",
            "library",
            "volume",
            "boost",
            "mute",
            "zoom",
            "address",
            "bookmarksBar",
            "reopen",
            "duplicate",
            "fullscreen",
            "zoomout",
            "zoomreset",
            "new",
            "prev",
            "next",
            "togglebar",
            "hardreload",
            "lockPlayer",
            "privacy",
            "space:0",
            "space:1",
            "space:2",
            "space:3",
            "space:4",
            "space:5",
            "space:6",
            "space:7",
            "link:0",
            "link:1",
            "link:2",
            "link:3",
            "link:4",
            "link:5",
        ];
        use crate::menu_plan::QUICK;
        self.toolbar_config.len() <= 16384
            && self.quick_hidden.len() <= 32
            && self.quick_hidden.iter().all(|s| s.len() <= 40)
            && valid_keys(&self.quick_order, QUICK)
            && crate::bindings::valid(&self.key_bindings)
            && valid_keys(&self.toolbar_order, TOOLS)
            && valid_keys(&self.toolbar_hidden, TOOLS)
            && valid_keys(&self.toolbar_overflow, TOOLS)
            && self.toolbar_overflow.iter().all(|id| {
                !matches!(id.as_str(), "address" | "bookmarksBar") && !id.starts_with("space:")
            })
            && self.toolbar_links.len() <= 6
            && self.toolbar_links.iter().all(|link| {
                !link.name.trim().is_empty()
                    && link.name.chars().count() <= 32
                    && !link.name.chars().any(char::is_control)
                    && link.url.len() <= 2048
                    && !link.url.chars().any(char::is_control)
                    && crate::privacy::is_web(&link.url)
            })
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
            && matches!(self.tone.as_str(), "Chime" | "Bubble" | "Arcade" | "Custom")
            && matches!(self.popout_quality, 0 | 480 | 720 | 1080)
            && matches!(self.zoom, 75 | 80 | 90 | 100 | 110 | 125 | 150 | 175 | 200)
            && matches!(
                self.idm_min_mb,
                0 | 100 | 250 | 500 | 1024 | 1536 | 2048 | 2560 | 3072
            )
            && matches!(self.auto_clear_downloads_days, 0 | 1 | 2 | 7 | 30)
            && matches!(self.auto_clear_history_days, 0 | 1 | 2 | 7 | 30)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn old_quick_menus_preserve_other_settings() {
        let s: Settings = serde_json::from_str(r#"{"quick_order":["sounds","ublock","saver"],
            "quick_hidden":["ublock","tor"],"ublock":false,"zoom":110}"#).unwrap();
        assert!(s.validate() && !s.ublock && s.zoom == 110);
        assert_eq!(s.quick_order, ["sounds", "saver"]);
        assert_eq!(s.quick_hidden, ["tor"]);
        assert!(!crate::menu_plan::QUICK.contains(&"ublock"));
    }
    #[test]
    fn partial_edits_preserve_changes_from_other_windows() {
        let mut prefs = super::Settings::default();
        prefs.theme = "Ocean".into();
        let updated = prefs.patched(r#"{"zoom":110,"bar":false}"#).unwrap();
        let newer = updated.patched(r#"{"clock":false}"#).unwrap();
        assert!(newer.validate() && !newer.clock && !newer.bar);
        assert_eq!((newer.zoom, newer.theme.as_str()), (110, "Ocean"));
        assert!(updated.patched(r#"{"clock":"yes"}"#).is_err());
        assert!(updated.patched(r#"{"bar":true,"bogus":0}"#).is_err());
        assert!(!updated.bar);
        assert!(!updated.patched(r#"{"zoom":1}"#).unwrap().validate());
    }
    use super::*;
    #[test]
    fn customizable_toolbar_round_trip() {
        let mut s = Settings::default();
        s.toolbar_order = [
            "new",
            "space:0",
            "address",
            "forward",
            "bookmarksBar",
            "prev",
            "next",
        ]
        .map(String::from)
        .to_vec();
        s.toolbar_overflow = vec!["downloads".into(), "zoomout".into()];
        let json = serde_json::to_string(&s).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(restored.validate());
        assert_eq!(restored.toolbar_overflow, s.toolbar_overflow);
        assert_eq!(restored.toolbar_order, s.toolbar_order);
        for bad in ["address", "bookmarksBar", "space:0", "downloads", "unknown"] {
            s.toolbar_overflow.push(bad.into());
            assert!(!s.validate());
            s.toolbar_overflow.pop();
        }
    }
    #[test]
    fn defaults_and_validation() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert!(!s.prewarm());
        s.warm = true;
        assert!(!s.prewarm());
        s.prepare_input = false;
        assert!(s.prewarm());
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
        s.idm_min_mb = 3072;
        assert!(s.validate());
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
