use std::{env, fs::File, path::PathBuf};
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
