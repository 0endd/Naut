use crate::Result;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub const FILE: &str = "interface-sound.wav";
const MAX_BYTES: u64 = 1_000_000;

pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "The sound is too large.",
        ));
    }
    Ok(data)
}

pub fn install(source: &Path, destination: &Path) -> Result<()> {
    let bytes = read(source)?;
    let wav = pcm_wave(&bytes).ok_or("Choose a PCM WAV sound up to five seconds long.")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(destination.parent().ok_or("Missing profile directory")?)?;
    temp.write_all(&wav)?;
    temp.persist(destination)?;
    Ok(())
}

fn pcm_wave(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let end = 8usize.checked_add(u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize)?;
    let mut chunks = bytes.get(12..end)?;
    let (mut format, mut samples) = (None, None);
    while chunks.len() >= 8 {
        let size = u32::from_le_bytes(chunks[4..8].try_into().ok()?) as usize;
        let end = 8usize.checked_add(size)?;
        let data = chunks.get(8..end)?;
        match &chunks[..4] {
            b"fmt " if format.is_none() => format = Some(data.get(..16)?),
            b"data" if samples.is_none() => samples = Some(data),
            _ => {}
        }
        chunks = chunks.get(end.checked_add(size % 2)?..)?;
    }
    let format = format?;
    let samples = samples?;
    let u16_at = |i: usize| u16::from_le_bytes([format[i], format[i + 1]]);
    let channels = u16_at(2);
    let rate = u32::from_le_bytes(format[4..8].try_into().ok()?);
    let bits = u16_at(14);
    if u16_at(0) != 1
        || !matches!(channels, 1 | 2)
        || !matches!(bits, 8 | 16)
        || !(8000..=48000).contains(&rate)
    {
        return None;
    }
    let frame = (channels * bits / 8) as usize;
    if u16_at(12) as usize != frame
        || samples.is_empty()
        || samples.len() % frame != 0
        || samples.len() / frame > rate as usize * 5
        || u32::from_le_bytes(format[8..12].try_into().ok()?) != rate * frame as u32
    {
        return None;
    }
    let padding = samples.len() % 2;
    let mut out = Vec::with_capacity(44 + samples.len() + padding);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + samples.len() + padding) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(format);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    out.extend_from_slice(samples);
    if padding != 0 {
        out.push(0);
    }
    Some(out)
}
