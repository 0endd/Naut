//! Detect standard profile folders on demand using file names and safe profile metadata.
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    #[serde(skip)]
    pub path: PathBuf,
    pub browser: String,
    pub name: String,
    pub data: Vec<&'static str>,
    pub logins: bool,
    pub cookies: bool,
    pub protected: bool,
}

#[derive(Default)]
struct Discovery {
    roots: HashSet<String>,
    paths: HashSet<String>,
    items: Vec<Source>,
}

pub fn discover() -> Vec<Source> {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    scan(roaming.as_deref(), local.as_deref())
}

fn children(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| d.file_type().is_ok_and(|t| t.is_dir()))
        .map(|d| d.path())
}

fn has_chromium_sessions(path: &Path) -> bool {
    if ["Current Tabs", "Last Tabs", "Current Session", "Last Session"]
        .iter()
        .any(|f| path.join(f).is_file())
    {
        return true;
    }
    let sessions = path.join("Sessions");
    let Ok(entries) = fs::read_dir(sessions) else {
        return false;
    };
    entries.flatten().any(|e| {
        let name = e.file_name();
        let s = name.to_string_lossy();
        (s.starts_with("Tabs_") || s.starts_with("Session_"))
            && e.file_type().is_ok_and(|t| t.is_file())
    })
}

fn chromium_profile_names(root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let local_state = root.join("Local State");
    let Ok(meta) = fs::metadata(&local_state) else {
        return map;
    };
    if meta.len() > 8 * 1024 * 1024 {
        return map;
    }
    let Ok(bytes) = fs::read(&local_state) else {
        return map;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return map;
    };
    let Some(cache) = v["profile"]["info_cache"].as_object() else {
        return map;
    };
    for (dir, info) in cache {
        if let Some(name) = info["name"].as_str() {
            let trimmed = name.trim();
            if !trimmed.is_empty() && trimmed.len() <= 80 {
                map.insert(dir.clone(), trimmed.to_owned());
            }
        }
    }
    map
}

fn friendly_name(path: &Path, names: &HashMap<String, String>) -> String {
    let raw = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(label) = names.get(raw.as_ref()) {
        if label.eq_ignore_ascii_case(raw.as_ref()) {
            return label.clone();
        }
        return format!("{label} ({raw})");
    }
    // Strip standard 8-char random Gecko profile salt (e.g. csy8hya6.default-release -> default-release).
    if let Some((prefix, rest)) = raw.split_once('.')
        && prefix.len() == 8
        && prefix.bytes().all(|b| b.is_ascii_alphanumeric())
        && !rest.is_empty()
    {
        return rest.to_owned();
    }
    raw.into_owned()
}

fn normalized_path_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.replace('/', "\\").to_ascii_lowercase()
}

fn is_backup_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("before-restore")
        || lower.contains("backup")
        || lower.ends_with(".bak")
        || lower.ends_with(".old")
        || lower.ends_with(".tmp")
}

pub(crate) fn is_app_bound_chromium(profile: &Path) -> bool {
    let candidates = [
        Some(profile.join("Local State")),
        profile.parent().map(|p| p.join("Local State")),
        profile
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("Local State")),
    ];
    for candidate in candidates.into_iter().flatten() {
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(&candidate) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        if v["os_crypt"]["app_bound_encrypted_key"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return true;
        }
    }
    false
}

fn identify(
    path: &Path,
    browser: &str,
    names: &HashMap<String, String>,
    profiles: &mut Discovery,
) {
    let raw_name = path.file_name().unwrap_or_default().to_string_lossy();
    if matches!(
        raw_name.as_ref(),
        "System Profile" | "Guest Profile" | "Crashpad" | "ShaderCache" | "GrShaderCache"
    ) || is_backup_dir_name(&raw_name)
    {
        return;
    }
    let has = |file: &str| path.join(file).is_file();
    let places = has("places.sqlite");
    let marks = has("Bookmarks");
    let history = has("History");
    let chromium_cookies = has("Network/Cookies") || has("Cookies");
    let chromium_logins = has("Login Data") || has("Login Data For Account");
    let is_chromium = !places && (marks || history || chromium_cookies || chromium_logins);
    let protected = is_chromium && is_app_bound_chromium(path);
    let mut data = vec![];
    if places || marks {
        data.push("Bookmarks")
    }
    if places || history {
        data.push("History")
    }
    if crate::import::SESSION_FILES.iter().any(|p| has(p)) || has_chromium_sessions(path) {
        data.push("Saved tabs")
    }
    let cookies = !protected && (has("cookies.sqlite") || chromium_cookies);
    if cookies {
        data.push("Cookies")
    }
    let logins = !protected && (has("logins.json") || chromium_logins);
    if logins {
        data.push("Logins")
    }
    if (!data.is_empty() || protected) && profiles.paths.insert(normalized_path_key(path)) {
        profiles.items.push(Source {
            protected,
            path: path.to_owned(),
            browser: browser.into(),
            name: friendly_name(path, names),
            data,
            logins,
            cookies,
        })
    }
}

// Recognise the data format independently of the browser name. Some browsers
// keep files in the root itself, others have one subdirectory per profile.
fn collect(root: &Path, browser: &str, profiles: &mut Discovery) {
    if !root.is_dir() || !profiles.roots.insert(normalized_path_key(root)) {
        return;
    }
    let names = chromium_profile_names(root);
    identify(root, browser, &names, profiles);
    for path in children(root) {
        identify(&path, browser, &names, profiles)
    }
}

pub fn custom(root: &Path) -> Vec<Source> {
    let mut profiles = Discovery::default();
    let browser = root.file_name().unwrap_or_default().to_string_lossy();
    for sub in [
        "",
        "Profiles",
        "User Data",
        "Profile",
        "Data/profile",
        "Data/User Data",
        "Data/Browser",
        "Browser/TorBrowser/Data/Browser",
        "Application/User Data",
    ] {
        collect(&root.join(sub), &browser, &mut profiles)
    }
    profiles.items
}

fn scan_generic_vendor(vendor: &Path, profiles: &mut Discovery) {
    let name = vendor.file_name().unwrap_or_default().to_string_lossy();
    // Skip Naut's own data folders and backup/restore temp directories.
    if matches!(name.as_ref(), "Vesper" | "Naut") || is_backup_dir_name(&name) {
        return;
    }
    let chromium = vendor.join("User Data");
    if chromium.join("Local State").is_file() {
        collect(&chromium, &name, profiles);
    }
    if vendor.join("profiles.ini").is_file() {
        collect(&vendor.join("Profiles"), &name, profiles);
    }
    // Check one level deeper for <Vendor>/<Product>/User Data or profiles.ini
    for child in children(vendor) {
        let cname = child.file_name().unwrap_or_default().to_string_lossy();
        if matches!(cname.as_ref(), "Vesper" | "Naut") || is_backup_dir_name(&cname) {
            continue;
        }
        let nested_chromium = child.join("User Data");
        if nested_chromium.join("Local State").is_file() {
            collect(&nested_chromium, &cname, profiles);
        }
        if child.join("profiles.ini").is_file() {
            collect(&child.join("Profiles"), &cname, profiles);
        }
    }
}

fn scan(roaming: Option<&Path>, local: Option<&Path>) -> Vec<Source> {
    let mut profiles = Discovery::default();
    for (base, roots) in [
        (
            roaming,
            &[
                ("LibreWolf", "librewolf/Profiles"),
                ("Firefox", "Mozilla/Firefox/Profiles"),
                ("Zen", "zen/Profiles"),
                ("Waterfox", "Waterfox/Profiles"),
                ("Floorp", "Floorp/Profiles"),
                ("Mercury", "mercury/Profiles"),
                ("Pulse Browser", "Pulse Browser/Profiles"),
                ("Midori", "Midori/Profiles"),
                ("Pale Moon", "Moonchild Productions/Pale Moon/Profiles"),
                ("Basilisk", "Basilisk-Dev/Basilisk/Profiles"),
                ("SeaMonkey", "Mozilla/SeaMonkey/Profiles"),
                ("Mullvad Browser", "Mullvad Browser/Profiles"),
                ("Opera", "Opera Software/Opera Stable"),
                ("Opera GX", "Opera Software/Opera GX Stable"),
                ("Opera Air", "Opera Software/Opera Air Stable"),
                ("Opera Beta", "Opera Software/Opera Next"),
                ("Opera Developer", "Opera Software/Opera Developer"),
            ][..],
        ),
        (
            local,
            &[
                ("Chrome", "Google/Chrome/User Data"),
                ("Chrome Beta", "Google/Chrome Beta/User Data"),
                ("Chrome Dev", "Google/Chrome Dev/User Data"),
                ("Chrome Canary", "Google/Chrome SxS/User Data"),
                ("Edge", "Microsoft/Edge/User Data"),
                ("Edge Beta", "Microsoft/Edge Beta/User Data"),
                ("Edge Dev", "Microsoft/Edge Dev/User Data"),
                ("Edge Canary", "Microsoft/Edge SxS/User Data"),
                ("Brave", "BraveSoftware/Brave-Browser/User Data"),
                ("Brave Beta", "BraveSoftware/Brave-Browser-Beta/User Data"),
                (
                    "Brave Nightly",
                    "BraveSoftware/Brave-Browser-Nightly/User Data",
                ),
                ("Opera", "Opera Software/Opera Stable"),
                ("Opera GX", "Opera Software/Opera GX Stable"),
                ("Vivaldi", "Vivaldi/User Data"),
                ("Vivaldi Snapshot", "Vivaldi Snapshot/User Data"),
                ("Chromium", "Chromium/User Data"),
                ("Ungoogled Chromium", "Ungoogled Chromium/User Data"),
                ("Arc", "Arc/User Data"),
                ("Dia", "Dia/User Data"),
                ("Comet", "Perplexity/Comet/User Data"),
                ("Helium", "imput/Helium/User Data"),
                ("Supermium", "Supermium/User Data"),
                ("Thorium", "Thorium/User Data"),
                ("Catsxp", "Catsxp/User Data"),
                ("Yandex", "Yandex/YandexBrowser/User Data"),
                ("Avast Secure Browser", "AVAST Software/Browser/User Data"),
                ("AVG Secure Browser", "AVG/Browser/User Data"),
                ("CCleaner Browser", "CCleaner Browser/User Data"),
                ("Norton Private Browser", "Norton/Browser/User Data"),
                ("Naver Whale", "Naver/Naver Whale/User Data"),
                ("Comodo Dragon", "Comodo/Dragon/User Data"),
                ("Epic", "Epic Privacy Browser/User Data"),
                ("Slimjet", "Slimjet/User Data"),
                ("Cent Browser", "CentBrowser/User Data"),
                ("Maxthon", "Maxthon/Application/User Data"),
                ("Sidekick", "Sidekick/User Data"),
                ("Wavebox", "WaveboxApp/User Data"),
            ][..],
        ),
    ] {
        let Some(base) = base else { continue };
        for &(browser, path) in roots {
            collect(&base.join(path), browser, &mut profiles)
        }
    }
    // Prefer branded names when the same folder also matches a generic layout.
    for base in [roaming, local].into_iter().flatten() {
        for vendor in children(base) {
            scan_generic_vendor(&vendor, &mut profiles);
        }
    }
    if let Some(local) = local {
        for pkg in children(&local.join("Packages")) {
            let name = pkg.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with("Mozilla.Firefox") {
                collect(
                    &pkg.join("LocalCache/Roaming/Mozilla/Firefox/Profiles"),
                    "Firefox (Store)",
                    &mut profiles,
                )
            } else if name.starts_with("TheBrowserCompany.Arc") {
                collect(
                    &pkg.join("LocalCache/Local/Arc/User Data"),
                    "Arc",
                    &mut profiles,
                )
            } else if name.starts_with("TheBrowserCompany.Dia") {
                collect(
                    &pkg.join("LocalCache/Local/Dia/User Data"),
                    "Dia",
                    &mut profiles,
                )
            }
        }
    }
    profiles.items.sort_by(|a, b| (&a.browser, &a.name).cmp(&(&b.browser, &b.name)));
    profiles.items
}

#[derive(Debug, Serialize)]
pub struct LoginExport {
    #[serde(skip)]
    path: PathBuf,
    pub name: String,
    pub folder: &'static str,
    pub modified: u64,
    #[serde(skip)]
    size: u64,
    #[serde(skip)]
    stamp: std::time::SystemTime,
}
impl LoginExport {
    pub fn selected_path(&self) -> Option<&Path> {
        let m = fs::symlink_metadata(&self.path).ok()?;
        (regular_export(&m) && m.len() == self.size && m.modified().ok()? == self.stamp)
            .then_some(self.path.as_path())
    }
}
fn regular_export(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.is_file()
        && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
        && (1..=8 * 1024 * 1024).contains(&m.len())
}

// File names and metadata only. No recursive search, CSV parsing or credential
// database access during detection. The Rust side retains the selected paths.
fn exports_in(roots: impl IntoIterator<Item = (&'static str, PathBuf)>) -> Vec<LoginExport> {
    let mut files = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (folder, root) in roots {
        if !seen.insert(root.clone()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".csv")
                || ![
                    "password",
                    "login",
                    "passwort",
                    "mot de passe",
                    "contrasena",
                    "saved sign",
                    "bitwarden",
                    "keepass",
                    "1password",
                ]
                .iter()
                .any(|s| lower.contains(s))
            {
                continue;
            }
            let Ok(m) = entry.metadata() else { continue };
            if !regular_export(&m) {
                continue;
            }
            let Ok(stamp) = m.modified() else { continue };
            let modified = stamp
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            files.push(LoginExport {
                path: entry.path(),
                name,
                folder,
                modified,
                size: m.len(),
                stamp,
            });
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.stamp));
    files.truncate(30);
    files
}
pub fn login_exports() -> Vec<LoginExport> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    let dirs = [
        ("Downloads", FOLDERID_Downloads),
        ("Desktop", FOLDERID_Desktop),
        ("Documents", FOLDERID_Documents),
    ];
    exports_in(dirs.into_iter().filter_map(|(label, id)| unsafe {
        let raw = SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        Some((label, path))
    }))
}

#[test]
fn login_candidates_only_use_export_metadata() -> crate::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let sample = root.join("Chrome Passwords (2).csv");
    fs::write(&sample, "synthetic fixture")?;
    fs::write(root.join("logins.csv"), "not a valid CSV")?;
    fs::write(root.join("history.csv"), "test")?;
    fs::write(root.join("logins.json"), "test")?;
    fs::create_dir(root.join("nested"))?;
    fs::write(root.join("nested/logins.csv"), "test")?;
    let files = exports_in([("Downloads", root.to_owned()), ("Desktop", root.to_owned())]);
    assert_eq!(files.len(), 2);
    let info = serde_json::to_string(&files)?;
    assert!(!info.contains("fixture") && !info.contains("path"));
    let selected = files.iter().find(|f| f.name.starts_with("Chrome")).unwrap();
    assert_eq!(selected.selected_path(), Some(sample.as_path()));
    fs::write(&sample, "changed")?;
    assert!(selected.selected_path().is_none());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_browsers_and_portable_profiles() -> crate::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for file in [
            "Opera Software/Opera GX Stable/Bookmarks",
            "zen/Profiles/abcd1234.default-release/places.sqlite",
            "Example/User Data/Local State",
            "Example/User Data/Work/History",
            "Vendor/SubBrowser/User Data/Local State",
            "Vendor/SubBrowser/User Data/Default/Network/Cookies",
            "Other/profiles.ini",
            "Other/Profiles/demo/logins.json",
            "Portable/Data/profile/places.sqlite",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "test")?;
        }
        let items = scan(Some(root), None);
        assert_eq!(
            items.iter().map(|p| p.browser.as_str()).collect::<Vec<_>>(),
            ["Example", "Opera GX", "Other", "SubBrowser", "Zen"]
        );
        assert_eq!(items.last().unwrap().name, "default-release");
        assert!(items.iter().find(|p| p.browser == "SubBrowser").unwrap().cookies);
        assert_eq!(custom(&root.join("Portable")).len(), 1);
        assert_eq!(custom(&root.join("Example/User Data")).len(), 1);
        Ok(())
    }
    #[test]
    fn protected_chromium_profiles_remain_visible_and_import_bookmarks() -> crate::Result<()> {
        let temp = tempfile::tempdir()?;
        for sub in ["Google/Chrome", "Microsoft/Edge", "BraveSoftware/Brave-Browser"] {
            let root = temp.path().join(sub).join("User Data");
            let profile = root.join("Default");
            fs::create_dir_all(&profile)?;
            fs::write(root.join("Local State"), r#"{"os_crypt":{"app_bound_encrypted_key":"test"},"profile":{"info_cache":{"Default":{"name":"Work"}}}}"#)?;
            fs::write(profile.join("Bookmarks"), r#"{"roots":{"bookmark_bar":{"children":[{"url":"https://example.org","name":"Test"}]}}}"#)?;
            fs::write(profile.join("Login Data"), "synthetic")?;
        }
        let sources = scan(None, Some(temp.path()));
        assert_eq!(sources.iter().map(|s| s.browser.as_str()).collect::<Vec<_>>(), ["Brave", "Chrome", "Edge"]);
        for source in sources {
            assert_eq!(source.name, "Work (Default)");
            assert!(source.protected);
            assert_eq!(source.data, ["Bookmarks"]);
            let mut pending = crate::import::PendingImport::default();
            pending.stage(None, &source.path, &crate::Library::default(), &temp.path().join("unused"), "")?;
            assert_eq!(pending.library.marks.len(), 1);
            assert!(pending.logins.is_empty() && pending.cookies.is_empty());
        }
        Ok(())
    }
    #[test]
    fn only_supported_profiles_and_no_paths_in_ui() -> crate::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for file in [
            "librewolf/profiles.ini",
            "librewolf/Profiles/demo/places.sqlite",
            "librewolf/Profiles/demo/cookies.sqlite",
            "librewolf/Profiles/demo/logins.json",
            "librewolf/Profiles/demo/sessionstore-backups/recovery.jsonlz4",
            "librewolf.before-restore-abc123/profiles.ini",
            "librewolf.before-restore-abc123/Profiles/demo/places.sqlite",
            "Google/Chrome/User Data/Profile 2/Bookmarks",
            "Microsoft/Edge/User Data/Default/Login Data",
            "BraveSoftware/Brave-Browser/User Data/Default/Bookmarks",
            "BraveSoftware/Brave-Browser/User Data/Default/Network/Cookies",
            "BraveSoftware/Brave-Browser/User Data/Default/Login Data",
            "Google/Chrome/User Data/System Profile/History",
            "unrelated/places.sqlite",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "synthetic")?;
        }
        // Protection applies to secrets, not to the profile's bookmarks.
        fs::write(
            root.join("BraveSoftware/Brave-Browser/User Data/Local State"),
            r#"{"os_crypt":{"app_bound_encrypted_key":"QVBQQg=="}}"#,
        )?;
        let profiles = scan(Some(root), Some(root));
        assert_eq!(profiles.len(), 4);
        assert!(profiles.iter().all(|p| !p.browser.contains("before-restore")));
        let brave = &profiles[0];
        assert_eq!(brave.browser, "Brave");
        assert!(brave.protected && !brave.cookies && !brave.logins);
        assert_eq!(brave.data, ["Bookmarks"]);
        assert_eq!(profiles.iter().filter(|p| p.browser.eq_ignore_ascii_case("librewolf")).count(), 1);
        assert_eq!(
            profiles[3].data,
            ["Bookmarks", "History", "Saved tabs", "Cookies", "Logins"]
        );
        assert!(profiles[3].logins && profiles[3].cookies);
        assert_eq!(profiles[1].data, ["Bookmarks"]);
        assert!(!profiles[1].logins && !profiles[1].cookies);
        assert!(profiles[2].logins && profiles[2].data == ["Logins"]);
        let json = serde_json::to_string(&profiles)?;
        assert!(!json.contains("path") && !json.contains("synthetic"));
        assert!(scan(None, None).is_empty());
        Ok(())
    }
}
