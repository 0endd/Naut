//! Build the quick menu and its list of valid preference keys from one definition.
use std::{fmt::Write, fs, path::Path};

const TOGGLES: &[(&str, &str, &str, &str)] = &[
    ("tor", "tor", "Tor network", "Privacy network"),
    ("tor_kill_switch", "lock", "Kill switch", ""),
    ("ublock", "shield", "uBlock Origin", "Browsing"),
    ("saver", "speed", "Memory saver", ""),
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
<button role="menuitem" data-zoom="zoomin" title="Zoom in" aria-label="Zoom in" data-symbol="plus"></button></div>"#,
    );
    let mut keys = vec!["pageZoom"];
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
            "ublock" => "Applies to all tabs. Reload open pages after switching.",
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
