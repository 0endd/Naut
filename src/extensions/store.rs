//! Fetch only Google listings and verify the developer signature before unpacking.
use super::{MAX_ARCHIVE_BYTES, Result, parse_manifest, unpack_archive};
use base64::Engine;
use prost::Message;
use ring::signature;
use sha2::{Digest, Sha256};
use std::{fs, os::windows::process::CommandExt, process::Command};

#[derive(Debug)]
pub struct Package {
    pub dir: tempfile::TempDir,
    pub id: String,
    pub notice: String,
}

pub fn listing(input: &str) -> Option<String> {
    let url = crate::privacy::web_url(input)?;
    if url.scheme() != "https"
        || url.host_str() != Some("chromewebstore.google.com")
        || url.port().is_some()
    {
        return None;
    }
    let parts = url
        .path()
        .trim_end_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    let id = match parts.as_slice() {
        ["", "detail", id] | ["", "detail", _, id] => *id,
        _ => return None,
    };
    (id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))).then(|| id.into())
}

#[derive(Message)]
struct Header {
    #[prost(message, repeated, tag = "2")]
    rsa: Vec<Proof>,
    #[prost(message, repeated, tag = "3")]
    ec: Vec<Proof>,
    #[prost(bytes, tag = "10000")]
    signed: Vec<u8>,
}
#[derive(Message)]
struct Proof {
    #[prost(bytes, tag = "1")]
    key: Vec<u8>,
    #[prost(bytes, tag = "2")]
    signature: Vec<u8>,
}
#[derive(Message)]
struct Signed {
    #[prost(bytes, tag = "1")]
    id: Vec<u8>,
}

fn verify<'a>(bytes: &'a [u8], id: &str) -> Result<(&'a [u8], String)> {
    if bytes.len() < 12 || !bytes.starts_with(b"Cr24\x03\0\0\0") {
        return Err("Expected a Chrome CRX3 package.".into());
    }
    let offset = 12 + u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
    if offset > bytes.len()
        || offset > 4 * 1024 * 1024
        || !bytes[offset..].starts_with(b"PK\x03\x04")
    {
        return Err("Invalid extension header.".into());
    }
    let h = Header::decode(&bytes[12..offset])?;
    let signed = Signed::decode(h.signed.as_slice())?;
    let actual: String = signed
        .id
        .iter()
        .flat_map(|b| [(b'a' + (b >> 4)) as char, (b'a' + (b & 15)) as char])
        .collect();
    if signed.id.len() != 16 || actual != id {
        return Err("The downloaded extension does not match this listing.".into());
    }
    let zip = &bytes[offset..];
    let msg = [
        b"CRX3 SignedData\0".as_slice(),
        &(h.signed.len() as u32).to_le_bytes(),
        &h.signed,
        zip,
    ]
    .concat();
    for (proofs, algo) in [
        (
            &h.rsa,
            &signature::RSA_PKCS1_2048_8192_SHA256 as &dyn signature::VerificationAlgorithm,
        ),
        (&h.ec, &signature::ECDSA_P256_SHA256_ASN1),
    ] {
        for proof in proofs {
            if Sha256::digest(&proof.key)[..16] != signed.id {
                continue;
            }
            let info = spki::SubjectPublicKeyInfoRef::try_from(proof.key.as_slice())
                .map_err(|_| "Invalid developer key")?;
            let key = info
                .subject_public_key
                .as_bytes()
                .ok_or("Missing developer key")?;
            if signature::UnparsedPublicKey::new(algo, key)
                .verify(&msg, &proof.signature)
                .is_ok()
            {
                return Ok((
                    zip,
                    base64::engine::general_purpose::STANDARD.encode(&proof.key),
                ));
            }
        }
    }
    Err("Could not verify the extension's developer signature.".into())
}
pub fn download(id: &str) -> Result<Package> {
    let tmp = tempfile::NamedTempFile::new()?;
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=149.0.0.0&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let curl = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or("Missing Windows directory")?,
    )
    .join(r"System32\curl.exe");
    let status = Command::new(curl)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            &MAX_ARCHIVE_BYTES.to_string(),
            "--max-time",
            "60",
            "-o",
        ])
        .arg(tmp.path())
        .arg(url)
        .status()?;
    if !status.success() || tmp.as_file().metadata()?.len() > MAX_ARCHIVE_BYTES {
        return Err("Chrome Web Store download failed or exceeded 64 MB.".into());
    }
    prepare(&fs::read(tmp.path())?, id)
}

pub(crate) fn prepare(bytes: &[u8], id: &str) -> Result<Package> {
    let (zip, key) = verify(bytes, id)?;
    let dir = tempfile::tempdir()?;
    unpack_archive(zip, dir.path())?;
    let metadata = dir.path().join("_metadata");
    if metadata.is_dir() {
        fs::remove_dir_all(metadata)?
    }
    let path = dir.path().join("manifest.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    if !m.is_object() {
        return Err("Invalid extension manifest".into());
    }
    m["key"] = key.into();
    fs::write(path, serde_json::to_vec(&m)?)?;
    let meta = parse_manifest(dir.path())?;
    let mut permissions = std::collections::BTreeSet::new();
    let mut collect = |list: &serde_json::Value| {
        if let Some(values) = list.as_array() {
            for p in values {
                permissions.insert(
                    p.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| p.to_string()),
                );
            }
        }
    };
    collect(&m["permissions"]);
    collect(&m["host_permissions"]);
    if let Some(scripts) = m["content_scripts"].as_array() {
        for script in scripts {
            collect(&script["matches"])
        }
    }
    if permissions.contains("<all_urls>") {
        permissions.retain(|v| !v.contains("://"));
    }
    let mut access = permissions.into_iter().collect::<Vec<_>>().join(", ");
    if access.is_empty() {
        access = "No required permissions listed".into()
    }
    let notice = format!(
        "{} {}\n{}\n\nRequested access\n{}\n\nExtensions can read or change data on sites they access. Install only if you trust this developer. WebView2 compatibility varies. Updates are manual.",
        meta.name, meta.version, id, access
    );
    Ok(Package {
        dir,
        id: id.into(),
        notice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_store_host() {
        let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        assert_eq!(
            listing(&format!(
                "https://chromewebstore.google.com/detail/dark-reader/{id}?hl=en"
            ))
            .as_deref(),
            Some(id)
        );
        assert!(
            listing(&format!(
                "https://chromewebstore.google.com.fake.com/detail/{id}"
            ))
            .is_none()
        );
        assert!(listing("https://chromewebstore.google.com/detail/invalid").is_none());
    }
    #[test]
    fn live_store_when_requested() -> Result<()> {
        if std::env::var_os("NAUT_TEST_STORE").is_some() {
            let pkg = download("eimadpbcbfnmbkopoojfekhnkhdbieeh")?;
            assert!(pkg.notice.contains("Dark Reader"));
        }
        Ok(())
    }
    #[test]
    fn signed_fixture() -> Result<()> {
        let Some(file) = std::env::var_os("NAUT_TEST_CRX") else {
            return Ok(());
        };
        let mut bytes = fs::read(file)?;
        let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        assert!(prepare(&bytes, id)?.notice.contains("Dark Reader"));
        *bytes.last_mut().unwrap() ^= 1;
        assert!(verify(&bytes, id).is_err());
        Ok(())
    }
}
