//! Build-time markup for the static settings rows. The runtime binds existing
//! elements to the live settings, keyboard shortcuts and other interactive cards.
use serde_json::Value;
#[path = "quick_menu_markup.rs"]
mod quick_menu;
#[path = "shortcut_data.rs"]
mod shortcuts;
use std::{fmt::Write, fs, path::Path};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn label(value: &Value) -> String {
    match value {
        Value::String(s) => escape(s),
        Value::Number(n) => n.to_string(),
        _ => panic!("Invalid settings option {value}"),
    }
}
fn row(html: &mut String, entry: &Value) {
    let key = entry[0].as_str().expect("setting key");
    assert!(key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'));
    let title = label(&entry[1]);
    let detail = escape(entry[2].as_str().unwrap_or(""));
    write!(html, r#"<div class="row"><div><h3>{title}</h3>"#).unwrap();
    if key != "keys" && !detail.is_empty() {
        write!(html, "<p>{detail}</p>").unwrap()
    }
    if title == "This window" {
        html.push_str(r#"<p id="sessionNote"></p>"#)
    }
    html.push_str("</div>");
    let attrs = format!(r#"aria-label="{title}" data-pref="{key}""#);
    if let Some(options) = entry[3].as_array() {
        let numeric = options
            .first()
            .is_some_and(|v| v.is_number() || v[0].is_number());
        let kind = if numeric { " data-number" } else { "" };
        write!(html, "<select {attrs}{kind}>").unwrap();
        let suffix = match key {
            "zoom" => "%",
            "stream_border_width" => " px",
            _ => "",
        };
        for option in options {
            let (value, text) = if option.is_array() {
                (label(&option[0]), label(&option[1]))
            } else {
                (label(option), format!("{}{suffix}", label(option)))
            };
            write!(html, r#"<option value="{value}">{text}</option>"#).unwrap();
        }
        html.push_str("</select>");
    } else {
        match key {
            "info" => (),
            "keys" => write!(html, "<kbd>{detail}</kbd>").unwrap(),
            "volume" => write!(html, r#"<input {attrs} type="range" min="0" max="100">"#).unwrap(),
            "reset" | "preview" => write!(
                html,
                r#"<button {attrs} class="outline">{}</button>"#,
                if key == "reset" { "Reset" } else { "Play" }
            )
            .unwrap(),
            _ => write!(
                html,
                r#"<button {attrs} class="switch" role="switch"></button>"#
            )
            .unwrap(),
        }
    }
    html.push_str("</div>");
}
pub fn generate(out: &Path) -> Vec<String> {
    quick_menu::generate(out);
    println!("cargo:rerun-if-changed=src/shortcut_data.rs");
    println!("cargo:rerun-if-changed=src/settings_pages.json");
    println!("cargo:rerun-if-changed=src/settings_markup.rs");
    let pages: Vec<(String, String, Vec<(String, Vec<Value>)>)> =
        serde_json::from_str(include_str!("settings_pages.json")).unwrap();
    let mut nav = String::new();
    let mut body = String::new();
    let mut engines = Vec::new();
    let mut keys = std::collections::HashSet::new();
    let mut controls = std::collections::HashSet::new();
    for (title, key, sections) in pages {
        assert!(keys.insert(key.clone()), "duplicate settings page {key}");
        let title = escape(&title);
        let divider = match key.as_str() {
            "shield" => "Privacy &amp; data",
            "globe" => "Browser",
            "palette" => "Customize",
            "player" => "Media",
            _ => "",
        };
        if !divider.is_empty() {
            write!(nav, r#"<div class="navGroup">{divider}</div>"#).unwrap()
        }
        write!(
            nav,
            r#"<button data-section="{}">{title}</button>"#,
            escape(&key)
        )
        .unwrap();
        write!(
            body,
            r#"<section data-category="{}" hidden><h1>{title}</h1>"#,
            escape(&key)
        )
        .unwrap();
        if key == "keyboard" {
            body.push_str(r#"<div class="group"><div class="row"><div><h3>Keyboard shortcuts</h3><p>Select Change and press a shortcut. Press Esc to cancel.</p><p id="shortcutMessage" role="status"></p></div><button class="outline" id="resetBindings">Restore all</button></div>"#);
            body.push_str("</div>");
            let mut assigned = std::collections::HashSet::new();
            for (group, ids) in [
                (
                    "Tabs and windows",
                    "new incognito reopen duplicate close next prev quit",
                ),
                (
                    "Navigation",
                    "address back forward reload hardreload history downloads",
                ),
                ("Bookmarks", "bookmark bookmarks togglebar"),
                (
                    "View and tools",
                    "zoomin zoomout zoomreset fullscreen privacy devtools",
                ),
                ("Media and capture", "player lockPlayer mute stream"),
                (
                    "Jump to tab",
                    "tab1 tab2 tab3 tab4 tab5 tab6 tab7 tab8 tablast",
                ),
            ] {
                let jumps = group == "Jump to tab";
                if jumps {
                    write!(
                        body,
                        r#"<details class="prefMore"><summary>{group}</summary>"#
                    )
                    .unwrap();
                } else {
                    write!(body, r#"<h2 class="sectionHeading">{group}</h2>"#).unwrap();
                }
                body.push_str(r#"<div class="group">"#);
                for action in ids.split_whitespace() {
                    let (id, caption, defaults) = shortcuts::DEFINITIONS
                        .iter()
                        .find(|(id, _, _)| *id == action)
                        .expect("unknown shortcut in settings");
                    assert!(assigned.insert(action), "duplicate shortcut in settings");
                    let caption = escape(caption);
                    let keys = defaults
                        .iter()
                        .map(|&(m, k)| shortcuts::label(m, k))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    write!(body,r#"<div class="row" data-shortcut="{}"><div><h3>{caption}</h3><kbd>{}</kbd></div><div class="wallActions"><button type="button" class="outline" aria-label="Change {caption}">Change</button><button type="button" class="outline" data-reset-bind disabled>Reset</button></div></div>"#,escape(id),escape(&keys)).unwrap();
                }
                body.push_str("</div>");
                if jumps {
                    body.push_str("</details>");
                }
            }
            assert_eq!(
                assigned.len(),
                shortcuts::DEFINITIONS.len(),
                "missing shortcut in settings"
            );
        }
        for (title, entries) in sections {
            let more = matches!(
                title.as_str(),
                "Advanced" | "Internet Download Manager" | "Auto-extraction"
            );
            if more {
                write!(
                    body,
                    r#"<details class="prefMore"><summary>{}</summary>"#,
                    escape(&title)
                )
                .unwrap()
            } else if !title.is_empty() {
                write!(
                    body,
                    r#"<h2 class="sectionHeading">{}</h2>"#,
                    escape(&title)
                )
                .unwrap()
            }
            body.push_str(r#"<div class="group">"#);
            let has_engine = entries.iter().any(|e| e[0] == "engine");
            let has_updates = entries.iter().any(|e| e[0] == "auto_update");
            for entry in entries {
                // The toolbar is usable before the Settings DOM exists.
                if entry[0] == "engine" {
                    engines =
                        serde_json::from_value(entry[3].clone()).expect("search engine names");
                }
                let pref = entry[0].as_str().expect("setting key");
                if !matches!(pref, "info" | "keys") {
                    assert!(controls.insert(pref.to_owned()), "duplicate setting {pref}");
                }
                row(&mut body, &entry)
            }
            if has_engine {
                body.push_str(r#"<div class="row"><div><h3>Default browser</h3></div><button type="button" class="outline" data-op="defaultBrowser">Open Windows settings</button></div>"#);
            }
            if has_updates {
                body.push_str(r#"<div class="row"><div><h3 id="updateHeading">Naut</h3><p id="updateNote"></p></div><div class="linkTools"><button type="button" class="outline" id="checkUpdate">Check for updates</button><button type="button" class="outline" id="viewRelease" hidden>Release notes</button><button type="button" class="outline primary" id="installUpdate" hidden>Update &amp; restart</button></div></div>"#);
            }
            body.push_str("</div>");
            if more {
                body.push_str("</details>");
            }
        }
        if key == "puzzle" {
            body.push_str(r#"<h2 class="sectionHeading">Add extensions</h2><div class="group"><div class="row"><div><h3>Chrome Web Store</h3><form class="row" id="storeSearch"><input aria-label="Search Chrome Web Store" placeholder="Find extensions" maxlength="160"><button class="outline primary" type="submit">Search store</button></form><p>Only install extensions you trust. They can read and change browsing data.</p></div></div>
<div class="row"><div><h3>Install from this PC</h3><p role="status" id="extStatus"></p></div><div class="linkTools"><button class="outline" id="extArchive">Add .crx / .zip</button><button class="outline" id="extFolder">Add folder</button></div></div></div>
<div class="group" id="extUsage"><div class="row"><div><h3>Extension resources</h3><p id="extUsageStatus" role="status">Measure memory and CPU on demand.</p></div><button class="outline" id="extMeasure">Measure</button></div><div id="extReadings"></div></div>
<h2 class="sectionHeading">Installed extensions</h2>
<div class="group" id="extList"></div>
<p>Reload tabs after changes. Update extensions manually.</p>
<p>Vencord Web is off by default. Discord prohibits client modifications.</p>"#);
        }
        body.push_str("</section>");
    }
    fs::write(out.join("settings-nav.html"), nav).unwrap();
    fs::write(out.join("settings-body.html"), body).unwrap();
    assert!(!engines.is_empty(), "missing search engine options");
    engines
}
