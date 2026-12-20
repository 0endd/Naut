//! Detect standard profile folders on demand using file names alone.
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub struct Source {
    #[serde(skip)]
    pub path: PathBuf,
    pub browser: String,
    pub name: String,
    data: Vec<&'static str>,
    logins: bool,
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

fn identify(path: &Path, browser: &str, profiles: &mut Vec<Source>) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if matches!(name.as_ref(), "System Profile" | "Guest Profile") {
        return;
    }
    let has = |file: &str| path.join(file).is_file();
    let places = has("places.sqlite");
    let mut data = vec![];
    if places || has("Bookmarks") {
        data.push("Bookmarks")
    }
    if places || has("History") {
        data.push("History")
    }
    if crate::import::SESSION_FILES.iter().any(|p| has(p)) {
        data.push("Saved tabs")
    }
    let logins = has("logins.json") || has("Login Data") || has("Login Data For Account");
    if (logins || !data.is_empty()) && !profiles.iter().any(|s| s.path == path) {
        profiles.push(Source {
            path: path.to_owned(),
            browser: browser.into(),
            name: name.into_owned(),
            data,
            logins,
        })
    }
}

// Recognise the data format independently of the browser name. Some browsers
// keep files in the root itself, others have one subdirectory per profile.
fn collect(root: &Path, browser: &str, profiles: &mut Vec<Source>) {
    if !root.is_dir() {
        return;
    }
    identify(root, browser, profiles);
    for path in children(root) {
        identify(&path, browser, profiles)
    }
}

pub fn custom(root: &Path) -> Vec<Source> {
    let mut profiles = Vec::new();
    let browser = root.file_name().unwrap_or_default().to_string_lossy();
    for sub in [
        "",
        "Profiles",
        "User Data",
        "Data/profile",
        "Data/User Data",
        "Data/Browser",
        "Browser/TorBrowser/Data/Browser",
    ] {
        collect(&root.join(sub), &browser, &mut profiles)
    }
    profiles
}

fn scan(roaming: Option<&Path>, local: Option<&Path>) -> Vec<Source> {
    let mut profiles = Vec::new();
    for (base, roots) in [
        (
            roaming,
            &[
                ("LibreWolf", "librewolf/Profiles"),
                ("Firefox", "Mozilla/Firefox/Profiles"),
                ("Zen", "zen/Profiles"),
                ("Waterfox", "Waterfox/Profiles"),
                ("Floorp", "Floorp/Profiles"),
                ("Pale Moon", "Moonchild Productions/Pale Moon/Profiles"),
                ("Basilisk", "Basilisk-Dev/Basilisk/Profiles"),
                ("SeaMonkey", "Mozilla/SeaMonkey/Profiles"),
                ("Mullvad Browser", "Mullvad Browser/Profiles"),
                ("Opera", "Opera Software/Opera Stable"),
                ("Opera GX", "Opera Software/Opera GX Stable"),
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
                ("Vivaldi", "Vivaldi/User Data"),
                ("Chromium", "Chromium/User Data"),
                ("Yandex", "Yandex/YandexBrowser/User Data"),
                ("Arc", "Arc/User Data"),
                ("Avast Secure Browser", "AVAST Software/Browser/User Data"),
                ("AVG Secure Browser", "AVG/Browser/User Data"),
                ("Naver Whale", "Naver/Naver Whale/User Data"),
                ("Comodo Dragon", "Comodo/Dragon/User Data"),
                ("Epic", "Epic Privacy Browser/User Data"),
                ("Thorium", "Thorium/User Data"),
                ("Slimjet", "Slimjet/User Data"),
            ][..],
        ),
    ] {
        let Some(base) = base else { continue };
        for &(browser, path) in roots {
            collect(&base.join(path), browser, &mut profiles)
        }
        // Check only standard browser layouts for other brands, without
        // recursively searching the user's AppData or personal folders.
        for vendor in children(base) {
            let name = vendor.file_name().unwrap_or_default().to_string_lossy();
            let chromium = vendor.join("User Data");
            if chromium.join("Local State").is_file() {
                collect(&chromium, &name, &mut profiles)
            }
            if vendor.join("profiles.ini").is_file() {
                collect(&vendor.join("Profiles"), &name, &mut profiles)
            }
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
            }
        }
    }
    profiles.sort_by(|a, b| (&a.browser, &a.name).cmp(&(&b.browser, &b.name)));
    profiles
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
            "zen/Profiles/default/places.sqlite",
            "Example/User Data/Local State",
            "Example/User Data/Work/History",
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
            ["Example", "Opera GX", "Other", "Zen"]
        );
        assert_eq!(custom(&root.join("Portable")).len(), 1);
        assert_eq!(custom(&root.join("Example/User Data")).len(), 1);
        Ok(())
    }
    #[test]
    fn only_supported_profiles_and_no_paths_in_ui() -> crate::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for file in [
            "librewolf/Profiles/demo/places.sqlite",
            "librewolf/Profiles/demo/logins.json",
            "librewolf/Profiles/demo/sessionstore-backups/recovery.jsonlz4",
            "Google/Chrome/User Data/Profile 2/Bookmarks",
            "Microsoft/Edge/User Data/Default/Login Data",
            "Google/Chrome/User Data/System Profile/History",
            "unrelated/places.sqlite",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "synthetic")?;
        }
        let profiles = scan(Some(root), Some(root));
        assert_eq!(profiles.len(), 3);
        assert_eq!(profiles[2].data, ["Bookmarks", "History", "Saved tabs"]);
        assert!(profiles[2].logins);
        assert_eq!(profiles[0].data, ["Bookmarks"]);
        assert!(!profiles[0].logins);
        assert!(profiles[1].logins && profiles[1].data.is_empty());
        let json = serde_json::to_string(&profiles)?;
        assert!(!json.contains("path") && !json.contains("synthetic"));
        assert!(scan(None, None).is_empty());
        Ok(())
    }
}
