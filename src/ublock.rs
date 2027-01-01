//! Full uBlock Origin, installed once per WebView2 site profile.
use super::Result;
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::mpsc,
};
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    ProfileAddBrowserExtensionCompletedHandler, wait_with_pump,
};
use windows::core::{BOOL, HSTRING, Interface};
use wry::{WebView, WebViewExtWindows};

pub struct Blocker {
    extension: Option<ICoreWebView2BrowserExtension>,
    directory: PathBuf,
    temporary: bool,
    // Keep the profile alive when the last web tab closes.
    anchor: WebView,
}
pub fn unpack(directory: &Path, temporary: bool) -> zip::result::ZipResult<()> {
    let archive = include_bytes!("../vendor/uBlock0_1.77.4.chromium.zip");
    zip::ZipArchive::new(Cursor::new(&archive[..]))?.extract(directory)?;
    if temporary {
        // These next-launch caches are discarded with the temporary profile.
        // Never change filter compilation, source lists or installed saved profiles.
        let storage = directory.join("uBlock0.chromium/js/storage.js");
        let source = std::fs::read_to_string(&storage)?;
        let snapshot = "const create = async function() {\n        vAPI.alarms.clear('createSelfie');\n        createTimer.off();";
        if source.matches(snapshot).count() == 1 {
            let patched = source.replace(snapshot, &format!("{snapshot}\n        // Naut temporary profile, 2026-12-21.\n        return;"));
            std::fs::write(storage, patched)?;
        }
        // The reader accepts plain strings. Avoid allocating another copy of
        // large filter lists and a compression workspace in the serializer.
        let cache = directory.join("uBlock0.chromium/js/cachestorage.js");
        let source = std::fs::read_to_string(&cache)?;
        let writer = "const compress = async (bin, key, data) => {";
        let reader = "if ( s14e.isSerialized(data) === false ) { return; }";
        if source.matches(writer).count() == 1 && source.contains(reader) {
            let plain = r#"
        // Naut temporary profile, 2026-12-21. Store large text as-is.
        if ( typeof data === 'string' && data.length >= 1048576 && !s14e.isSerialized(data) ) {
            bin[key] = data;
            return;
        }"#;
            std::fs::write(cache, source.replace(writer, &format!("{writer}{plain}")))?;
        }
    }
    Ok(())
}

#[test]
fn only_ephemeral_profiles_skip_expensive_cache_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for temporary in [true, false] {
        let root = dir.path().join(if temporary { "temp" } else { "saved" });
        unpack(&root, temporary)?;
        let storage = std::fs::read_to_string(root.join("uBlock0.chromium/js/storage.js"))?;
        assert_eq!(storage.contains("// Naut temporary profile"), temporary);
        let cache = std::fs::read_to_string(root.join("uBlock0.chromium/js/cachestorage.js"))?;
        assert_eq!(cache.contains("Store large text as-is"), temporary);
        assert!(storage.contains("this.compileFilters(rawDetails.content"));
        assert!(storage.contains("return { assetKey, content: compiledContent };"));
    }
    Ok(())
}

impl Blocker {
    pub fn anchor(&self) -> &WebView {
        &self.anchor
    }
    pub fn new(anchor: WebView, root: &Path) -> Self {
        Self {
            extension: None,
            temporary: false,
            directory: root.join("extension"),
            anchor,
        }
    }
    pub fn runtime_id(&self) -> Option<String> {
        let mut id = windows::core::PWSTR::null();
        unsafe { self.extension.as_ref()?.Id(&mut id) }.ok()?;
        Some(webview2_com::take_pwstr(id))
    }
    pub fn enabled(&self) -> bool {
        let Some(ext) = &self.extension else {
            return false;
        };
        let mut value = BOOL::default();
        unsafe { ext.IsEnabled(&mut value).is_ok() && value.as_bool() }
    }
    pub fn start(&mut self, enable: bool, saved: bool) -> Result<()> {
        let installed = crate::extensions::installed(&self.anchor, saved)?;
        self.attach(enable, saved, &installed)
    }
    pub fn attach(&mut self, enable: bool, saved: bool, installed: &crate::extensions::Installed) -> Result<()> {
        self.temporary = !saved;
        self.extension = installed.iter().find(|(name, _, _)| name == "uBlock Origin")
            .map(|(_, _, ext)| ext.clone());
        self.set(enable)
    }
    pub fn set(&mut self, enable: bool) -> Result<()> {
        if self.enabled() == enable {
            return Ok(());
        }
        if self.extension.is_none() {
            if !self
                .directory
                .join("uBlock0.chromium/manifest.json")
                .is_file()
            {
                unpack(&self.directory, self.temporary)?;
            }
            let dir = self.directory.join("uBlock0.chromium");
            let (tx, rx) = mpsc::channel();
            unsafe {
                self.anchor
                    .webview()
                    .cast::<ICoreWebView2_13>()?
                    .Profile()?
                    .cast::<ICoreWebView2Profile7>()?
                    .AddBrowserExtension(
                        &HSTRING::from(dir.as_path()),
                        &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
                            move |res, ext| {
                                let _ = tx.send((res, ext));
                                Ok(())
                            },
                        )),
                    )?;
            }
            let (res, ext) = wait_with_pump(rx)?;
            res?;
            self.extension = Some(ext.ok_or("The runtime could not load uBlock Origin.")?);
        }
        if self.enabled() != enable {
            let (tx, rx) = mpsc::channel();
            unsafe {
                self.extension.as_ref().unwrap().Enable(
                    enable,
                    &BrowserExtensionEnableCompletedHandler::create(Box::new(move |res| {
                        let _ = tx.send(res);
                        Ok(())
                    })),
                )?;
            }
            wait_with_pump(rx)??;
        }
        if self.enabled() != enable {
            return Err("WebView2 did not confirm the uBlock Origin change.".into());
        }
        Ok(())
    }
}
