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
    for (title, key, sections) in pages {
        let title = escape(&title);
        let divider = match key.as_str() {
            "shield" => "Privacy &amp; data",
            "speed" => "Performance &amp; media",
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
            body.push_str(r#"<div class="group"><div class="row"><div><h3>Keyboard bindings</h3><p>Choose Change, then press a key combination. Escape cancels.</p><p id="shortcutMessage" role="status"></p></div><button class="outline" id="resetBindings">Restore all</button></div>"#);
            for (id, caption, defaults) in shortcuts::DEFINITIONS {
                let caption = escape(caption);
                let keys = defaults
                    .iter()
                    .map(|&(m, k)| shortcuts::label(m, k))
                    .collect::<Vec<_>>()
                    .join(" / ");
                write!(body,r#"<div class="row" data-shortcut="{}"><div><h3>{caption}</h3><kbd>{}</kbd></div><div class="wallActions"><button type="button" class="outline" aria-label="Change {caption}">Change</button><button type="button" class="outline" data-reset-bind disabled>Reset</button></div></div>"#,escape(id),escape(&keys)).unwrap();
            }
            body.push_str("</div>");
        }
        for (title, entries) in sections {
            let more = matches!(
                title.as_str(),
                "Advanced" | "Tab preparation" | "Internet Download Manager" | "Auto-extraction"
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
            for entry in entries {
                // The toolbar is usable before the Settings DOM exists.
                if entry[0] == "engine" {
                    engines =
                        serde_json::from_value(entry[3].clone()).expect("search engine names");
                }
                row(&mut body, &entry)
            }
            body.push_str("</div>");
            if more {
                body.push_str("</details>");
            }
        }
        body.push_str("</section>");
    }
    fs::write(out.join("settings-nav.html"), nav).unwrap();
    fs::write(out.join("settings-body.html"), body).unwrap();
    assert!(!engines.is_empty(), "missing search engine options");
    engines
}
