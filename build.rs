use std::{env, fs::File, path::PathBuf};
#[path = "src/settings_markup.rs"]
mod settings_markup;
#[path = "src/ui_metrics.rs"]
mod ui_metrics;
// Render the same ringed planet as the toolbar, with a dark tile for Windows.
fn pixel(x: f32, y: f32) -> [u32; 4] {
    let edge = ((x - 12.).abs() - 6.6)
        .max(0.)
        .hypot(((y - 12.).abs() - 6.6).max(0.));
    if edge > 5.4 {
        return [0; 4];
    }
    let (dx, dy) = ((x - 12.) * 1.17, (y - 12.) * 1.17 - 0.5);
    let (a, b) = (dx * 0.899 - dy * 0.438, dx * 0.438 + dy * 0.899);
    let ring = (a / 11.4).hypot(b / 3.4);
    let disk = a.hypot(b) <= 8.;
    if (dx - 7.).abs() + (dy + 9.5).abs() * 0.9 < 2.45 {
        [213, 252, 255, 255]
    } else if (!disk || b >= 0.) && (ring - 1.).abs() < 0.24 - 0.15 * (a / 11.4).powi(2) {
        [101, 223, 239, 255]
    } else if disk && b > 0. && ring > 1. {
        [105, 88, 204, 255]
    } else if disk {
        [155, 138, 255, 255]
    } else {
        [29, 25, 53, 255]
    }
}
// Prepare the bundled search logos once. The native bar can use them without
// asking a suspended WebView for an image or decoding ICO files while painting.
fn native_art(out: &std::path::Path, engines: &[String]) {
    use base64::prelude::*;
    use std::fmt::Write;
    let mut code =
        String::from("fn engine_pixels(name:&str)->Option<&'static [u8]>{ match name {\n");
    // Keep the picker in Settings order and encode its logos only once.
    let mut picker = Vec::with_capacity(engines.len());
    for name in engines {
        assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric()));
        let ext = if name == "Startpage" { "png" } else { "ico" };
        let file = format!("vendor/engines/{name}.{ext}");
        println!("cargo:rerun-if-changed={file}");
        let data = BASE64_STANDARD.encode(std::fs::read(&file).unwrap());
        let mime = if ext == "png" { "png" } else { "x-icon" };
        picker.push((name, format!("data:image/{mime};base64,{data}")));
        let rgba = if ext == "png" {
            image::open(&file).unwrap().into_rgba8()
        } else {
            let dir = ico::IconDir::read(File::open(&file).unwrap()).unwrap();
            let img = dir
                .entries()
                .iter()
                .min_by_key(|e| e.width().abs_diff(32))
                .unwrap()
                .decode()
                .unwrap();
            image::RgbaImage::from_raw(img.width(), img.height(), img.into_rgba_data()).unwrap()
        };
        let scaled = image::imageops::resize(&rgba, 28, 28, image::imageops::FilterType::Lanczos3);
        std::fs::write(out.join(format!("{name}.rgba")), scaled.as_raw()).unwrap();
        writeln!(code, r#""{name}" => Some(include_bytes!("{name}.rgba")),"#).unwrap();
    }
    std::fs::write(
        out.join("engine-icons.json"),
        serde_json::to_vec(&picker).unwrap(),
    )
    .unwrap();
    code.push_str("_=>None }}\n");
    // Extract whole keys, so the close button "x" can never match "max".
    println!("cargo:rerun-if-changed=src/ui.html");
    let paths = include_str!("src/ui.html")
        .split_once("const paths={")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    code.push_str("fn path(name:&str)->&'static str{ match name {\n");
    for item in paths.split("',") {
        let (key, value) = item.trim().split_once(":'").expect("named toolbar path");
        writeln!(code, "{key:?} => {:?},", value.trim_end_matches('\'')).unwrap();
    }
    code.push_str("_=>\"\" }}\n");
    std::fs::write(out.join("native-art.rs"), code).unwrap();
}
// Resolve static markup and artwork while building Naut. Only the menu plan
// depends on the application's Settings type, so leave one insertion point.
fn build_controls(out: &std::path::Path) {
    use ui_metrics::*;
    macro_rules! source {
        ($name:literal) => {{
            println!(concat!("cargo:rerun-if-changed=src/", $name));
            include_str!(concat!("src/", $name))
        }};
    }
    println!("cargo:rerun-if-changed=src/ui_metrics.rs");
    println!("cargo:rerun-if-changed=vendor/discord.svg");
    let generated = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    use base64::prelude::*;
    let html = source!("ui.html")
        .replace("<!--QUICK_TEMPLATE-->", &generated("quick-menu.html"))
        .replace("<!--SETTING_NAV-->",&generated("settings-nav.html"))
        .replace("/*SETTING_BODY*/", &serde_json::json!(&generated("settings-body.html")).to_string().replace('<', "\\u003c"))
        .replace("/*NATIVE_LAYOUT*/", source!("native_layout.js"))
        .replace("SETTINGS_URL", SETTINGS_URL)
        .replace("/*LOGO*/", source!("naut.svg").trim())
        .replace("/*APPEARANCE*/", source!("appearance.css"))
        .replace("/*CUSTOMIZE_STYLE*/", source!("customize.css"))
        .replace("HEADER_HEIGHT", &HEADER_HEIGHT.to_string())
        .replace("COMPACT_HEIGHT", &COMPACT_HEIGHT.to_string())
        .replace("/*MENU*/", source!("bookmark_menu.js"))
        .replace("/*DROPDOWNS*/", source!("dropdowns.js"))
        .replace("/*EXT_MENU*/", source!("extensions_menu.js"))
        .replace("/*DOWNLOADS*/", source!("downloads.js"))
        .replace("/*TAB_DRAG*/", source!("tab_drag.js"))
        .replace("/*BOOKMARK_STYLE*/", source!("bookmark_menu.css"))
        .replace("/*FOLDERS*/", source!("folders.js"))
        .replace("/*LIBRARY*/", source!("library.js"))
        .replace("/*HISTORY*/", source!("history.js"))
        .replace("/*QUICK*/", source!("quick.js"))
        .replace(
            "/*DISCORD_TILE*/",
            &BASE64_STANDARD.encode(include_bytes!("vendor/discord.svg")),
        )
        .replace(
            "/*FMHY_TILE*/",
            &BASE64_STANDARD.encode(std::fs::read(out.join("fmhy-tile.png")).unwrap()),
        )
        .replace(
            "/*CUSTOM*/",
            &[source!("palette.js"), source!("custom.js")].concat(),
        )
        .replace("/*GRID_WALLPAPER*/", source!("grid_wallpaper.js"))
        .replace("/*WALLPAPERS*/", source!("wallpapers.js"))
        .replace("/*OVERVIEW*/", source!("overview.js"))
        .replace("/*OVERVIEW_STYLE*/", source!("overview.css"))
        .replace("/*TOOLBAR*/", source!("toolbar.js"))
        .replace("/*TOOLS*/", source!("extra_tools.js"))
        .replace("/*ENGINE_ICONS*/", &generated("engine-icons.json"))
        .replace("/*KEY_EDITOR*/", source!("key_editor.js"))
        .replace("/*PREFERENCES*/", source!("preferences.js"));
    let (start, end) = html.split_once("/*DEFAULT_MENUS*/").expect("missing default menu slot");
    assert!(!end.contains("/*DEFAULT_MENUS*/"));
    std::fs::write(out.join("controls-start.html"), start).unwrap();
    std::fs::write(out.join("controls-end.html"), end).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut icon = ico::IconDir::new(ico::ResourceType::Icon);
    for n in [16u32, 24, 32, 48, 64, 128, 256] {
        let mut rgba = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let mut color = [0u32; 4];
                let scale = 24. / n as f32;
                for i in 0..16 {
                    let sub = pixel(
                        (x as f32 + ((i % 4) as f32 + 0.5) * 0.25) * scale,
                        (y as f32 + ((i / 4) as f32 + 0.5) * 0.25) * scale,
                    );
                    for c in 0..4 {
                        color[c] += sub[c]
                    }
                }
                rgba.extend(color.map(|c| (c / 16) as u8));
            }
        }
        icon.add_entry(
            ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(n, n, rgba)).unwrap(),
        );
    }
    println!("cargo:rerun-if-changed=vendor/fmhy.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let engines = settings_markup::generate(&out);
    native_art(&out, &engines);
    image::open("vendor/fmhy.png")
        .unwrap()
        .resize(144, 144, image::imageops::FilterType::Lanczos3)
        .save(out.join("fmhy-tile.png"))
        .unwrap();
    build_controls(&out);
    let p = out.join("naut.ico");
    icon.write(File::create(&p).unwrap()).unwrap();
    tauri_winres::WindowsResource::new()
        .set_icon(p.to_str().unwrap())
        .set("FileDescription", "Naut Browser")
        .set("ProductName", "Naut")
        .compile()
        .unwrap();
}
