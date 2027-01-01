//! Read only the selected desktop projects. Never run scene packages, web
//! projects or executable content. No desktop screen capture is involved.
use crate::Result;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use winreg::{RegKey, enums::*};
use wry::http::{Request, Response};

mod grid;

pub const VIDEO: &str = "wallpaper.video";

#[derive(Clone, Debug, Default, Serialize)]
pub struct Desktop {
    pub title: String,
    pub kind: String,
    pub monitors: Vec<String>,
    pub monitor: String,
    pub version: u64,
    #[serde(skip)]
    image: Option<PathBuf>,
    #[serde(skip)]
    scene: Option<crate::scene::Image>,
    #[serde(skip)]
    grid: Option<grid::Grid>,
    #[serde(skip)]
    video: Option<PathBuf>,
}
type Shared = Arc<Mutex<Desktop>>;
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && path.is_absolute()
}
fn mime(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" | "jfif" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "mp4" | "m4v" => "video/mp4",
            "webm" => "video/webm",
            _ => return None,
        },
    )
}
fn file_in(folder: &Path, relative: &str, video: bool) -> Option<PathBuf> {
    let name = Path::new(relative);
    if !name
        .components()
        .all(|v| matches!(v, std::path::Component::Normal(_)))
    {
        return None;
    }
    let file = folder.join(name);
    if mime(&file)?.starts_with("video/") != video
        || !file.is_file()
        || !file
            .canonicalize()
            .ok()?
            .starts_with(folder.canonicalize().ok()?)
    {
        return None;
    }
    Some(file)
}
fn json_file(file: &Path) -> Option<Value> {
    if fs::metadata(file).ok()?.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}
fn engine(config: &Path, source: &str, monitor: usize) -> Option<Desktop> {
    let data = json_file(config)?;
    let (profile, selected) = data.as_object()?.values().find_map(|v| {
        v.pointer("/general/wallpaperconfig/selectedwallpapers")?
            .as_object()
            .filter(|o| !o.is_empty())
            .map(|selected| (v, selected))
    })?;
    let mut monitors: Vec<_> = selected
        .keys()
        .filter(|k| {
            k.strip_prefix("Monitor")
                .is_some_and(|s| s.parse::<u8>().is_ok())
        })
        .cloned()
        .collect();
    monitors.sort_by_key(|key| key[7..].parse::<u8>().unwrap_or_default());
    let auto = format!("Monitor{monitor}");
    let choice = if source == "Auto" { &auto } else { source };
    let key = monitors
        .iter()
        .find(|v| *v == choice)
        .or_else(|| monitors.first())?
        .clone();
    let target = Path::new(selected[&key]["file"].as_str()?);
    if !local(target) {
        return None;
    }
    let dir = target.parent()?;
    let info = json_file(&dir.join("project.json"))?;
    let image = info["preview"]
        .as_str()
        .and_then(|s| file_in(dir, s, false))
        .or_else(|| file_in(dir, "preview.jpg", false));
    let video = if info["type"]
        .as_str()
        .is_some_and(|v| v.eq_ignore_ascii_case("video"))
    {
        info["file"]
            .as_str()
            .and_then(|s| file_in(dir, s, true))
            .or_else(|| file_in(dir, target.file_name()?.to_str()?, true))
    } else {
        None
    };
    let scene = if info["type"]
        .as_str()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("scene"))
        && target.file_name()?.eq_ignore_ascii_case("scene.pkg")
    {
        crate::scene::Image::find(target)
    } else {
        None
    };
    let grid = (|| {
        if info["type"] != "web" {
            return None;
        }
        let entry = Path::new(info["file"].as_str()?);
        if !matches!(entry.extension()?.to_str()?, "html" | "htm")
            || entry.file_name()? != entry.as_os_str()
            || dir.join(entry) != target
            || !target.is_file()
            || !target
                .canonicalize()
                .ok()?
                .starts_with(dir.canonicalize().ok()?)
        {
            return None;
        }
        let saved = &profile["wproperties"][selected[&key]["file"].as_str()?][&key];
        grid::Grid::read(target, saved, &info)
    })();
    if video.is_none() && image.is_none() && scene.is_none() && grid.is_none() {
        return None;
    }
    Some(Desktop {
        title: info["title"]
            .as_str()
            .unwrap_or("Wallpaper Engine")
            .chars()
            .take(90)
            .collect(),
        kind: if video.is_some() {
            "video"
        } else if scene.is_some() {
            "scene"
        } else if grid.is_some() {
            "grid"
        } else {
            "preview"
        }
        .into(),
        scene,
        grid,
        monitor: key,
        monitors,
        image,
        video,
        ..Default::default()
    })
}
fn locate_engine() -> Option<PathBuf> {
    let path = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 431960",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .or_else(|_| {
            RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 431960",
                KEY_READ | KEY_WOW64_32KEY,
            )
        })
        .ok()?
        .get_value::<String, _>("InstallLocation")
        .ok()?;
    let root = PathBuf::from(path);
    local(&root).then(|| root.join("config.json"))
}
pub fn scan(source: &str, monitor: usize) -> Desktop {
    let mut desktop = locate_engine()
        .and_then(|path| engine(&path, source, monitor))
        .unwrap_or_default();
    if source == "Windows" || desktop.kind.is_empty() {
        let mut path = [0u16; 32768];
        use windows::Win32::UI::WindowsAndMessaging::*;
        if unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                path.len() as u32,
                Some(path.as_mut_ptr().cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok()
        {
            let name = PathBuf::from(String::from_utf16_lossy(
                &path[..path.iter().position(|x| *x == 0).unwrap_or_default()],
            ));
            if local(&name)
                && name.is_file()
                && mime(&name).is_some_and(|s| s.starts_with("image/"))
            {
                desktop.image = Some(name);
                desktop.video = None;
                desktop.scene = None;
                desktop.grid = None;
                desktop.kind = "windows".into();
                desktop.title = "Windows desktop".into();
                desktop.monitor.clear();
            }
        }
        if source == "Windows" && desktop.kind != "windows" {
            desktop = Desktop {
                monitors: desktop.monitors,
                ..Default::default()
            }
        }
    }
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    for name in [&desktop.image, &desktop.video].into_iter().flatten() {
        name.hash(&mut hash);
        fs::metadata(name)
            .and_then(|m| m.modified())
            .ok()
            .hash(&mut hash);
    }
    desktop.scene.hash(&mut hash);
    desktop.grid.hash(&mut hash);
    desktop.version = hash.finish() >> 12;
    desktop
}
impl Desktop {
    pub fn info(&self) -> Value {
        let mut info = serde_json::to_value(self).unwrap_or_default();
        info["poster"] = Value::Bool(self.image.is_some() || self.scene.is_some());
        if let Some(grid) = &self.grid {
            info["grid"] = grid.info();
        }
        if let Some(scene) = &self.scene {
            info["dimensions"] = serde_json::json!(scene.dimensions);
        }
        info
    }
}
fn video_type(file: &mut fs::File) -> Option<&'static str> {
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    if &header[4..8] == b"ftyp" {
        Some("video/mp4")
    } else if header[..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        Some("video/webm")
    } else {
        None
    }
}
pub fn prepare(source: &Path, data: &Path) -> Result<tempfile::NamedTempFile> {
    let mut src = fs::File::open(source)?;
    let size = src.metadata()?.len();
    if size > 256 * 1024 * 1024 || video_type(&mut src).is_none() {
        return Err("Choose an MP4 or WebM up to 256 MB.".into());
    }
    src.rewind()?;
    let mut tmp = tempfile::NamedTempFile::new_in(data)?;
    if std::io::copy(&mut src.take(size), &mut tmp)? != size {
        return Err("Video changed during import.".into());
    }
    Ok(tmp)
}
fn movie(path: &Path, range: Option<&str>) -> Option<Response<Vec<u8>>> {
    let mut f = fs::File::open(path).ok()?;
    let mime = video_type(&mut f)?;
    let length = f.metadata().ok()?.len();
    let (first, last) = match range {
        Some(s) => {
            let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
            let start = if a.is_empty() {
                length.saturating_sub(b.parse().ok()?)
            } else {
                a.parse::<u64>().ok()?
            };
            let last = if b.is_empty() || a.is_empty() {
                length - 1
            } else {
                b.parse::<u64>().ok()?.min(length - 1)
            };
            if start > last {
                return Response::builder()
                    .status(416)
                    .header("Content-Range", format!("bytes */{length}"))
                    .body(vec![])
                    .ok();
            }
            (start, last.min(start + 1024 * 1024 - 1))
        }
        None => (0, (length - 1).min(1024 * 1024 - 1)),
    };
    let mut reply = Response::builder()
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff");
    if range.is_some() || last + 1 < length {
        reply = reply
            .status(206)
            .header("Content-Range", format!("bytes {first}-{last}/{length}"))
    }
    f.seek(SeekFrom::Start(first)).ok()?;
    let mut bytes = vec![0; (last - first + 1) as usize];
    f.read_exact(&mut bytes).ok()?;
    reply.header("Content-Length", bytes.len()).body(bytes).ok()
}
pub fn respond(
    data: PathBuf,
    shared: Shared,
    req: Request<Vec<u8>>,
    reply: wry::RequestAsyncResponder,
) {
    std::thread::spawn(move || {
        if let Some(mut response) = media(&data, &shared, &req) {
            // The isolated controls document has an opaque origin. Let it
            // sample its own wallpaper without enabling access for sites.
            if matches!(req.uri().path(), "/desktop" | "/desktop-video" | "/video") {
                response.headers_mut().insert(
                    "Access-Control-Allow-Origin",
                    wry::http::HeaderValue::from_static("null"),
                );
            }
            reply.respond(response)
        } else {
            reply.respond(crate::wallpaper::response(
                &data.join(crate::wallpaper::NAME),
                req.uri().path(),
            ))
        }
    });
}
fn media(data: &Path, shared: &Shared, req: &Request<Vec<u8>>) -> Option<Response<Vec<u8>>> {
    let range = req.headers().get("Range").and_then(|h| h.to_str().ok());
    match req.uri().path() {
        "/interface-sound" => Response::builder()
            .header("Content-Type", "audio/wav")
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(crate::ui_sound::playback(
                &data.join(crate::ui_sound::FILE),
                req.uri().query().unwrap_or_default(),
            )?)
            .ok(),
        "/video" => movie(&data.join(VIDEO), range),
        "/desktop-video" => movie(&shared.lock().ok()?.video.clone()?, range),
        "/desktop" | "/desktop-preview" => {
            let desktop = shared.lock().ok()?.clone();
            if (req.uri().path() != "/desktop-preview" || desktop.image.is_none())
                && let Some(scene) = &desktop.scene
                && let Some(response) = scene.serve()
            {
                return Some(response);
            }
            let path = desktop.image?;
            if fs::metadata(&path).ok()?.len() > 32 * 1024 * 1024 {
                return None;
            }
            Response::builder()
                .header("Content-Type", mime(&path)?)
                .header("Cache-Control", "no-store")
                .header("X-Content-Type-Options", "nosniff")
                .body(fs::read(path).ok()?)
                .ok()
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Checks supported desktop media on the local Windows account"]
    fn installed_wallpaper() -> Result<()> {
        let desk = scan("Auto", 0);
        println!(
            "Selected type {:?}, monitor {:?}, {} assignments",
            desk.kind,
            desk.monitor,
            desk.monitors.len()
        );
        for monitor in &desk.monitors {
            let chosen = scan(monitor, 0);
            if matches!(chosen.kind.as_str(), "scene" | "preview" | "video" | "grid") {
                assert_eq!(&chosen.monitor, monitor);
                let index = monitor[7..].parse()?;
                assert_eq!(scan("Auto", index).version, chosen.version);
            }
            if let Some(grid) = &chosen.grid {
                let cells = &grid.info()["cells"];
                println!(
                    "Native character grid for {monitor}: {} x {}",
                    cells["cols"], cells["rows"]
                );
                assert_eq!(chosen.kind, "grid");
            }
            if chosen.image.is_some() {
                let expected = chosen.scene.as_ref().map(|s| s.dimensions);
                let request = Request::get("http://naut.localhost/desktop").body(Vec::new())?;
                let reply = media(Path::new("."), &Arc::new(Mutex::new(chosen)), &request).unwrap();
                assert!(!reply.body().is_empty());
                if let Some([w, h]) = expected {
                    let dimensions = image::ImageReader::new(std::io::Cursor::new(reply.body()))
                        .with_guessed_format()?
                        .into_dimensions()?;
                    assert_eq!(dimensions, (w, h));
                    println!("Native image for {monitor} is {w} x {h}");
                }
            }
        }
        Ok(())
    }
    #[test]
    fn selected_scene_is_local_and_only_its_preview_is_served() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("config.json");
        let project = root.path().join("project.json");
        fs::write(
            &project,
            r#"{"title":"Demo","type":"scene","preview":"preview.jpg"}"#,
        )?;
        fs::write(root.path().join("preview.jpg"), [1, 2])?;
        fs::write(
            &file,
            serde_json::to_vec(
                &serde_json::json!({"user":{"general":{"wallpaperconfig":{"selectedwallpapers":{"Monitor0":{"file":root.path().join("scene.pkg")}}}}}}),
            )?,
        )?;
        let picked = engine(&file, "Auto", 0).unwrap();
        assert_eq!(picked.kind, "preview");
        assert!(!picked.info().to_string().contains("preview.jpg"));
        assert!(file_in(root.path(), "../preview.jpg", false).is_none());
        let shared = Arc::new(Mutex::new(picked));
        for (url, allowed) in [
            ("/desktop", true),
            ("/scene.pkg", false),
            ("/../config.json", false),
        ] {
            let req = Request::builder().uri(url).body(vec![])?;
            assert_eq!(media(root.path(), &shared, &req).is_some(), allowed);
        }
        Ok(())
    }
    #[test]
    fn changing_monitors_switches_to_the_original_local_video() -> Result<()> {
        let root = tempfile::tempdir()?;
        let video = root.path().join("movie");
        let scene = root.path().join("still");
        fs::create_dir(&video)?;
        fs::create_dir(&scene)?;
        let clip = video.join("clip.webm");
        fs::write(&clip, include_bytes!("test-wallpaper.webm"))?;
        fs::write(
            video.join("project.json"),
            r#"{"type":"video","file":"clip.webm"}"#,
        )?;
        fs::write(
            scene.join("project.json"),
            r#"{"type":"scene","preview":"cover.jpg"}"#,
        )?;
        fs::write(scene.join("cover.jpg"), [0])?;
        let file = root.path().join("config.json");
        fs::write(
            &file,
            serde_json::to_vec(&serde_json::json!({"user":{"general":{"wallpaperconfig":{
                "selectedwallpapers":{"Monitor0":{"file":scene.join("scene.pkg")},"Monitor1":{"file":clip}}
            }}}}))?,
        )?;
        assert_eq!(engine(&file, "Auto", 0).unwrap().kind, "preview");
        let picked = engine(&file, "Auto", 1).unwrap();
        assert_eq!(picked.kind, "video");
        assert_eq!(picked.video.as_ref(), Some(&clip));
        assert_eq!(engine(&file, "Monitor0", 1).unwrap().kind, "preview");
        let req = Request::get("/desktop-video")
            .header("Range", "bytes=0-3")
            .body(vec![])?;
        let response = media(root.path(), &Arc::new(Mutex::new(picked)), &req).unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.body(), &[0x1a, 0x45, 0xdf, 0xa3]);
        Ok(())
    }
    #[test]
    fn video_reads_bounded_ranges() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("fixture.mp4");
        fs::write(&path, b"1234ftypabcd")?;
        assert_eq!(movie(&path, Some("bytes=4-7")).unwrap().body(), b"ftyp");
        assert_eq!(movie(&path, Some("bytes=-4")).unwrap().body(), b"abcd");
        assert_eq!(movie(&path, Some("bytes=12-")).unwrap().status(), 416);
        Ok(())
    }
}
