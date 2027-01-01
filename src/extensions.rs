//! User-installed Chromium extension manager for WebView2 (unpacked folders, .zip, and .crx).
use super::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    sync::mpsc,
};
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, wait_with_pump,
};
use windows::core::{HSTRING, Interface};
use wry::{WebView, WebViewBuilderExtWindows, WebViewExtWindows};

const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 192 * 1024 * 1024;
const MAX_FILES: usize = 4000;

#[derive(Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub options: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub access: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_deserializing)]
    pub runtime_id: Option<String>,
}

struct ManifestMeta {
    name: String,
    version: String,
    description: String,
    options: Option<String>,
    action: Option<String>,
}

fn parse_manifest(dir: &Path) -> Result<ManifestMeta> {
    let raw = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|_| "Selected item does not contain a manifest.json file.")?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|_| "manifest.json is not valid JSON.")?;
    let name = val["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Extension")
        .chars()
        .take(80)
        .collect::<String>();
    let name = if name.starts_with("__MSG_") {
        let key = name.trim_start_matches("__MSG_").trim_end_matches("__");
        ["en", "en_US", val["default_locale"].as_str().unwrap_or("")]
            .into_iter()
            .filter(|lang| lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .find_map(|lang| {
                let entries: serde_json::Value = serde_json::from_slice(
                    &fs::read(dir.join("_locales").join(lang).join("messages.json")).ok()?,
                )
                .ok()?;
                let (_, msg) = entries
                    .as_object()?
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))?;
                Some(msg["message"].as_str()?.chars().take(80).collect())
            })
            .unwrap_or(name)
    } else {
        name
    };
    let version = val["version"]
        .as_str()
        .unwrap_or("1.0")
        .chars()
        .take(32)
        .collect();
    let description = val["description"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.starts_with("__MSG_"))
        .unwrap_or("")
        .chars()
        .take(180)
        .collect();
    let options = val["options_ui"]["page"]
        .as_str()
        .or_else(|| val["options_page"].as_str())
        .map(|s| s.trim_start_matches('/').to_owned())
        .filter(|s| !s.is_empty() && !s.contains(".."));
    let action = [
        &val["side_panel"]["default_path"],
        &val["action"]["default_popup"],
        &val["browser_action"]["default_popup"],
    ]
    .into_iter()
    .filter_map(|s| s.as_str())
    .map(|s| s.trim_start_matches('/'))
    .find(|s| !s.is_empty() && !s.contains("..") && !s.contains('\\'))
    .map(str::to_owned);
    Ok(ManifestMeta {
        action,
        name,
        version,
        description,
        options,
    })
}

fn slug(name: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = base.trim_matches('-');
    let clean: String = if trimmed.is_empty() {
        "ext".into()
    } else {
        trimmed.chars().take(36).collect()
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{clean}-{:x}", stamp & 0xffff_ffff)
}

fn copy_dir(src: &Path, dst: &Path, files: &mut usize, bytes: &mut u64) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir(&from, &to, files, bytes)?;
        } else if ty.is_file() {
            *files += 1;
            *bytes += entry.metadata()?.len();
            if *files > MAX_FILES || *bytes > MAX_EXPANDED_BYTES {
                return Err("Extension exceeds the 192 MiB / 4,000 file safety limit.".into());
            }
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn extract_archive(src: &Path, dst: &Path) -> Result<()> {
    let meta = fs::metadata(src)?;
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err("Extension package must be under 64 MB.".into());
    }
    let raw = fs::read(src)?;
    unpack_archive(&raw, dst)
}

fn unpack_archive(raw: &[u8], dst: &Path) -> Result<()> {
    // Support both .zip (starts at 0) and Chrome .crx packages (ZIP starts at PK\x03\x04).
    let start = raw
        .windows(4)
        .position(|w| w == b"PK\x03\x04")
        .ok_or("File is not a valid .zip or .crx extension package.")?;
    let mut archive = zip::ZipArchive::new(Cursor::new(&raw[start..]))
        .map_err(|_| "Could not open extension archive.")?;
    if archive.len() > MAX_FILES {
        return Err("Extension archive contains too many files.".into());
    }
    // Detect if all entries are wrapped in a single top-level directory containing manifest.json.
    let mut prefix: Option<PathBuf> = None;
    let has_root_manifest = (0..archive.len()).any(|i| {
        archive
            .by_index(i)
            .ok()
            .and_then(|f| f.enclosed_name().map(|p| p == Path::new("manifest.json")))
            .unwrap_or(false)
    });
    if !has_root_manifest {
        for i in 0..archive.len() {
            if let Ok(f) = archive.by_index(i)
                && let Some(p) = f.enclosed_name()
                && p.file_name().is_some_and(|n| n == "manifest.json")
                && p.components().count() == 2
                && let Some(parent) = p.parent()
            {
                prefix = Some(parent.to_path_buf());
                break;
            }
        }
    }
    fs::create_dir_all(dst)?;
    let mut total_bytes: u64 = 0;
    for i in 0..archive.len() {
        let file = archive.by_index(i)?;
        let Some(rel) = file.enclosed_name() else {
            continue;
        };
        let rel = if let Some(ref pre) = prefix {
            match rel.strip_prefix(pre) {
                Ok(stripped) if !stripped.as_os_str().is_empty() => stripped.to_path_buf(),
                _ => continue,
            }
        } else {
            rel
        };
        let out_path = dst.join(&rel);
        if file.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let remaining = MAX_EXPANDED_BYTES - total_bytes;
            if file.size() > remaining {
                return Err("Unpacked extension exceeds 192 MiB.".into());
            }
            let mut out = fs::File::create(&out_path)?;
            let size = io::copy(&mut io::Read::take(file, remaining + 1), &mut out)?;
            if size > remaining {
                return Err("Unpacked extension exceeds 192 MiB.".into());
            }
            total_bytes += size;
        }
    }
    Ok(())
}

fn add_to_profile(anchor: &WebView, dir: &Path) -> Result<(ICoreWebView2BrowserExtension, String)> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        anchor
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?
            .AddBrowserExtension(
                &HSTRING::from(dir),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, ext| {
                    let _ = tx.send((res, ext));
                    Ok(())
                })),
            )?;
    }
    let (res, ext) = wait_with_pump(rx)?;
    res?;
    let ext = ext.ok_or("WebView2 could not load this extension.")?;
    let mut id_pwstr = windows::core::PWSTR::null();
    unsafe { ext.Id(&mut id_pwstr)? };
    let runtime_id = webview2_com::take_pwstr(id_pwstr);
    Ok((ext, runtime_id))
}

pub type Installed = Vec<(String, String, ICoreWebView2BrowserExtension)>;

// Obtain handles once per profile. A broken third-party entry should not
// prevent the remaining extensions from attaching after a runtime update.
pub fn installed(anchor: &WebView, saved: bool) -> Result<Installed> {
    if !saved { return Ok(Vec::new()); }
    let (tx, rx) = mpsc::channel();
    unsafe {
        anchor.webview().cast::<ICoreWebView2_13>()?.Profile()?
            .cast::<ICoreWebView2Profile7>()?.GetBrowserExtensions(
                &ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
                    let _ = tx.send((res, list));
                    Ok(())
                })),
            )?;
        let (status, list) = wait_with_pump(rx)?;
        status?;
        let mut result = Vec::new();
        if let Some(list) = list {
            let mut count = 0;
            list.Count(&mut count)?;
            for i in 0..count {
                let Ok(ext) = list.GetValueAtIndex(i) else { continue };
                let mut name = windows::core::PWSTR::null();
                if ext.Name(&mut name).is_err() { continue; }
                let name = webview2_com::take_pwstr(name);
                let mut id = windows::core::PWSTR::null();
                if ext.Id(&mut id).is_err() { continue; }
                result.push((name, webview2_com::take_pwstr(id), ext));
            }
        }
        Ok(result)
    }
}

fn set_ext_enabled(ext: &ICoreWebView2BrowserExtension, enable: bool) -> Result<()> {
    let mut state = windows::core::BOOL::default();
    if unsafe { ext.IsEnabled(&mut state) }.is_ok() && state.as_bool() == enable {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    unsafe {
        ext.Enable(
            enable,
            &BrowserExtensionEnableCompletedHandler::create(Box::new(move |res| {
                let _ = tx.send(res);
                Ok(())
            })),
        )?;
    }
    wait_with_pump(rx)??;
    unsafe { ext.IsEnabled(&mut state)?; }
    if state.as_bool() != enable { return Err("WebView2 did not apply the extension change.".into()); }
    Ok(())
}

fn remove_ext(ext: &ICoreWebView2BrowserExtension) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        ext.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(
            move |res| {
                let _ = tx.send(res);
                Ok(())
            },
        )))?;
    }
    wait_with_pump(rx)??;
    Ok(())
}

pub struct Manager {
    pub idm: idm::Module,
    root: PathBuf,
    registry: PathBuf,
    items: Vec<ExtensionInfo>,
    handles: HashMap<String, ICoreWebView2BrowserExtension>,
}

impl Manager {
    pub fn load(data_dir: &Path) -> Self {
        let root = data_dir.join("Extensions");
        let registry = data_dir.join("extensions.json");
        let mut items: Vec<ExtensionInfo> = fs::read(&registry)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        items.retain(|e| root.join(&e.id).join("manifest.json").is_file());
        Self {
            idm: idm::Module::default(),
            root,
            registry,
            items,
            handles: HashMap::new(),
        }
    }

    pub fn list(&self) -> &[ExtensionInfo] {
        &self.items
    }

    fn save(&self) -> Result<()> {
        let tmp = self.registry.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.items)?)?;
        fs::rename(tmp, &self.registry)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn start(&mut self, anchor: &WebView, saved: bool) {
        self.attach(anchor, installed(anchor, saved).unwrap());
    }

    pub fn attach(&mut self, anchor: &WebView, installed: Installed) {
        let mut existing = HashMap::new();
        for (name, rid, ext) in installed {
            if idm::is_idm(&rid) {
                self.idm.attach(ext, rid);
            } else if name != "uBlock Origin" {
                existing.insert(name, (ext, rid));
            }
        }
        for item in &mut self.items {
            let dir = self.root.join(&item.id);
            if let Ok(meta) = parse_manifest(&dir) {
                item.action = meta.action;
                item.options = meta.options;
            }
            let entry = existing.remove(&item.name).or_else(|| {
                item.enabled.then(|| add_to_profile(anchor, &dir).ok()).flatten()
            });
            if let Some((ext, rid)) = entry {
                // Use the actual state if the runtime rejected the request.
                if set_ext_enabled(&ext, item.enabled).is_err() {
                    let mut state = windows::core::BOOL::default();
                    item.enabled = unsafe { ext.IsEnabled(&mut state) }.is_ok() && state.as_bool();
                }
                item.runtime_id = Some(rid);
                self.handles.insert(item.id.clone(), ext);
            }
        }
    }

    pub fn bundled(&mut self, _anchor: &WebView) -> Result<()> {
        let marker = self.root.join("vencord-initialized");
        if !marker.exists() {
            if !self.items.iter().any(|e| e.name == "Vencord Web") {
                fs::create_dir_all(&self.root)?;
                let stage = tempfile::tempdir_in(&self.root)?;
                unpack_archive(include_bytes!("../vendor/Vencord-1.15.22.zip"), stage.path())?;
                let meta = parse_manifest(stage.path())?;
                let id = slug(&meta.name);
                let target = self.root.join(&id);
                let stage_path = stage.keep();
                if let Err(e) = fs::rename(&stage_path, &target) {
                    let _ = fs::remove_dir_all(&stage_path);
                    return Err(e.into());
                }
                self.items.push(ExtensionInfo {
                    id,
                    name: meta.name,
                    version: meta.version,
                    description: meta.description,
                    options: meta.options,
                    action: meta.action,
                    access: None,
                    enabled: false,
                    runtime_id: None,
                });
                self.save()?;
            }
            fs::write(marker, b"1.15.22")?;
        }
        Ok(())
    }

    pub fn install_store(
        &mut self,
        anchor: &WebView,
        package: store::Package,
        requested: &str,
    ) -> Result<ExtensionInfo> {
        if package.id != requested {
            return Err("Extension package does not match the selected listing.".into());
        }
        if self
            .items
            .iter()
            .any(|e| e.runtime_id.as_deref() == Some(requested))
        {
            return Err("This extension is already installed.".into());
        }
        let info = self.install_inner(anchor, package.dir.path(), Some(package.notice))?;
        if info.runtime_id.as_deref() != Some(requested) {
            self.remove(&info.id)?;
            return Err("WebView2 returned an unexpected extension ID.".into());
        }
        Ok(info)
    }
    pub fn install(&mut self, anchor: &WebView, src: &Path) -> Result<ExtensionInfo> {
        self.install_inner(anchor, src, None)
    }
    fn install_inner(
        &mut self,
        anchor: &WebView,
        src: &Path,
        access: Option<String>,
    ) -> Result<ExtensionInfo> {
        fs::create_dir_all(&self.root)?;
        let stage = tempfile::tempdir_in(&self.root)?;
        if src.is_dir() {
            if !src.join("manifest.json").is_file() {
                return Err("Choose an unpacked extension folder containing manifest.json.".into());
            }
            let (mut files, mut bytes) = (0, 0);
            copy_dir(src, stage.path(), &mut files, &mut bytes)?;
        } else {
            extract_archive(src, stage.path())?;
        }
        let meta = parse_manifest(stage.path())?;
        if meta.name.eq_ignore_ascii_case("uBlock Origin") {
            return Err(
                "uBlock Origin is already built into Naut (see Settings → Extensions).".into(),
            );
        }
        let id = slug(&meta.name);
        let target = self.root.join(&id);
        let stage_path = stage.keep();
        if let Err(e) = fs::rename(&stage_path, &target) {
            let _ = fs::remove_dir_all(&stage_path);
            return Err(e.into());
        }
        let (ext, rid) = match add_to_profile(anchor, &target) {
            Ok(pair) => pair,
            Err(e) => {
                let _ = fs::remove_dir_all(&target);
                return Err(e);
            }
        };
        let info = ExtensionInfo {
            id: id.clone(),
            name: meta.name,
            version: meta.version,
            description: meta.description,
            options: meta.options,
            action: meta.action,
            access,
            enabled: true,
            runtime_id: Some(rid),
        };
        self.handles.insert(id, ext);
        self.items.push(info.clone());
        self.save()?;
        Ok(info)
    }

    pub fn set_enabled(&mut self, anchor: &WebView, id: &str, enabled: bool) -> Result<()> {
        let Some(item) = self.items.iter_mut().find(|e| e.id == id) else {
            return Ok(());
        };
        if !self.handles.contains_key(id) {
            let dir = self.root.join(id);
            let (ext, rid) = add_to_profile(anchor, &dir)?;
            item.runtime_id = Some(rid);
            self.handles.insert(id.to_owned(), ext);
        }
        if let Some(ext) = self.handles.get(id) {
            set_ext_enabled(ext, enabled)?;
        }
        item.enabled = enabled;
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        if !self.items.iter().any(|entry| entry.id == id)
            || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Unknown extension.".into());
        }
        if let Some(ext) = self.handles.get(id) {
            remove_ext(ext)?;
            self.handles.remove(id);
        }
        self.items.retain(|e| e.id != id);
        let dir = self.root.join(id);
        if dir.exists() {
            let _ = fs::remove_dir_all(dir);
        }
        self.save()
    }

    pub fn action_url(&self, id: &str) -> Option<String> {
        let item = self.items.iter().find(|e| e.id == id && e.enabled)?;
        let rid = item.runtime_id.as_deref()?;
        Some(format!(
            "chrome-extension://{rid}/{}",
            item.action.as_deref()?
        ))
    }
    pub fn options_url(&self, id: &str) -> Option<String> {
        let item = self.items.iter().find(|e| e.id == id && e.enabled)?;
        let rid = item.runtime_id.as_deref()?;
        let page = item.options.as_deref()?;
        Some(format!("chrome-extension://{rid}/{page}"))
    }

    pub fn runtime_ids(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|e| e.enabled)
            .filter_map(|e| e.runtime_id.clone())
            .chain(self.idm.runtime_id())
            .collect()
    }
}

// Isolate the panel from the toolbar IPC bridge.
pub fn panel(parent: &tao::window::Window, anchor: &WebView, url: &str) -> Result<WebView> {
    let origin = url::Url::parse(url)?
        .host_str()
        .ok_or("Missing extension identifier")?
        .to_owned();
    let prefix = format!("chrome-extension://{origin}/");
    if !url.starts_with(&prefix) {
        return Err("Invalid extension page".into());
    }
    let view = wry::WebViewBuilder::new()
        .with_environment(anchor.environment())
        .with_profile_name("Sites")
        .with_bounds(super::rect(0, 0, 410, 700))
        .with_visible(false)
        .with_focused(false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_navigation_handler(move |url| url.starts_with(&prefix))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_url(url)
        .build_as_child(parent)?;
    crate::downloads::suppress_default_dialog(&view);
    Ok(view)
}
pub mod idm;
pub mod store;
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extracts_zip_and_crx_with_manifest() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut zip_bytes = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut zip_bytes));
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("pkg/manifest.json", opts)?;
            z.write_all(
                br#"{"manifest_version":3,"name":"Demo Ext","version":"2.1","description":"Sample","options_ui":{"page":"options.html"}}"#,
            )?;
            z.start_file("pkg/options.html", opts)?;
            z.write_all(b"<h1>Options</h1>")?;
            z.finish()?;
        }
        // Test standard .zip with nested wrapper folder
        let zip_path = root.path().join("demo.zip");
        fs::write(&zip_path, &zip_bytes)?;
        let out_zip = root.path().join("out_zip");
        extract_archive(&zip_path, &out_zip)?;
        let meta = parse_manifest(&out_zip)?;
        assert_eq!(meta.name, "Demo Ext");
        assert_eq!(meta.version, "2.1");
        assert_eq!(meta.options.as_deref(), Some("options.html"));

        // Test .crx (CRX3 header bytes followed by ZIP payload)
        let mut crx_bytes = b"Cr24\x03\x00\x00\x00\x04\x00\x00\x00XXXX".to_vec();
        crx_bytes.extend_from_slice(&zip_bytes);
        let crx_path = root.path().join("demo.crx");
        fs::write(&crx_path, &crx_bytes)?;
        let out_crx = root.path().join("out_crx");
        extract_archive(&crx_path, &out_crx)?;
        assert_eq!(parse_manifest(&out_crx)?.name, "Demo Ext");
        Ok(())
    }
}
