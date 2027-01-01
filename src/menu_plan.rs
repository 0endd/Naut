//! Compute saved tool positions and the quick menu once per preference change.
//! The web controls still measure available pixels for overflow and drag previews.
use crate::Settings;
use serde::Serialize;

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
    "zoomout",
    "zoomreset",
    "new",
    "reopen",
    "duplicate",
    "fullscreen",
    "prev",
    "next",
    "togglebar",
    "hardreload",
    "lockPlayer",
    "privacy",
];
pub const QUICK: &[&str] = include!(concat!(env!("OUT_DIR"), "/quick-keys.rs"));
const SPACES: &[&str] = &[
    "space:0", "space:1", "space:2", "space:3", "space:4", "space:5", "space:6", "space:7",
];
const LINKS: &[&str] = &["link:0", "link:1", "link:2", "link:3", "link:4", "link:5"];

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    tool_nav: Vec<&'static str>,
    tool_buttons: Vec<&'static str>,
    tool_overflow: Vec<&'static str>,
    toolbar_palette: Vec<&'static str>,
    quick: Vec<&'static str>,
    shortcuts: std::collections::BTreeMap<String, String>,
}
fn ordered(saved: &[String], valid: &[&'static str]) -> Vec<&'static str> {
    let mut result = Vec::with_capacity(valid.len());
    for key in saved
        .iter()
        .map(String::as_str)
        .chain(valid.iter().copied())
    {
        if let Some(&id) = valid.iter().find(|&&v| v == key)
            && !result.contains(&id)
        {
            result.push(id)
        }
    }
    result
}
pub fn plan(p: &Settings) -> Plan {
    let order = &p.toolbar_order;
    let position = |id: &str| order.iter().position(|k| k == id);
    let mut entries = TOOLS.to_vec();
    entries.extend_from_slice(&LINKS[..p.toolbar_links.len().min(LINKS.len())]);
    let overflow: Vec<_> = p
        .toolbar_overflow
        .iter()
        .filter_map(|s| entries.iter().copied().find(|&id| id == s))
        .collect();
    entries.extend(SPACES.iter().copied().filter(|k| position(k).is_some()));
    entries.push("address");
    let mut left = vec![];
    let mut right = vec![];
    let mut palette = vec![];
    let split = position("address");
    let mut after = false;
    for id in ordered(order, &entries) {
        if id == "address" {
            after = true;
            continue;
        }
        if overflow.contains(&id) {
            continue;
        }
        let visible =
            TOOLS[..14].contains(&id) || id.starts_with("link:") || position(id).is_some();
        if !visible || p.toolbar_hidden.iter().any(|s| s == id) {
            if !id.starts_with("space:") {
                palette.push(id)
            }
        } else if split.map_or_else(|| TOOLS[..3].contains(&id), |_| !after) {
            left.push(id)
        } else {
            right.push(id)
        }
    }
    let marker = position("bookmarksBar");
    let side = if marker.zip(split).is_some_and(|(m, s)| m > s) {
        &mut right
    } else {
        &mut left
    };
    let insert = side
        .iter()
        .position(|id| marker.zip(position(id)).is_some_and(|(m, n)| m < n))
        .unwrap_or(side.len());
    side.insert(insert, "bookmarksBar");
    if let Some(&id) = SPACES.iter().find(|id| position(id).is_none()) {
        palette.insert(0, id)
    }
    Plan {
        tool_nav: left,
        tool_buttons: right,
        tool_overflow: overflow,
        toolbar_palette: palette,
        quick: ordered(&p.quick_order, QUICK),
        shortcuts: p
            .key_bindings
            .iter()
            .map(|(id, key)| (id.clone(), crate::bindings::label(key.modifiers, key.key)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_saved_lanes_preserve_order() {
        let mut p = Settings::default();
        let base = plan(&p);
        assert_eq!(base.tool_nav, ["back", "forward", "reload", "bookmarksBar"]);
        assert_eq!(
            base.tool_buttons,
            ["extensions", "downloads", "incognito", "stream", "player"]
        );
        assert_eq!(base.quick, QUICK);
        p.toolbar_order = [
            "reload",
            "space:0",
            "address",
            "back",
            "bookmarksBar",
            "extensions",
        ]
        .map(String::from)
        .to_vec();
        p.toolbar_overflow = vec!["downloads".into()];
        p.quick_order = vec!["sounds".into(), "ublock".into()];
        let r = plan(&p);
        assert_eq!(r.tool_nav, ["reload", "space:0"]);
        assert_eq!(r.tool_overflow, ["downloads"]);
        assert_eq!(&r.tool_buttons[..3], ["back", "bookmarksBar", "extensions"]);
        assert_eq!(r.toolbar_palette[0], "space:1");
        assert_eq!(&r.quick[..2], ["sounds", "pageZoom"]);
        assert!(!r.quick.contains(&"ublock"));
    }
}
