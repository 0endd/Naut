use crate::{Bookmark, Msg, Proxy, Result};
use base64::prelude::*;
use image::{ImageFormat, ImageReader, Limits};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Cursor,
    path::Path,
};
use webview2_com::{
    FaviconChangedEventHandler, GetFaviconCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::core::Interface;

pub const FILE: &str = "bookmark-icons.json";
pub type Icons = BTreeMap<String, String>;
// The native app and its controls protocol share one copy. Keep the persisted icon
// format unchanged. WebView2 only receives PNG bytes for icons it actually draws.
pub type SharedIcons = std::sync::Arc<std::sync::RwLock<Icons>>;
pub const ICON_PATH: &str = "/site-icon";

pub fn index_script(icons: &Icons) -> String {
    let keys: Vec<_> = icons.keys().collect();
    format!(
        "setIcons({})",
        serde_json::to_string(&keys).expect("strings")
    )
}

pub fn response(
    icons: &Icons,
    uri: &wry::http::Uri,
) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let bytes = uri
        .query()
        .and_then(|q| url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "site"))
        .and_then(|(_, site)| icons.get(site.as_ref()))
        .filter(|s| s.len() <= LIMIT * 2)
        .and_then(|s| BASE64_STANDARD.decode(s).ok())
        .filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n"));
    wry::http::Response::builder()
        .status(if bytes.is_some() { 200 } else { 404 })
        .header("Content-Type", "image/png")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(bytes.unwrap_or_default().into())
        .unwrap()
}
const LIMIT: usize = 512 * 1024;
const EDGE: u32 = 96;

pub fn shortcut(page: &wry::WebView, id: u64, site: String, worker: Worker) {
    use wry::WebViewExtWindows;
    let args = windows::core::HSTRING::from(
        serde_json::json!({
            "expression":include_str!("shortcut_icon.js"),"awaitPromise":true,"returnByValue":true
        })
        .to_string(),
    );
    unsafe {
        let _ = page.webview().CallDevToolsProtocolMethod(
            windows::core::w!("Runtime.evaluate"),
            &args,
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |_, s| {
                    if s.len() < LIMIT
                        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&s)
                        && let Some(icon) = v["result"]["value"].as_str()
                        && let Ok(data) = BASE64_STANDARD.decode(icon)
                    {
                        let _ = worker.try_send((id, site, data));
                    }
                    Ok(())
                },
            )),
        );
    }
}

pub fn resolution(icon: &str) -> u32 {
    let Some(bytes) = icon.get(..32).and_then(|v| BASE64_STANDARD.decode(v).ok()) else {
        return 0;
    };
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() != 24 {
        return 0;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    width.min(height)
}

pub fn origin(s: &str) -> Option<String> {
    crate::privacy::web_url(s).map(|u| u.origin().ascii_serialization())
}
fn normalise(bytes: &[u8]) -> Option<String> {
    if bytes.len() > LIMIT {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    if image.width() > EDGE || image.height() > EDGE {
        image = image.resize(EDGE, EDGE, image::imageops::FilterType::Lanczos3);
    }
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(BASE64_STANDARD.encode(out.into_inner()))
}
pub fn load(path: &Path) -> Icons {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn save_changed(
    path: &Path,
    icons: &SharedIcons,
    origins: &HashSet<String>,
    shortcuts: &HashSet<String>,
    last: &mut Option<u64>,
) -> Result<()> {
    use std::hash::{Hash, Hasher};
    // Hash references before copying. An unchanged bookmark order or an edit
    // to a folder name must not duplicate the PNG data or rewrite the file.
    let guard = icons.read().unwrap();
    let selected = guard.iter()
        .filter(|(k, _)| origins.contains(*k) || shortcuts.contains(*k));
    let mut hasher = std::hash::DefaultHasher::new();
    for pair in selected.clone() {
        pair.hash(&mut hasher);
    }
    let fingerprint = hasher.finish();
    if *last == Some(fingerprint) {
        return Ok(());
    }
    let kept: Icons = selected.map(|(k, v)| (k.clone(), v.clone())).collect();
    drop(guard);
    crate::save_json(path, &kept, false)?;
    *last = Some(fingerprint);
    Ok(())
}

// Read icons only for bookmarked origins. No network lookups or provider API.
pub fn firefox(path: &Path, marks: &[Bookmark]) -> Result<Icons> {
    let db = crate::import::readonly(path)?;
    let wanted: HashSet<_> = marks.iter().filter_map(|m| origin(&m.url)).collect();
    let exact: HashSet<_> = marks.iter().map(|m| m.url.as_str()).collect();
    let mut candidates = BTreeMap::new();
    let mut q = db.prepare(
        "SELECT p.page_url,i.icon_url,i.width,i.id
        FROM moz_icons i LEFT JOIN moz_icons_to_pages l ON i.id=l.icon_id
        LEFT JOIN moz_pages_w_icons p ON p.id=l.page_id
        WHERE length(i.data) BETWEEN 1 AND 524288 AND i.width BETWEEN 1 AND 512 LIMIT 250000",
    )?;
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        let page = row.get::<_, String>(0).unwrap_or_default();
        let url = row.get::<_, String>(1).unwrap_or_default();
        let width = row.get::<_, i64>(2)?;
        for (key, rank) in [
            (&page, if exact.contains(page.as_str()) { 0 } else { 1 }),
            (&url, 2),
        ] {
            let Some(host) = origin(key).filter(|v| wanted.contains(v)) else {
                continue;
            };
            let rank = (
                rank,
                (i64::from(EDGE) - width).max(0),
                width,
                row.get::<_, i64>(3)?,
            );
            let best = candidates.entry(host).or_insert(rank);
            *best = rank.min(*best);
        }
    }
    let mut fetch = db.prepare("SELECT data FROM moz_icons WHERE id=? AND length(data)<=524288")?;
    let mut icons = Icons::new();
    for (key, (_, _, _, id)) in candidates {
        let bytes: Vec<u8> = fetch.query_row([id], |r| r.get(0))?;
        if let Some(icon) = normalise(&bytes) {
            icons.insert(key, icon);
        }
    }
    Ok(icons)
}

pub fn chromium(path: &Path, marks: &[Bookmark]) -> Result<Icons> {
    let (db, _tmp) = crate::import::open_db_snapshot(path)?;
    let wanted: HashSet<_> = marks.iter().filter_map(|m| origin(&m.url)).collect();
    let exact: HashSet<_> = marks.iter().map(|m| m.url.as_str()).collect();
    if wanted.is_empty() {
        return Ok(Icons::new());
    }
    let mut candidates = BTreeMap::new();
    let mut q = db.prepare(
        "SELECT m.page_url, f.url, b.width, b.id
        FROM icon_mapping m
        JOIN favicons f ON m.icon_id = f.id
        JOIN favicon_bitmaps b ON b.icon_id = f.id
        WHERE length(b.image_data) BETWEEN 1 AND 524288 AND b.width BETWEEN 1 AND 512
        LIMIT 250000",
    )?;
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        let page = row.get::<_, String>(0).unwrap_or_default();
        let url = row.get::<_, String>(1).unwrap_or_default();
        let width = row.get::<_, i64>(2).unwrap_or(0);
        let id = row.get::<_, i64>(3)?;
        for (key, rank) in [
            (&page, if exact.contains(page.as_str()) { 0 } else { 1 }),
            (&url, 2),
        ] {
            let Some(host) = origin(key).filter(|v| wanted.contains(v)) else {
                continue;
            };
            let rank = (rank, (i64::from(EDGE) - width).max(0), width, id);
            let best = candidates.entry(host).or_insert(rank);
            *best = rank.min(*best);
        }
    }
    let mut fetch = db.prepare(
        "SELECT image_data FROM favicon_bitmaps WHERE id=? AND length(image_data)<=524288",
    )?;
    let mut icons = Icons::new();
    for (key, (_, _, _, id)) in candidates {
        let bytes: Vec<u8> = fetch.query_row([id], |r| r.get(0))?;
        if let Some(icon) = normalise(&bytes) {
            icons.insert(key, icon);
        }
    }
    Ok(icons)
}

pub fn from_profile(path: &Path, marks: &[Bookmark]) -> Icons {
    let ff = path.join("favicons.sqlite");
    if ff.is_file()
        && let Ok(found) = firefox(&ff, marks)
    {
        return found;
    }
    let cr = path.join("Favicons");
    if cr.is_file()
        && let Ok(found) = chromium(&cr, marks)
    {
        return found;
    }
    Icons::new()
}

// Bound the queue so sites rapidly cycling icons cannot stall the UI thread.
pub type Worker = std::sync::mpsc::SyncSender<(u64, String, Vec<u8>)>;
pub fn worker(proxy: Proxy) -> Worker {
    let (tx, rx) = std::sync::mpsc::sync_channel::<(u64, String, Vec<u8>)>(16);
    std::thread::spawn(move || {
        while let Ok((id, site, data)) = rx.recv() {
            if let Some(icon) = normalise(&data) {
                let _ = proxy.send_event(Msg::Icon(id, site, icon));
            }
        }
    });
    tx
}
pub fn observe(core: &ICoreWebView2, id: u64, worker: Worker) -> windows::core::Result<()> {
    let mut token = 0;
    unsafe {
        core.cast::<ICoreWebView2_15>()?.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                let Some(source) = sender else { return Ok(()) };
                let mut raw = windows::core::PWSTR::null();
                source.Source(&mut raw)?;
                let Some(site) = origin(&webview2_com::take_pwstr(raw)) else {
                    return Ok(());
                };
                let worker = worker.clone();
                source.cast::<ICoreWebView2_15>()?.GetFavicon(
                    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
                    &GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
                        if result.is_ok()
                            && let Some(stream) = stream
                        {
                            let mut data = vec![0u8; LIMIT + 1];
                            let mut read = 0;
                            if stream
                                .Read(data.as_mut_ptr().cast(), data.len() as u32, Some(&mut read))
                                .is_ok()
                                && read > 0
                                && read as usize <= LIMIT
                            {
                                data.truncate(read as usize);
                                data.shrink_to_fit();
                                let _ = worker.try_send((id, site, data));
                            }
                        }
                        Ok(())
                    })),
                )?;
                Ok(())
            })),
            &mut token,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_payloads_stay_native_and_invalid_images_fall_back() {
        let mut icons = Icons::new();
        let site = "https://example.org:8443";
        let uri = "/site-icon?site=https%3A%2F%2Fexample.org%3A8443&v=2"
            .parse()
            .unwrap();
        assert_eq!(response(&icons, &uri).status(), 404);
        icons.insert(site.into(), BASE64_STANDARD.encode(b"invalid"));
        assert_eq!(response(&icons, &uri).status(), 404);
        let mut data = Cursor::new(Vec::new());
        image::RgbImage::new(32, 32)
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        icons.insert(site.into(), BASE64_STANDARD.encode(data.get_ref()));
        let reply = response(&icons, &uri);
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.body().as_ref(), data.get_ref().as_slice());
        assert_eq!(index_script(&icons), format!("setIcons([\"{site}\"])"));
    }

    #[test]
    fn only_bookmarked_sites_persist() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("favicons.sqlite");
        let db = rusqlite::Connection::open(&path)?;
        db.execute_batch("CREATE TABLE moz_pages_w_icons(id,page_url);CREATE TABLE moz_icons_to_pages(page_id,icon_id);CREATE TABLE moz_icons(id,icon_url,width,data); INSERT INTO moz_pages_w_icons VALUES(1,'https://example.org/b');INSERT INTO moz_icons_to_pages VALUES(1,2);")?;
        let mut raw = Cursor::new(Vec::new());
        image::RgbImage::new(64, 64).write_to(&mut raw, ImageFormat::Png)?;
        db.execute(
            "INSERT INTO moz_icons VALUES(2,'https://cdn.invalid/i',64,?)",
            [raw.into_inner()],
        )?;
        drop(db);
        let marks = [Bookmark {
            title: String::new(),
            url: "https://example.org/a".into(),
            folder: vec![],
        }];
        let icons = firefox(&path, &marks)?;
        assert_eq!(icons.len(), 1);
        let file = root.path().join(FILE);
        let lib = crate::Library {
            marks: marks.to_vec(),
            ..Default::default()
        };
        let index = crate::bookmarks::Index::new(&lib);
        assert_eq!(resolution(&icons["https://example.org"]), 64);
        let shared = SharedIcons::new(std::sync::RwLock::new(icons.clone()));
        let mut last = None;
        save_changed(&file, &shared, index.origins(&lib), &HashSet::new(), &mut last)?;
        assert_eq!(load(&file), icons);
        // A second batch with the same durable subset must not even open a file.
        save_changed(&root.path().join("missing").join(FILE), &shared,
            &HashSet::new(), index.origins(&lib), &mut last)?;
        assert_eq!(load(&file), icons);
        save_changed(&file, &shared, &HashSet::new(), &HashSet::new(), &mut last)?;
        assert!(load(&file).is_empty());
        assert!(normalise(b"<svg/>").is_none());
        Ok(())
    }
}
