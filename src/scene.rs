//! Read static image layers in place. Package names are keys in a bounded table,
//! never filesystem paths. No project scripts, web pages or shaders are run.
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};
use wry::http::Response;

mod texture;
use texture::Texture;
const MAX_METADATA: usize = 8 * 1024 * 1024;
const MAX_LAYERS: usize = 6;

#[derive(Debug, Clone, Hash)]
pub struct Image {
    path: PathBuf,
    modified: SystemTime,
    pub dimensions: [u32; 2],
    base: Texture,
    overlays: Vec<(Texture, i64, i64)>,
}

fn number(reader: &mut impl Read) -> Option<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes).ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[derive(Copy, Clone)]
struct Entry {
    start: u64,
    size: u64,
}

struct Package {
    reader: BufReader<File>,
    entries: HashMap<String, Entry>,
    budget: usize,
}

impl Package {
    fn open(f: File) -> Option<Self> {
        let len = f.metadata().ok()?.len();
        let mut reader = BufReader::new(f);
        let mut package = [0; 12];
        reader.read_exact(&mut package).ok()?;
        if &package[..8] != b"\x08\0\0\0PKGV" || !package[8..].iter().all(u8::is_ascii_digit) {
            return None;
        }
        let count = number(&mut reader)?;
        if count > 4096 {
            return None;
        }
        let mut entries = HashMap::new();
        let mut name = [0; 512];
        for _ in 0..count {
            let key = name.get_mut(..number(&mut reader)? as usize)?;
            reader.read_exact(key).ok()?;
            let name = std::str::from_utf8(key).ok()?.replace('\\', "/");
            let offset = number(&mut reader)? as u64;
            let size = number(&mut reader)? as u64;
            if entries
                .insert(
                    name,
                    Entry {
                        start: offset,
                        size,
                    },
                )
                .is_some()
            {
                return None;
            }
        }
        let base = reader.stream_position().ok()?;
        for entry in entries.values_mut() {
            entry.start = entry.start.checked_add(base)?;
            if entry.start.checked_add(entry.size)? > len {
                return None;
            }
        }
        Some(Self {
            reader,
            entries,
            budget: MAX_METADATA,
        })
    }

    fn json(&mut self, name: &str) -> Option<Value> {
        let entry = self.entries.get(name)?;
        let bytes = usize::try_from(entry.size).ok()?;
        self.budget = self.budget.checked_sub(bytes)?;
        self.reader.seek(SeekFrom::Start(entry.start)).ok()?;
        let mut data = vec![0; bytes];
        self.reader.read_exact(&mut data).ok()?;
        serde_json::from_slice(&data).ok()
    }

    fn texture(&mut self, name: &str) -> Option<Texture> {
        let e = *self.entries.get(name)?;
        Texture::read(&mut self.reader, e)
    }

    fn object(&mut self, o: &Value) -> Option<Texture> {
        if value(&o["visible"]) == false || value(&o["alpha"]).as_f64() == Some(0.) {
            return None;
        }
        let model = self.json(o["image"].as_str()?)?;
        let mat = self.json(model["material"].as_str()?)?;
        // Texture 0 in the base pass is the colour image. The other textures
        // can be masks, normal maps, or inputs for animated effects.
        let name = mat.pointer("/passes/0/textures/0")?.as_str()?;
        if name.len() > 512 {
            return None;
        }
        self.texture(&format!("materials/{name}.tex"))
    }
}

fn value(v: &Value) -> &Value {
    v.get("value").unwrap_or(v)
}
fn pair(v: &Value) -> Option<[f64; 2]> {
    let mut words = value(v).as_str()?.split_ascii_whitespace();
    let xy: [f64; 2] = [words.next()?.parse().ok()?, words.next()?.parse().ok()?];
    xy.iter()
        .all(|v| v.is_finite() && v.abs() < 100000.)
        .then_some(xy)
}

impl Image {
    pub fn find(path: &Path) -> Option<Self> {
        let f = File::open(path).ok()?;
        let modified = f.metadata().ok()?.modified().ok()?;
        let mut pkg = Package::open(f)?;
        let mut names = pkg
            .entries
            .keys()
            .filter(|k| k.starts_with("materials/") && k.ends_with(".tex"));
        let name = names.next()?.clone();
        if names.next().is_none() {
            let base = pkg.texture(&name)?;
            if base.dimensions[0].max(base.dimensions[1]) < 256 {
                return None;
            }
            return Some(Self {
                path: path.to_owned(),
                modified,
                dimensions: base.dimensions,
                base,
                overlays: vec![],
            });
        }
        let scene = pkg.json("scene.json")?;
        let objects = scene["objects"].as_array()?;
        let projection = scene.pointer("/general/orthogonalprojection");
        let viewport = projection.and_then(|v| Some([v["width"].as_f64()?, v["height"].as_f64()?]));
        let mut base: Option<Texture> = None;
        let mut overlays = vec![];
        let mut extra_pixels = 0;
        let mut origin: Option<[f64; 2]> = None;
        for o in objects.iter().filter(|o| o["image"].is_string()).take(256) {
            let Some(texture) = pkg.object(o) else {
                continue;
            };
            let [w, h] = texture.dimensions;
            let size = pair(&o["size"]).unwrap_or([w as f64, h as f64]);
            let at = pair(&o["origin"]);
            if let Some(ref layer) = base {
                if &texture == layer
                    || overlays.iter().any(|(t, _, _)| t == &texture)
                    || !texture.can_overlay()
                {
                    continue;
                }
                // Composite only static, pixel-aligned art. Never stretch a
                // sprite, parented object or effect to cover the whole scene.
                let (Some([cx, cy]), Some([x, y])) = (origin, at) else {
                    continue;
                };
                let [bw, bh] = layer.dimensions;
                if o.get("parent").is_some()
                    || value(&o["alpha"]).as_f64().is_some_and(|a| a != 1.)
                    || pair(&o["scale"]).is_some_and(|v| v != [1., 1.])
                    || value(&o["angles"])
                        .as_str()
                        .is_some_and(|v| v.split_whitespace().any(|n| n.parse::<f64>() != Ok(0.)))
                    || size != [w as f64, h as f64]
                    || w > bw
                    || h > bh
                    || bw * bh > 12_000_000
                    || extra_pixels + w * h > 18_000_000
                {
                    continue;
                }
                let left = (x - cx + f64::from(bw - w) * 0.5).round() as i64;
                let top = (cy - y + f64::from(bh - h) * 0.5).round() as i64;
                if left < 0
                    || top < 0
                    || left + i64::from(w) > i64::from(bw)
                    || top + i64::from(h) > i64::from(bh)
                {
                    continue;
                }
                overlays.push((texture, left, top));
                extra_pixels += w * h;
                if overlays.len() == MAX_LAYERS {
                    break;
                }
            } else {
                let [sx, sy] = pair(&o["scale"]).unwrap_or([1., 1.]);
                let covers = viewport.is_none_or(|[vw, vh]| {
                    size[0] * sx.abs() >= vw * 0.75 && size[1] * sy.abs() >= vh * 0.75
                });
                if !covers || w * h < 480_000 || w.min(h) < 360 {
                    continue;
                }
                if size == [w as f64, h as f64] {
                    origin = at
                }
                base = Some(texture);
            }
        }
        let base = base?;
        Some(Self {
            path: path.to_owned(),
            modified,
            dimensions: base.dimensions,
            base,
            overlays,
        })
    }

    pub fn serve(&self) -> Option<Response<Vec<u8>>> {
        let mut f = File::open(&self.path).ok()?;
        if f.metadata().ok()?.modified().ok()? != self.modified {
            return None;
        }
        let (mime, bytes) = texture::render(&mut f, &self.base, &self.overlays)?;
        Response::builder()
            .header("Content-Type", mime)
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes)
            .ok()
    }
}
