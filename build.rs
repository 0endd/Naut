use std::{env, fs::File, path::PathBuf};
#[path = "src/settings_markup.rs"]
mod settings_markup;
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
    let p = out.join("naut.ico");
    icon.write(File::create(&p).unwrap()).unwrap();
    tauri_winres::WindowsResource::new()
        .set_icon(p.to_str().unwrap())
        .set("FileDescription", "Naut Browser")
        .set("ProductName", "Naut")
        .compile()
        .unwrap();
}
