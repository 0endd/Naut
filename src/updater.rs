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

pub fn extract_sha256(body: &str) -> Option<String> {
    for token in body.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
        }
    }
    None
}

fn sidecar(exe: &Path, ext: &str) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(ext);
    PathBuf::from(os)
}

/// Wait for an exiting previous Naut instance (when relaunched after an update) and clean up `.old` / `.new` files.
pub fn handle_startup_args() {
    if let Some(pid) = std::env::args_os().find_map(|a| {
        a.to_str()?
            .strip_prefix("--wait-pid=")?
            .parse::<u32>()
            .ok()
    }) && pid != 0
        && pid != std::process::id()
    {
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(handle, 5000);
                let _ = CloseHandle(handle);
            }
        }
    }
    cleanup_old();
}

pub fn cleanup_old() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = fs::remove_file(sidecar(&exe, ".old"));
    // Every launch runs this, including links handed to an open window. That
    // window may be writing `.new` right now, so only remove abandoned files.
    let staged = sidecar(&exe, ".new");
    if is_abandoned(&staged, Duration::from_secs(3600)) {
        let _ = fs::remove_file(staged);
    }
}

fn is_abandoned(path: &Path, max_age: Duration) -> bool {
    path.metadata()
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= max_age))
}

fn parse_release_json(raw: &str) -> Result<Option<Info>> {
    let v: serde_json::Value = serde_json::from_str(raw)?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if tag.is_empty() || !is_newer(CURRENT_VERSION, tag) {
        return Ok(None);
    }
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    let assets = v["assets"].as_array().ok_or("Release has no assets.")?;
    let exe_asset = assets.iter().find(|a| {
        let name = a["name"].as_str().unwrap_or("");
        let url = a["browser_download_url"].as_str().unwrap_or("");
        name.eq_ignore_ascii_case("naut.exe") && url.starts_with(&prefix)
    });
    let Some(asset) = exe_asset else {
        return Ok(None);
    };
    let body = v["body"].as_str().unwrap_or("");
    // GitHub's own digest belongs to this exact asset. The notes may list
    // checksums for several files.
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .and_then(extract_sha256)
        .or_else(|| extract_sha256(body));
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
        current: CURRENT_VERSION.into(),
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
    let agent = crate::http::agent(Duration::from_secs(12));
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
    parse_release_json(&body)
}

pub fn download_and_replace(info: &Info, on_progress: impl Fn(u8)) -> Result<PathBuf> {
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    if !info.asset_url.starts_with(&prefix) {
        return Err("Untrusted update download URL.".into());
    }
    let Some(expected_hash) = &info.sha256 else {
        return Err(
            "This release has no SHA-256 checksum, so it cannot be verified. Download it from GitHub instead."
                .into(),
        );
    };
    let current = std::env::current_exe()?;
    let staged = sidecar(&current, ".new");
    let backup = sidecar(&current, ".old");
    let _ = fs::remove_file(&staged);

    let agent = crate::http::agent(Duration::from_secs(180));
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

    let mut file = fs::File::create(&staged)
        .map_err(|_| "Cannot write update next to naut.exe. Move Naut to a writable folder.")?;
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
            if downloaded == 0 && n >= 2 {
                header.copy_from_slice(&buf[..2]);
            }
            downloaded += n as u64;
            if downloaded > MAX_BINARY_BYTES {
                return Err("Update binary exceeds maximum allowed size.".into());
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            if expected_len > 0 {
                let pct = ((downloaded.saturating_mul(100)) / expected_len).min(99) as u8;
                if pct >= last_pct.saturating_add(2) || pct == 99 {
                    last_pct = pct;
                    on_progress(pct);
                }
            }
        }
        file.flush()?;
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
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != *expected_hash {
        let _ = fs::remove_file(&staged);
        return Err("Update SHA-256 verification failed. Aborted for safety.".into());
    }
    on_progress(100);

    // Atomic Windows self-replacement: rename running exe -> .old, rename .new -> exe.
    let _ = fs::remove_file(&backup);
    fs::rename(&current, &backup)
        .map_err(|e| format!("Could not replace running executable. {e}"))?;
    if let Err(e) = fs::rename(&staged, &current) {
        let _ = fs::rename(&backup, &current);
        let _ = fs::remove_file(&staged);
        return Err(format!("Could not finalize update. {e}").into());
    }
    Ok(current)
}

pub fn relaunch(exe: &Path) -> Result<()> {
    Command::new(exe)
        .arg(format!("--wait-pid={}", std::process::id()))
        // Reopen the same profile, not the default one.
        .args(std::env::args_os().filter(|a| a.to_string_lossy().starts_with("--data-dir=")))
        .spawn()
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
                "browser_download_url": "https://github.com/0endd/Naut/releases/download/v9.9.9/naut.exe"
            }]
        })
        .to_string();
        let info = parse_release_json(&payload).unwrap().unwrap();
        assert_eq!(info.version, "9.9.9");
        assert_eq!(info.sha256.as_deref(), Some("a".repeat(64).as_str()));

        // Reject untrusted asset domain
        let bad = payload.replace("https://github.com/0endd/Naut/releases/download/", "https://evil.invalid/");
        assert!(parse_release_json(&bad).unwrap().is_none());

        // The asset's own digest wins over a checksum in the notes.
        let digest = payload.replace(
            "\"size\":1000000",
            &format!("\"size\":1000000,\"digest\":\"sha256:{}\"", "b".repeat(64)),
        );
        assert_ne!(digest, payload);
        let info = parse_release_json(&digest).unwrap().unwrap();
        assert_eq!(info.sha256.as_deref(), Some("b".repeat(64).as_str()));
    }

    #[test]
    fn unverifiable_release_is_refused_before_downloading() {
        let info = Info {
            asset_url: format!("https://github.com/{REPO}/releases/download/v9.9.9/naut.exe"),
            sha256: None,
            ..Info::idle()
        };
        let error = download_and_replace(&info, |_| panic!("must not download")).unwrap_err();
        assert!(error.to_string().contains("SHA-256"));
    }

    #[test]
    fn cleanup_keeps_a_download_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("naut.exe.new");
        assert!(!is_abandoned(&staged, Duration::ZERO));
        fs::write(&staged, b"MZ").unwrap();
        assert!(!is_abandoned(&staged, Duration::from_secs(3600)));
    }
}
