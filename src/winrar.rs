//! Silent background extraction of built-in archive downloads into a dedicated subfolder
//! using an installed WinRAR or 7-Zip.
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    WinRar(PathBuf),
    SevenZip(PathBuf),
}

impl Backend {
    pub fn name(&self) -> &'static str {
        match self {
            Self::WinRar(_) => "WinRAR",
            Self::SevenZip(_) => "7-Zip",
        }
    }
    pub fn exe(&self) -> &Path {
        match self {
            Self::WinRar(p) | Self::SevenZip(p) => p,
        }
    }
}

pub fn find_winrar() -> Option<PathBuf> {
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Ok(key) = RegKey::predef(hive)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\WinRAR.exe")
            && let Ok(raw) = key.get_value::<String, _>("")
        {
            let exe = PathBuf::from(raw.trim().trim_matches('"'));
            if exe
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("winrar.exe"))
                && exe.is_file()
            {
                return Some(exe);
            }
        }
    }
    ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("WinRAR").join("WinRAR.exe"))
        .find(|exe| exe.is_file())
}

pub fn find_7zip() -> Option<PathBuf> {
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Ok(key) = RegKey::predef(hive).open_subkey(r"SOFTWARE\7-Zip") {
            for value in ["Path64", "Path"] {
                if let Ok(dir) = key.get_value::<String, _>(value) {
                    let exe = PathBuf::from(dir.trim().trim_matches('"')).join("7z.exe");
                    if exe.is_file() {
                        return Some(exe);
                    }
                }
            }
        }
        if let Ok(key) = RegKey::predef(hive)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\7zFM.exe")
            && let Ok(raw) = key.get_value::<String, _>("Path")
        {
            let exe = PathBuf::from(raw.trim().trim_matches('"')).join("7z.exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("7-Zip").join("7z.exe"))
        .find(|exe| exe.is_file())
}

pub fn find_backend() -> Option<Backend> {
    find_winrar()
        .map(Backend::WinRar)
        .or_else(|| find_7zip().map(Backend::SevenZip))
}

fn multipart_part_number(stem: &str) -> Option<(&str, u32)> {
    let idx = stem.rfind('.')?;
    let suffix = &stem[idx + 1..];
    if suffix.len() < 5 || !suffix[..4].eq_ignore_ascii_case("part") {
        return None;
    }
    let digits = &suffix[4..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = digits.parse::<u32>().ok()?;
    let base = &stem[..idx];
    (!base.is_empty()).then_some((base, num))
}

pub fn is_supported_archive(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("7z") {
        return true;
    }
    if ext.eq_ignore_ascii_case("rar") {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && let Some((_, part)) = multipart_part_number(stem)
        {
            return part == 1;
        }
        return true;
    }
    false
}

/// Always extracts into a dedicated subfolder named after the archive next to it
/// (matching WinRAR's "Extract to <name>\" option), never dumping loose files into Downloads.
pub fn destination_dir(archive: &Path) -> Option<PathBuf> {
    let parent = archive.parent()?;
    let raw_stem = archive.file_stem()?.to_str()?.trim();
    if raw_stem.is_empty() {
        return None;
    }
    let clean_stem = if archive
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("rar"))
    {
        multipart_part_number(raw_stem)
            .map(|(base, _)| base.trim())
            .filter(|b| !b.is_empty())
            .unwrap_or(raw_stem)
    } else {
        raw_stem
    };
    let clean_stem = clean_stem.trim_end_matches(['.', ' ']);
    if clean_stem.is_empty() {
        return None;
    }
    let name = if parent.join(clean_stem).is_file() {
        format!("{clean_stem}-extracted")
    } else {
        clean_stem.to_owned()
    };
    // Extraction overwrites without asking. Never reuse a folder that may hold
    // edited files or an earlier download.
    std::iter::once(name.clone())
        .chain((2..1000).map(|n| format!("{name} ({n})")))
        .map(|name| parent.join(name))
        .find(|path| !path.exists())
}

#[derive(Clone)]
pub struct AutoExtract {
    backend: Option<Backend>,
    enabled: Arc<AtomicBool>,
    delete_after: Arc<AtomicBool>,
}

impl AutoExtract {
    pub fn detect(enabled: bool, delete_after: bool) -> Self {
        Self::with_backend(find_backend(), enabled, delete_after)
    }

    pub fn with_backend(backend: Option<Backend>, enabled: bool, delete_after: bool) -> Self {
        Self {
            backend,
            enabled: Arc::new(AtomicBool::new(enabled)),
            delete_after: Arc::new(AtomicBool::new(delete_after)),
        }
    }

    pub fn available(&self) -> bool {
        self.backend.is_some()
    }

    pub fn backend_name(&self) -> Option<&'static str> {
        self.backend.as_ref().map(Backend::name)
    }

    pub fn apply(&self, enabled: bool, delete_after: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.delete_after.store(delete_after, Ordering::Relaxed);
    }

    pub fn plan(&self, archive: &Path) -> Option<(Backend, PathBuf, bool)> {
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        let backend = self.backend.as_ref()?.clone();
        if !backend.exe().is_file()
            || !archive.is_absolute()
            || !archive.is_file()
            || !is_supported_archive(archive)
        {
            return None;
        }
        let dest = destination_dir(archive)?;
        let is_multipart = archive
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("rar"))
            && archive
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(multipart_part_number)
                .is_some();
        let delete_after = self.delete_after.load(Ordering::Relaxed) && !is_multipart;
        Some((backend, dest, delete_after))
    }
}

pub fn extract(
    backend: &Backend,
    archive: &Path,
    dest: &Path,
    delete_after: bool,
) -> std::result::Result<PathBuf, String> {
    let existed = dest.is_dir();
    fs::create_dir_all(dest).map_err(|e| format!("Could not create extract folder: {e}"))?;
    let status = match backend {
        Backend::WinRar(exe) => {
            let mut dest_arg = dest.as_os_str().to_os_string();
            if !dest_arg.to_string_lossy().ends_with(['\\', '/']) {
                dest_arg.push("\\");
            }
            Command::new(exe)
                .creation_flags(CREATE_NO_WINDOW)
                .args(["x", "-ibck", "-inul", "-y", "-p-", "--"])
                .arg(archive)
                .arg(&dest_arg)
                .status()
        }
        Backend::SevenZip(exe) => {
            let mut out_flag = std::ffi::OsString::from("-o");
            out_flag.push(dest.as_os_str());
            Command::new(exe)
                .creation_flags(CREATE_NO_WINDOW)
                .args(["x", "-y", "-p-"])
                .arg(&out_flag)
                .arg("--")
                .arg(archive)
                .status()
        }
    }
    .map_err(|e| format!("Could not run {}: {e}", backend.name()))?;

    let has_output = fs::read_dir(dest)
        .ok()
        .and_then(|mut it| it.next())
        .is_some();
    if !status.success() || !has_output {
        if !existed {
            let _ = fs::remove_dir(dest);
        }
        return Err(format!("{} could not extract this archive.", backend.name()));
    }
    if delete_after {
        let _ = fs::remove_file(archive);
    }
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_supported_archives_and_skips_secondary_parts() {
        assert!(is_supported_archive(Path::new(r"C:\Downloads\game.rar")));
        assert!(is_supported_archive(Path::new(r"C:\Downloads\game.ZIP")));
        assert!(is_supported_archive(Path::new(r"C:\Downloads\game.7z")));
        assert!(is_supported_archive(Path::new(
            r"C:\Downloads\game.part1.rar"
        )));
        assert!(is_supported_archive(Path::new(
            r"C:\Downloads\game.part01.rar"
        )));
        assert!(!is_supported_archive(Path::new(
            r"C:\Downloads\game.part2.rar"
        )));
        assert!(!is_supported_archive(Path::new(
            r"C:\Downloads\game.part02.rar"
        )));
        assert!(!is_supported_archive(Path::new(r"C:\Downloads\setup.exe")));
        assert!(!is_supported_archive(Path::new(r"C:\Downloads\notes.txt")));
    }

    #[test]
    fn builds_subfolder_next_to_archive() {
        assert_eq!(
            destination_dir(Path::new(r"C:\Downloads\Fishbowl-SteamRIP.com.rar")),
            Some(PathBuf::from(r"C:\Downloads\Fishbowl-SteamRIP.com"))
        );
        assert_eq!(
            destination_dir(Path::new(r"C:\Downloads\Archive.part01.rar")),
            Some(PathBuf::from(r"C:\Downloads\Archive"))
        );
    }

    #[test]
    fn never_extracts_over_an_existing_folder() -> crate::Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("mod.zip");
        assert_eq!(destination_dir(&archive), Some(dir.path().join("mod")));
        fs::create_dir(dir.path().join("mod"))?;
        assert_eq!(destination_dir(&archive), Some(dir.path().join("mod (2)")));
        fs::create_dir(dir.path().join("mod (2)"))?;
        assert_eq!(destination_dir(&archive), Some(dir.path().join("mod (3)")));
        let plain = dir.path().join("notes.zip");
        fs::write(dir.path().join("notes"), b"file")?;
        assert_eq!(destination_dir(&plain), Some(dir.path().join("notes-extracted")));
        Ok(())
    }

    #[test]
    fn skips_extraction_when_missing_or_disabled_and_supports_7zip() -> crate::Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("sample.zip");
        fs::write(&archive, b"fake")?;
        let missing = AutoExtract::with_backend(None, true, true);
        assert!(!missing.available());
        assert!(missing.backend_name().is_none());
        assert!(missing.plan(&archive).is_none());

        let fake_7z = dir.path().join("7z.exe");
        fs::write(&fake_7z, b"exe")?;
        let cfg = AutoExtract::with_backend(Some(Backend::SevenZip(fake_7z)), false, true);
        assert!(cfg.available());
        assert_eq!(cfg.backend_name(), Some("7-Zip"));
        assert!(cfg.plan(&archive).is_none());
        cfg.apply(true, true);
        let (backend, dest, delete) = cfg.plan(&archive).expect("planned");
        assert_eq!(backend.name(), "7-Zip");
        assert_eq!(dest, dir.path().join("sample"));
        assert!(delete);
        cfg.apply(true, false);
        let (_, _, delete) = cfg.plan(&archive).expect("planned");
        assert!(!delete);
        Ok(())
    }

    #[test]
    fn extracts_zip_into_subfolder_silently_and_respects_delete_flag() -> crate::Result<()> {
        let Some(backend) = find_backend() else {
            return Ok(());
        };
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("test-pack.zip");
        {
            let file = fs::File::create(&archive)?;
            let mut zip = zip::ZipWriter::new(file);
            let opts: zip::write::SimpleFileOptions = Default::default();
            zip.start_file("loose.txt", opts)?;
            std::io::Write::write_all(&mut zip, b"inside folder")?;
            zip.finish()?;
        }
        let dest = destination_dir(&archive).unwrap();
        let out = extract(&backend, &archive, &dest, true).map_err(std::io::Error::other)?;
        assert_eq!(out, dest);
        assert!(!dir.path().join("loose.txt").exists(), "must not dump into Downloads root");
        assert_eq!(fs::read_to_string(dest.join("loose.txt"))?, "inside folder");
        assert!(!archive.exists(), "archive should be deleted when delete_after=true");
        Ok(())
    }
}
