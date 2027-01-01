//! Build the quick menu and its list of valid preference keys from one definition.
use std::{fmt::Write, fs, path::Path};

const TOGGLES: &[(&str, &str, &str, &str)] = &[
    ("tor", "tor", "Tor network", "Privacy network"),
    ("tor_kill_switch", "lock", "Kill switch", ""),
    ("saver", "speed", "Memory saver", "Browsing"),
    ("dark_sites", "globe", "Dark mode for sites", "Appearance"),
    ("match_site", "palette", "Match website colour", ""),
    ("wallpaper_saver", "landscape", "Low-power wallpaper", ""),
    ("auto_pip", "player", "Pop out on tab switch", "Media"),
    ("minimise_pip", "screen", "Pop out on minimise", ""),
    ("background", "sound", "Keep playing on close", ""),
    ("sounds", "sound", "Interface sounds", ""),
];
const LINKS: &[(&str, &str, &str)] = &[
    ("puzzle", "puzzle", "Extensions"),
    ("palette", "landscape", "Wallpapers"),
    ("shield", "shield", "Privacy"),
    ("globe", "history", "Sessions"),
];

pub fn generate(out: &Path) {
    println!("cargo:rerun-if-changed=src/quick_menu_markup.rs");
    let mut menu = String::from(
        r#"<template id="quickTemplate">
<div class="quickHeading">Quick settings<button role="menuitem" data-section="menu" aria-label="Edit quick settings" title="Edit quick settings" data-symbol="pencil"></button></div>
<div class="quickZoom" role="group" aria-label="Page zoom" data-quick-display="pageZoom" data-editor-icon="search">Page zoom
<button role="menuitem" data-zoom="zoomout" title="Zoom out" aria-label="Zoom out" data-symbol="min"></button>
<button role="menuitem" data-zoom="zoomreset" title="Reset page zoom" aria-label="Reset page zoom"></button>
<button role="menuitem" data-zoom="zoomin" title="Zoom in" aria-label="Zoom in" data-symbol="plus"></button></div>
<div class="quickVolume" role="group" aria-label="Master volume" data-quick-display="masterVolume" data-editor-icon="sound">
<label for="quickMaster">Volume</label>
<input id="quickMaster" type="range" min="0" max="200" step="1" value="100" aria-label="Master volume" title="Naut volume. Above 100% boosts supported audio.">
<button type="button" title="Reset to 100%" aria-label="Reset volume to 100%">100%</button></div>"#,
    );
    let mut keys = vec!["pageZoom", "masterVolume"];
    for &(key, icon, label, section) in TOGGLES {
        keys.push(key);
        if !section.is_empty() {
            write!(
                menu,
                r#"<div class="quickSection" role="separator" aria-label="{section}"></div>"#
            )
            .unwrap();
        }
        let tip = match key {
            "tor" => {
                "Route traffic through Tor and limit fingerprinting. Reload open pages after switching."
            }
            "tor_kill_switch" => "Block web traffic unless Tor is connected.",
            _ => label,
        };
        write!(menu,r#"<button role="menuitemcheckbox" data-toggle="{key}" data-quick-display="{key}" data-symbol="{icon}" aria-label="{label}" title="{tip}">{label}<i aria-hidden="true"></i></button>"#).unwrap();
    }
    keys.push("history");
    menu.push_str(r#"<div class="torStatus" role="status" hidden></div>
<button class="historyItem" role="menuitem" data-quick-display="history" data-open="history" data-symbol="history" aria-label="History">History<kbd>Ctrl + H</kbd></button><div class="quickLinks">"#);
    for &(key, icon, label) in LINKS {
        keys.push(key);
        write!(menu,r#"<button role="menuitem" data-section="{key}" data-quick-display="{key}" data-symbol="{icon}" aria-label="{label}">{label}</button>"#).unwrap();
    }
    menu.push_str(r#"</div><button class="customizeAction" role="menuitem" data-section="toolbar" data-symbol="palette">Customize toolbar</button>
<button class="allSettings" role="menuitem" data-open="privacy" data-symbol="gear">All settings<kbd>Ctrl + ,</kbd></button></template>"#);
    fs::write(out.join("quick-menu.html"), menu).unwrap();
    fs::write(out.join("quick-keys.rs"), format!("&{keys:?}")).unwrap();
}
