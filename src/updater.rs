//! Automatic GitHub Releases updater with SHA-256 verification and atomic Windows exe replacement.
use crate::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

use crate::http::agent as http_agent;

pub const REPO: &str = "0endd/Naut";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const MIN_BINARY_BYTES: u64 = 512 * 1024;
const MAX_BINARY_BYTES: u64 = 250 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub current: String,
    pub phase: String,
    pub version: String,
    pub title: String,
    pub notes: String,
    pub url: String,
    pub progress: u8,
    pub message: String,
    pub dismissed: bool,
    #[serde(skip)]
    pub asset_url: String,
    #[serde(skip)]
    pub sha256: Option<String>,
    #[serde(skip)]
    pub size: u64,
}

impl Info {
    pub fn idle() -> Self {
        Self {
            current: CURRENT_VERSION.into(),
            phase: "idle".into(),
            ..Default::default()
        }
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(next)) => next > cur,
        _ => false,
    }
}

fn find_hex64(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
        }
    }
    None
}

pub fn extract_sha256(body: &str) -> Option<String> {
    for line in body.lines() {
        if line.to_ascii_lowercase().contains("naut.exe")
            && let Some(hash) = find_hex64(line)
        {
            return Some(hash);
        }
    }
    find_hex64(body)
}

fn asset_digest_sha256(asset: &serde_json::Value) -> Option<String> {
    let raw = asset["digest"].as_str()?.trim();
    let hex = raw
        .strip_prefix("sha256:")
        .or_else(|| raw.strip_prefix("SHA256:"))?;
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn sidecar(exe: &Path, ext: &str) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(ext);
    PathBuf::from(os)
}

/// Wait for an exiting previous Naut instance (when relaunched after an update) and clean up `.old` / `.new` files.
pub fn handle_startup_args() {
    let mut waited = false;
    if let Some(pid) = std::env::args_os()
        .find_map(|a| a.to_str()?.strip_prefix("--wait-pid=")?.parse::<u32>().ok())
        && pid != 0
        && pid != std::process::id()
    {
        waited = true;
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(handle, 15_000);
                let _ = CloseHandle(handle);
            }
        }
    }
    cleanup_old();
    if waited {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let old = sidecar(&exe, ".old");
        for _ in 0..10 {
            if !old.is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            cleanup_old();
        }
    }
}

pub fn cleanup_old() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // A second launch can hand a link to the window currently downloading.
    // Never delete its in-flight file. New downloads use unique temp files.
    for suffix in [".old", ".new"] {
        let path = sidecar(&exe, suffix);
        if suffix == ".new"
            && !path.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
                t.elapsed()
                    .is_ok_and(|age| age >= Duration::from_secs(3600))
            })
        {
            continue;
        }
        if path.is_file() {
            let _ = fs::remove_file(path);
        }
    }
    if let (Some(dir), Some(name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str())) {
        let prefix = format!("{name}.old.");
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(&prefix))
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn parse_release_json(raw: &str) -> Result<Option<Info>> {
    parse_for_version(raw, CURRENT_VERSION)
}

fn parse_for_version(raw: &str, current: &str) -> Result<Option<Info>> {
    let v: serde_json::Value = serde_json::from_str(raw)?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if tag.is_empty() || !is_newer(current, tag) {
        return Ok(None);
    }
    let prefix = format!("https://github.com/{REPO}/releases/download/{tag}/");
    let assets = v["assets"].as_array().ok_or("Release has no assets.")?;
    let exe_asset = assets.iter().find(|a| {
        let name = a["name"].as_str().unwrap_or("");
        let url = a["browser_download_url"].as_str().unwrap_or("");
        name.eq_ignore_ascii_case("naut.exe") && url.strip_prefix(&prefix) == Some(name)
    });
    let Some(asset) = exe_asset else {
        return Err(format!("Release {tag} has no naut.exe asset.").into());
    };
    let body = v["body"].as_str().unwrap_or("");
    let sha256 = asset_digest_sha256(asset).or_else(|| extract_sha256(body));
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    let title = v["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(tag)
        .trim()
        .chars()
        .take(120)
        .collect();
    let notes = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .take(6)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(480)
        .collect();
    let url = v["html_url"]
        .as_str()
        .filter(|u| u.starts_with(&format!("https://github.com/{REPO}/releases/")))
        .unwrap_or("")
        .to_owned();
    let asset_url = asset["browser_download_url"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let size = asset["size"].as_u64().unwrap_or(0);
    Ok(Some(Info {
        current: current.into(),
        phase: "available".into(),
        version: version.clone(),
        title,
        notes,
        url,
        progress: 0,
        message: format!("Naut v{version} is available on GitHub."),
        dismissed: false,
        asset_url,
        sha256,
        size,
    }))
}

pub fn check_latest() -> Result<Option<Info>> {
    parse_release_json(&release_metadata()?)
}

fn release_metadata() -> Result<String> {
    let agent = http_agent(Duration::from_secs(12));
    let endpoint = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut response = agent
        .get(&endpoint)
        .header("User-Agent", &format!("Naut/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not reach GitHub. {e}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Could not read release info. {e}"))?;
    Ok(body)
}

pub fn download_and_replace(info: &Info, on_progress: impl Fn(u8)) -> Result<PathBuf> {
    let current = std::env::current_exe()?;
    replace_at(info, &current, on_progress)
}

fn replace_at(info: &Info, current: &Path, on_progress: impl Fn(u8)) -> Result<PathBuf> {
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    if !info.asset_url.starts_with(&prefix) {
        return Err("Untrusted update download URL.".into());
    }
    let expected_hash = info
        .sha256
        .as_deref()
        .ok_or("GitHub did not provide a SHA-256 checksum for naut.exe.")?;
    let parent = current.parent().ok_or("Missing application directory")?;
    let staged_file = tempfile::Builder::new()
        .prefix(".naut-update-")
        .suffix(".new")
        .tempfile_in(parent)
        .map_err(|e| format!("Cannot stage the update next to Naut. {e}"))?;
    let (mut file, staged) = staged_file.into_parts();

    let agent = http_agent(Duration::from_secs(180));
    let mut response = agent
        .get(&info.asset_url)
        .header("User-Agent", &format!("Naut/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Download failed. {e}"))?;
    let expected_len = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(info.size);

    let mut reader = response.body_mut().as_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut header = [0u8; 2];
    let mut last_pct = 0u8;
    let result: Result<()> = (|| {
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if downloaded < 2 {
                let start = downloaded as usize;
                let count = n.min(2 - start);
                header[start..start + count].copy_from_slice(&buf[..count]);
            }
            downloaded += n as u64;
            if downloaded > MAX_BINARY_BYTES {
                return Err("Update binary exceeds maximum allowed size.".into());
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            if expected_len > 0 {
                let pct = ((downloaded.saturating_mul(100)) / expected_len).min(99) as u8;
                if pct >= last_pct.saturating_add(2) || (pct == 99 && last_pct != 99) {
                    last_pct = pct;
                    on_progress(pct);
                }
            }
        }
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(e) = result {
        let _ = fs::remove_file(&staged);
        return Err(e);
    }
    if downloaded < MIN_BINARY_BYTES || &header != b"MZ" {
        let _ = fs::remove_file(&staged);
        return Err("Downloaded file is not a valid Windows executable.".into());
    }
    if (info.size != 0 && downloaded != info.size)
        || (expected_len != 0 && downloaded != expected_len)
    {
        return Err("Update download was incomplete. Please retry.".into());
    }
    {
        let actual: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != expected_hash {
            let _ = fs::remove_file(&staged);
            return Err("Update SHA-256 verification failed. Aborted for safety.".into());
        }
    }
    install_staged(staged, current, &info.version)?;
    on_progress(100);
    Ok(current.to_owned())
}

// A valid checksum can still point at a mislabelled build. Read the version
// resource without launching the download or loading it as a DLL.
fn binary_version(path: &Path) -> Result<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::core::{PCWSTR, w};
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let file = PCWSTR(name.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 || size > 4 * 1024 * 1024 {
            return Err("Update has no usable Windows version information.".into());
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(file, None, size, data.as_mut_ptr().cast())?;
        let mut root = std::ptr::null_mut();
        let mut len = 0;
        // The root points into data and remains valid until the buffer is dropped.
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut root, &mut len).as_bool()
            || root.is_null()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return Err("Could not read the Windows update version.".into());
        }
        let info = root.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != 0xfeef04bd {
            return Err("Invalid Windows version information.".into());
        }
        Ok(format!(
            "{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 0xffff,
            info.dwFileVersionLS >> 16
        ))
    }
}

pub(crate) fn install_staged(
    staged: tempfile::TempPath,
    current: &Path,
    version: &str,
) -> Result<()> {
    let installed = binary_version(&staged)?;
    if parse_semver(&installed) != parse_semver(version) {
        return Err(format!(
            "Release v{version} contains Naut v{installed}. Your current version was kept."
        )
        .into());
    }
    let backup = sidecar(current, ".old");
    // Windows self-replacement: keep a backup until the next launch.
    let _ = fs::remove_file(&backup);
    let actual_backup = if fs::rename(&current, &backup).is_ok() {
        backup
    } else {
        let fallback = sidecar(&current, &format!(".old.{}", std::process::id()));
        let _ = fs::remove_file(&fallback);
        fs::rename(&current, &fallback)
            .map_err(|e| format!("Could not replace running executable. {e}"))?;
        fallback
    };
    if let Err(e) = fs::rename(&staged, &current) {
        let _ = fs::rename(&actual_backup, &current);
        let _ = fs::remove_file(&staged);
        return Err(format!("Could not finalize update. {e}").into());
    }
    Ok(())
}

pub fn relaunch(exe: &Path, token: Option<&str>) -> Result<()> {
    let mut cmd = Command::new(exe);
    cmd.arg(format!("--wait-pid={}", std::process::id()));
    if let Some(token) = token {
        cmd.arg(format!("--resume-naut={token}"));
    }
    for arg in std::env::args_os().skip(1) {
        if let Some(s) = arg.to_str()
            && (s.starts_with("--data-dir=") || s == "--classic-controls")
        {
            cmd.arg(s);
        }
    }
    cmd.spawn()
        .map_err(|e| format!("Updated, but could not relaunch Naut. {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_and_sha256_parsing() {
        assert!(is_newer("0.2.3", "v0.2.4"));
        assert!(is_newer("0.2.3", "0.3.0"));
        assert!(is_newer("0.2.3", "1.0.0"));
        assert!(!is_newer("0.2.3", "v0.2.3"));
        assert!(!is_newer("0.2.3", "v0.2.2"));
        let notes = "**SHA-256 (`naut.exe`)**\n```\nC972239629A90425A581703B8D2B94DCB665509443A04DB6440BFDBFDB40644E\n```";
        assert_eq!(
            extract_sha256(notes).as_deref(),
            Some("c972239629a90425a581703b8d2b94dcb665509443a04db6440bfdbfdb40644e")
        );
        // Prefer naut.exe hash even if a zip hash is listed first
        let multi = "- `Naut-v9.9.9.zip` — `1111111111111111111111111111111111111111111111111111111111111111`\n- `naut.exe` — `2222222222222222222222222222222222222222222222222222222222222222`";
        assert_eq!(
            extract_sha256(multi).as_deref(),
            Some("2222222222222222222222222222222222222222222222222222222222222222")
        );
    }

    #[test]
    fn release_json_accepts_only_newer_repo_exe() {
        let payload = serde_json::json!({
            "tag_name": "v9.9.9",
            "name": "Naut 9.9.9",
            "body": "Fixes\n`aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa`",
            "html_url": "https://github.com/0endd/Naut/releases/tag/v9.9.9",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": "naut.exe",
                "size": 1000000,
                "digest": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "browser_download_url": "https://github.com/0endd/Naut/releases/download/v9.9.9/naut.exe"
            }]
        })
        .to_string();
        let info = parse_release_json(&payload).unwrap().unwrap();
        assert_eq!(info.version, "9.9.9");
        // Asset digest from GitHub API takes priority over body hash
        assert_eq!(info.sha256.as_deref(), Some("b".repeat(64).as_str()));

        // Fallback to body hash when digest field is absent
        let no_digest = payload.replace(
            r#""digest":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","#,
            "",
        );
        let info2 = parse_release_json(&no_digest).unwrap().unwrap();
        assert_eq!(info2.sha256.as_deref(), Some("a".repeat(64).as_str()));

        // Reject untrusted asset domain
        let bad = payload.replace(
            "https://github.com/0endd/Naut/releases/download/",
            "https://evil.invalid/",
        );
        assert!(parse_release_json(&bad).is_err());
    }

    #[test]
    fn versionless_download_keeps_current_exe() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("naut.exe");
        fs::write(&exe, b"original")?;
        let staged = tempfile::NamedTempFile::new_in(dir.path())?.into_temp_path();
        fs::write(&staged, b"MZ")?;
        assert!(install_staged(staged, &exe, CURRENT_VERSION).is_err());
        assert_eq!(fs::read(&exe)?, b"original");
        assert!(!sidecar(&exe, ".old").exists());
        Ok(())
    }

    #[test]
    #[ignore = "download a verified release to a temporary directory without executing it"]
    fn live_update_from_025() -> Result<()> {
        let raw = release_metadata()?;
        let release = parse_for_version(&raw, "0.2.5")?.ok_or("Expected a newer release")?;
        eprintln!(
            "GitHub detected {} -> {} with {} bytes",
            release.current, release.version, release.size
        );
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("naut.exe");
        fs::write(&exe, b"old executable")?;
        let path = match replace_at(&release, &exe, |_| {}) {
            Ok(path) => path,
            Err(e) if e.to_string().contains("contains Naut v") => {
                eprintln!("Verified download rejected. {e}");
                assert_eq!(fs::read(&exe)?, b"old executable");
                assert!(!sidecar(&exe, ".old").exists());
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        assert_eq!(fs::read(sidecar(&exe, ".old"))?, b"old executable");
        let actual: String = Sha256::digest(fs::read(path)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        eprintln!("Replaced isolated file, SHA-256 {actual}");
        assert_eq!(Some(actual), release.sha256);
        Ok(())
    }
}
