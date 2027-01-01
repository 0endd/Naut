//! ASCII art and effects from a local Wallpaper Engine web project. Only read
//! bounded data declarations. Never load the page or evaluate its scripts.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path, sync::Arc};

#[derive(Deserialize, Serialize, Debug, Hash)]
struct Cells {
    cols: usize,
    rows: usize,
    data: String,
}

#[derive(Clone, Debug, Hash, Serialize)]
pub(super) struct Grid {
    #[serde(skip)]
    cells: Arc<Cells>,
    ramp: [u8; 10],
    background: u32,
    color: [u8; 3],
    zoom: i32,
    lift: i32,
    size: [u32; 2],
    gap: [u32; 2],
    glow: i32,
    speed: i32,
    spark: bool,
    mouse: bool,
    flicker: i32,
    bar: i32,
    top: bool,
    band: bool,
    bar_glow: bool,
    intensity: i32,
}

fn setting<'a>(saved: &'a Value, defaults: &'a Value, key: &str) -> &'a Value {
    saved.get(key).unwrap_or(&defaults[key]["value"])
}

impl Grid {
    pub fn read(path: &Path, saved: &Value, project: &Value) -> Option<Self> {
        const LIMIT: u64 = 512 * 1024;
        let file = File::open(path).ok()?;
        if file.metadata().ok()?.len() > LIMIT {
            return None;
        }
        let mut page = String::new();
        file.take(LIMIT + 1).read_to_string(&mut page).ok()?;
        if page.len() > LIMIT as usize {
            return None;
        }
        Self::parse(&page, saved, &project["general"]["properties"])
    }

    fn parse(page: &str, saved: &Value, defaults: &Value) -> Option<Self> {
        let decl = |prefix: &str| {
            page.lines().find_map(|line| {
                line.trim()
                    .strip_prefix(prefix)?
                    .split_once(';')
                    .map(|v| v.0.trim_end())
            })
        };
        let cells: Cells = serde_json::from_str(decl("const HANDS = ")?).ok()?;
        if !(1..=800).contains(&cells.cols)
            || !(1..=500).contains(&cells.rows)
            || cells.cols * cells.rows != cells.data.len()
            || cells.data.len() > 160_000
            || !cells.data.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let ramp: [u8; 10] = decl("const RAMP = '")?
            .strip_suffix('\'')?
            .as_bytes()
            .try_into()
            .ok()?;
        // Only inert ASCII glyphs can enter the palette. Never copy markup,
        // CSS, URLs, font names or other strings from the project.
        if ramp[0] != b' '
            || ramp[1..]
                .iter()
                .any(|c| !c.is_ascii_graphic() || b"<>&".contains(c))
        {
            return None;
        }
        let bg = decl("const BG = '#")?.strip_suffix('\'')?;
        if bg.len() != 6 || !bg.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let background = u32::from_str_radix(bg, 16).ok()?;
        let (w, h) = decl("const REF_W = ")?.split_once(", REF_H = ")?;
        let size = [w.parse::<u32>().ok()?, h.parse::<u32>().ok()?];
        if size.iter().any(|v| !(1..=8192).contains(v)) || size[0] * size[1] > 34_000_000 {
            return None;
        }
        let mut rgb = setting(saved, defaults, "handscolor")
            .as_str()?
            .split_ascii_whitespace();
        let mut color = [0; 3];
        for channel in &mut color {
            let value = rgb.next()?.parse::<f64>().ok()?;
            if !(0.0..=1.0).contains(&value) {
                return None;
            }
            *channel = (value * 255.).round() as u8;
        }
        let (x, y) = decl("const GAP = { x: ")?
            .strip_suffix(" }")?
            .split_once(", y: ")?;
        let gap = [x.parse::<u32>().ok()?, y.parse::<u32>().ok()?];
        if gap[0] >= size[0] || gap[1] >= size[1] {
            return None;
        }
        let prop = |key: &str| setting(saved, defaults, key);
        let slider = |key: &str, default: i32, min: i32, max: i32| {
            prop(key)
                .as_f64()
                .map(|v| v.round() as i32)
                .unwrap_or(default)
                .clamp(min, max)
        };
        let style = prop("barstyle").as_str().unwrap_or("ascii");
        Some(Self {
            cells: Arc::new(cells),
            ramp,
            background,
            color,
            size,
            gap,
            zoom: slider("handszoom", 100, 70, 140),
            lift: slider("handslift", 0, -20, 20),
            glow: slider("glow", 100, 0, 150),
            speed: slider("pulsespeed", 100, 10, 200),
            spark: prop("spark").as_bool().unwrap_or(true),
            mouse: prop("mousereact").as_bool().unwrap_or(true),
            flicker: slider("flicker", 100, 0, 200),
            bar: if style == "off" {
                0
            } else {
                slider("barheight", 48, 0, 160)
            },
            top: prop("taskbarposition") == "top",
            band: style == "ascii",
            bar_glow: prop("barglow").as_bool().unwrap_or(true),
            intensity: slider("barintensity", 100, 20, 150),
        })
    }
    pub fn info(&self) -> Value {
        let mut info = serde_json::to_value(self).expect("serializable grid properties");
        info["cells"] = serde_json::to_value(&*self.cells).expect("validated character grid");
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEST: &str = "const HANDS = {\"cols\":3,\"rows\":2,\"data\":\"012345\"};\n\
        const RAMP = ' 123456789';\n\
        const BG = '#010203';\n\
        const REF_W = 1920, REF_H = 1080;\n\
        const GAP = { x: 900, y: 540 }; // centre\n\
        window.untrusted=true;";
    #[test]
    fn validate_declarations_and_effect_options() {
        let settings = json!({"handscolor":"0 0.5 1","handszoom":150,"handslift":-80,"spark":false,"barstyle":"off","mousereact":false});
        let g = Grid::parse(TEST, &settings, &Value::Null).unwrap();
        assert_eq!(g.color, [0, 128, 255]);
        assert_eq!(g.zoom, 140);
        assert_eq!(g.lift, -20);
        assert_eq!(g.gap, [900, 540]);
        assert!(!g.mouse && !g.spark && g.bar == 0);
        let info = g.info();
        assert!(!info.to_string().contains("untrusted"));
        assert_eq!(info["cells"]["data"], "012345");
        for invalid in ["01234", "01234<", "0123456"] {
            assert!(
                Grid::parse(&TEST.replace("012345", invalid), &settings, &Value::Null).is_none()
            );
        }
        assert!(Grid::parse(&TEST.replace("x: 900", "x: 5000"), &settings, &Value::Null).is_none());
        assert!(Grid::parse(TEST, &json!({"handscolor":"0 NaN 0"}), &Value::Null).is_none());
        assert!(Grid::parse("<html></html>", &settings, &Value::Null).is_none());
    }
}
