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
#[path = "shortcut_data.rs"]
mod data;
pub use data::{DEFINITIONS, label};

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

pub fn rejection(overrides: &Map, action: &str, chord: Chord) -> Option<String> {
    if chord.key == 0
        || chord.modifiers > 7
        || (chord.modifiers & 5 == 0 && !matches!(chord.key, 112..=123))
        || (chord.modifiers & 4 != 0 && matches!(chord.key, 9 | 115))
    {
        return Some("Use Ctrl or Alt with a supported key, or a function key.".into());
    }
    if !matches!(chord.key, 9 | 33..=40 | 48..=57 | 65..=90 | 96..=105 | 107 | 109 | 112..=123 | 187..=190)
        || !DEFINITIONS.iter().any(|(id, _, _)| *id == action)
    {
        return Some("That key cannot be assigned.".into());
    }
    DEFINITIONS.iter().find_map(|(id, name, defaults)| {
        let taken = *id != action
            && overrides.get(*id).map_or_else(
                || defaults.contains(&(chord.modifiers, chord.key)),
                |current| *current == chord,
            );
        taken.then(|| format!("Already assigned to {name}."))
    })
}
pub fn retain_supported(overrides: &mut Map) {
    overrides.retain(|action, _| DEFINITIONS.iter().any(|(id, _, _)| *id == action));
}

#[test]
fn retired_actions_do_not_reset_other_preferences() {
    let mut settings = crate::Settings::default();
    settings.zoom = 110;
    settings.key_bindings.insert("removedAction".into(), Chord { modifiers: 3, key: 65 });
    settings.key_bindings.insert("reload".into(), Chord { modifiers: 1, key: 82 });
    retain_supported(&mut settings.key_bindings);
    assert!(settings.validate());
    assert_eq!(settings.key_bindings.len(), 1);
    assert!(settings.key_bindings.contains_key("reload"));
    assert_eq!(settings.zoom, 110);
}

pub fn valid(overrides: &Map) -> bool {
    overrides.len() <= DEFINITIONS.len()
        && overrides
            .iter()
            .all(|(id, chord)| rejection(overrides, id, *chord).is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_editor_shares_saved_binding_rules() {
        let mut overrides = Map::new();
        let ctrl_l = Chord {
            modifiers: 1,
            key: 76,
        };
        assert_eq!(label(3, 76), "Ctrl + Shift + L");
        assert_eq!(label(0, 117), "F6");
        assert_eq!(label(1, 109), "Ctrl + Num −");
        assert_eq!(
            rejection(&overrides, "player", ctrl_l).as_deref(),
            Some("Already assigned to Select address bar.")
        );
        overrides.insert(
            "address".into(),
            Chord {
                modifiers: 1,
                key: 81,
            },
        );
        assert!(rejection(&overrides, "player", ctrl_l).is_none());
        overrides.insert("player".into(), ctrl_l);
        assert!(valid(&overrides));
        assert!(
            rejection(
                &overrides,
                "player",
                Chord {
                    modifiers: 4,
                    key: 115
                }
            )
            .is_some()
        );
    }
}
