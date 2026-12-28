type Definition = (&'static str, &'static str, &'static [(u8, u16)]);
pub const DEFINITIONS: &[Definition] = &[
    ("quit", "Quit Naut", &[(3, 81)]),
    ("incognito", "New incognito tab", &[(3, 78)]),
    ("downloads", "Downloads", &[(1, 74)]),
    ("history", "History", &[(1, 72)]),
    ("stream", "Streamproof mode", &[(3, 83)]),
    ("lockPlayer", "Lock media player", &[(3, 76)]),
    ("mute", "Mute window", &[(3, 77)]),
    ("privacy", "Settings", &[(1, 188)]),
    ("new", "New tab", &[(1, 84)]),
    ("reopen", "Reopen closed tab", &[(3, 84)]),
    ("duplicate", "Duplicate tab", &[(3, 75)]),
    ("close", "Close tab", &[(1, 87), (1, 115)]),
    (
        "address",
        "Select address bar",
        &[(1, 76), (4, 68), (0, 117)],
    ),
    ("reload", "Reload", &[(1, 82), (0, 116)]),
    ("hardreload", "Hard reload", &[(3, 82), (1, 116)]),
    ("bookmark", "Bookmark page", &[(1, 68)]),
    ("bookmarks", "Bookmarks library", &[(1, 66)]),
    ("togglebar", "Bookmarks bar", &[(3, 66)]),
    ("next", "Next tab", &[(1, 9), (1, 34)]),
    ("prev", "Previous tab", &[(3, 9), (1, 33)]),
    ("tab1", "Jump to tab 1", &[(1, 49)]),
    ("tab2", "Jump to tab 2", &[(1, 50)]),
    ("tab3", "Jump to tab 3", &[(1, 51)]),
    ("tab4", "Jump to tab 4", &[(1, 52)]),
    ("tab5", "Jump to tab 5", &[(1, 53)]),
    ("tab6", "Jump to tab 6", &[(1, 54)]),
    ("tab7", "Jump to tab 7", &[(1, 55)]),
    ("tab8", "Jump to tab 8", &[(1, 56)]),
    ("tablast", "Jump to last tab", &[(1, 57)]),
    ("zoomin", "Zoom in", &[(1, 187), (1, 107)]),
    ("zoomout", "Zoom out", &[(1, 189), (1, 109)]),
    ("zoomreset", "Reset zoom", &[(1, 48), (1, 96)]),
    ("fullscreen", "Fullscreen", &[(0, 122)]),
    ("devtools", "Developer tools", &[(0, 123), (3, 73)]),
    ("player", "Media player", &[(4, 80)]),
    ("back", "Back", &[(4, 37)]),
    ("forward", "Forward", &[(4, 39)]),
];

pub fn label(modifiers: u8, key: u16) -> String {
    let key = match key {
        9 => "Tab",
        33 => "Page Up",
        34 => "Page Down",
        35 => "End",
        36 => "Home",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        107 => "Num +",
        109 => "Num −",
        187 => "+",
        188 => ",",
        189 => "−",
        190 => ".",
        112..=123 => &format!("F{}", key - 111),
        96..=105 => &format!("Num {}", key - 96),
        _ => &char::from_u32(u32::from(key)).unwrap_or('?').to_string(),
    };
    let mut result = String::new();
    for (bit, name) in [(1, "Ctrl"), (2, "Shift"), (4, "Alt")] {
        if modifiers & bit != 0 {
            result.push_str(name);
            result.push_str(" + ")
        }
    }
    result.push_str(key);
    result
}
