use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Chord {
    pub modifiers: u8,
    pub key: u16,
}

pub type Map = BTreeMap<String, Chord>;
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

#[derive(Clone)]
pub struct Bindings {
    overrides: Rc<RefCell<Map>>,
    pub recording: Rc<Cell<bool>>,
}

impl Bindings {
    pub fn new(overrides: Map) -> Self {
        Self {
            overrides: Rc::new(RefCell::new(overrides)),
            recording: Rc::new(Cell::new(false)),
        }
    }
    pub fn apply(&self, overrides: &Map) {
        let mut current = self.overrides.borrow_mut();
        if *current != *overrides {
            *current = overrides.clone();
        }
    }
    pub fn action(&self, chord: Chord) -> Option<&'static str> {
        let overrides = self.overrides.borrow();
        DEFINITIONS.iter().find_map(|(id, _, defaults)| {
            overrides
                .get(*id)
                .map_or_else(
                    || defaults.contains(&(chord.modifiers, chord.key)),
                    |value| *value == chord,
                )
                .then_some(*id)
        })
    }
}

pub fn valid(overrides: &Map) -> bool {
    if overrides.len() > DEFINITIONS.len() {
        return false;
    }
    for (action, chord) in overrides {
        let valid_key = matches!(chord.key, 9 | 33..=40 | 48..=57 | 65..=90 | 96..=105 | 107 | 109 | 112..=123 | 187..=190);
        if !valid_key
            || chord.modifiers > 7
            || (chord.modifiers & 5 == 0 && !matches!(chord.key, 112..=123))
            || (chord.modifiers & 4 != 0 && matches!(chord.key, 9 | 115))
            || !DEFINITIONS.iter().any(|(id, _, _)| *id == action)
        {
            return false;
        }
        if DEFINITIONS.iter().any(|(id, _, defaults)| {
            *id != action
                && overrides.get(*id).map_or_else(
                    || defaults.contains(&(chord.modifiers, chord.key)),
                    |value| value == chord,
                )
        }) {
            return false;
        }
    }
    true
}
