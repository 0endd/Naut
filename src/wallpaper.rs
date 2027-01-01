use crate::Result;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use std::{fs, io::BufWriter, path::Path};
use tempfile::NamedTempFile;

pub const NAME: &str = "wallpaper.jpg";

// Keep the original path and metadata out of the stored image. Decode only
// on selection, never on the UI thread or when opening additional tabs.
pub fn prepare(source: &Path, data: &Path) -> Result<NamedTempFile> {
    let file = fs::File::open(source)?;
    if file.metadata()?.len() > 32 * 1024 * 1024 {
        return Err("Choose a picture smaller than 32 MB.".into());
    }
    let mut reader = ImageReader::new(std::io::BufReader::new(file)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 50_000_000 || decoder.total_bytes() > 224 * 1024 * 1024 {
        return Err("Choose a smaller image (up to 50 megapixels).".into());
    }
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    if image.width() > 3840 || image.height() > 3840 || u64::from(w) * u64::from(h) > 9_000_000 {
        let (width, height) = if image.width() >= image.height() {
            (3840, 2304)
        } else {
            (2304, 3840)
        };
        image = image.thumbnail(width, height);
    }
    let mut tmp = NamedTempFile::new_in(data)?;
    {
        use std::io::Write;
        let mut writer = BufWriter::new(&mut tmp);
        JpegEncoder::new_with_quality(&mut writer, 91).encode_image(&image.into_rgb8())?;
        writer.flush()?;
    }
    Ok(tmp)
}

// Only the controls view has this handler. Never resolve a request path on disk.
pub fn response(
    path: &Path,
    request_path: &str,
) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let contents = (request_path == "/picture")
        .then(|| fs::read(path).ok())
        .flatten();
    wry::http::Response::builder()
        .status(if contents.is_some() { 200 } else { 404 })
        .header("Content-Type", "image/jpeg")
        // Only the isolated about:blank controls view registers this protocol.
        .header("Access-Control-Allow-Origin", "null")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(contents.unwrap_or_default().into())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_copy_survives_removal_of_source() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("source.png");
        let output = root.path().join(NAME);
        image::RgbImage::new(4096, 128).save(&file)?;
        prepare(&file, root.path())?.persist(&output)?;
        fs::remove_file(&file)?;
        assert_eq!(image::image_dimensions(&output)?.0, 3840);
        assert_eq!(response(&output, "/picture").status(), 200);
        assert_eq!(response(&output, "/anything-else").status(), 404);
        fs::write(&file, b"not a picture")?;
        assert!(prepare(&file, root.path()).is_err());
        assert!(image::open(&output).is_ok());
        Ok(())
    }
}
