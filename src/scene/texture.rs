use super::{Entry, number};
use image::{
    ImageEncoder, ImageFormat, ImageReader, Limits, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom, Write},
};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Format {
    Jpeg,
    Png,
    Rgba,
    Bc3,
}
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Texture {
    start: u64,
    bytes: usize,
    unpacked: Option<usize>,
    format: Format,
    stored: [u32; 2],
    pub dimensions: [u32; 2],
}

fn pixels([w, h]: [u32; 2]) -> Option<usize> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 34_000_000 {
        return None;
    }
    Some((w * h) as usize)
}

impl Texture {
    pub fn read(reader: &mut (impl Read + Seek), entry: Entry) -> Option<Self> {
        if entry.size < 87 {
            return None;
        }
        reader.seek(SeekFrom::Start(entry.start)).ok()?;
        let mut tag = [0; 55];
        reader.read_exact(&mut tag).ok()?;
        if &tag[..18] != b"TEXV0005\0TEXI0001\0" || number(reader)? != 1 {
            return None;
        }
        let field = |offset: usize| u32::from_le_bytes(tag[offset..offset + 4].try_into().unwrap());
        // Animation atlases have several frames in a single image.
        if field(22) & 4 != 0 {
            return None;
        }
        let dimensions = [field(34), field(38)];
        pixels(dimensions)?;
        let format = match (number(reader)?, field(18)) {
            (2, _) => Format::Jpeg,
            (13, _) => Format::Png,
            (u32::MAX, 4) => Format::Bc3,
            (u32::MAX, 0) => Format::Rgba,
            _ => return None,
        };
        match &tag[46..] {
            b"TEXB0003\0" => (),
            b"TEXB0004\0" if number(reader)? == 0 => (),
            _ => return None,
        }
        // Only the first mip is the original image.
        if !(1..=32).contains(&number(reader)?) {
            return None;
        }
        let stored = [number(reader)?, number(reader)?];
        let n = pixels(stored)?;
        let compressed = number(reader)?;
        let expanded = number(reader)? as usize;
        let bytes = number(reader)? as usize;
        let start = reader.stream_position().ok()?;
        if bytes == 0
            || bytes > 32 * 1024 * 1024
            || start.checked_add(bytes as u64)? > entry.start + entry.size
        {
            return None;
        }
        let unpacked = match compressed {
            0 => None,
            1 if expanded != 0 && expanded <= 40 * 1024 * 1024 => Some(expanded),
            _ => return None,
        };
        let size = unpacked.unwrap_or(bytes);
        if dimensions[0] > stored[0] || dimensions[1] > stored[1] {
            return None;
        }
        match format {
            Format::Bc3 if stored[0] % 4 == 0 && stored[1] % 4 == 0 && size == n => (),
            Format::Rgba if size == n * 4 => (),
            Format::Png | Format::Jpeg if stored == dimensions => (),
            _ => return None,
        }
        Some(Self {
            start,
            bytes,
            unpacked,
            format,
            stored,
            dimensions,
        })
    }

    pub fn can_overlay(&self) -> bool {
        self.format != Format::Jpeg
    }

    fn data(&self, f: &mut File) -> Option<Vec<u8>> {
        f.seek(SeekFrom::Start(self.start)).ok()?;
        let mut bytes = vec![0; self.bytes];
        f.read_exact(&mut bytes).ok()?;
        if let Some(n) = self.unpacked {
            let mut buf = vec![0; n];
            if lz4_flex::block::decompress_into(&bytes, &mut buf).ok()? != n {
                return None;
            }
            bytes = buf;
        }
        if let Some((format, _)) = self.encoded() {
            if image::guess_format(&bytes).ok()? != format {
                return None;
            }
            let shape = ImageReader::with_format(Cursor::new(&bytes), format)
                .into_dimensions()
                .ok()?;
            if [shape.0, shape.1] != self.dimensions {
                return None;
            }
        }
        Some(bytes)
    }
    fn encoded(&self) -> Option<(ImageFormat, &'static str)> {
        match self.format {
            Format::Jpeg => Some((ImageFormat::Jpeg, "image/jpeg")),
            Format::Png => Some((ImageFormat::Png, "image/png")),
            _ => None,
        }
    }
    // Without compositing, only four decoded scanlines need to be live at once.
    fn bc3_png(&self, data: &[u8]) -> Option<Vec<u8>> {
        let [w, h] = self.dimensions;
        let pitch = self.stored[0] as usize * 4;
        let mut output = Vec::new();
        {
            let mut png = png::Encoder::new(&mut output, w, h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.set_compression(png::Compression::Fast);
            png.set_filter(png::Filter::Sub);
            let mut writer = png.write_header().ok()?;
            let mut stream = writer.stream_writer_with_size(64 * 1024).ok()?;
            let mut rows = vec![0; pitch * 4];
            for (y, strip) in data
                .chunks_exact(pitch)
                .take((h as usize).div_ceil(4))
                .enumerate()
            {
                for (x, block) in strip.as_chunks::<16>().0.iter().enumerate() {
                    bcdec_rs::bc3(block, &mut rows[16 * x..], pitch);
                }
                for row in rows.chunks_exact(pitch).take(h as usize - 4 * y) {
                    stream.write_all(&row[..w as usize * 4]).ok()?;
                }
            }
            stream.finish().ok()?;
            writer.finish().ok()?;
        }
        Some(output)
    }
    fn decode(&self, bytes: Vec<u8>) -> Option<RgbaImage> {
        let [w, h] = self.dimensions;
        if let Some((format, _)) = self.encoded() {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            let mut limits = Limits::default();
            limits.max_image_width = Some(w);
            limits.max_image_height = Some(h);
            limits.max_alloc = Some(106 * 1024 * 1024);
            reader.limits(limits);
            return Some(reader.decode().ok()?.into_rgba8());
        }
        let [sw, sh] = self.stored;
        let mut data = if self.format == Format::Bc3 {
            // Each BC3 block describes 4 x 4 pixels. Pass the row pitch so
            // blocks land directly in the final surface, including padding.
            let pitch = sw as usize * 4;
            let mut data = vec![0; pitch * sh as usize];
            for (i, block) in bytes.as_chunks::<16>().0.iter().enumerate() {
                let x = i % (sw as usize / 4);
                let y = i / (sw as usize / 4);
                bcdec_rs::bc3(block, &mut data[4 * y * pitch + 16 * x..], pitch);
            }
            data
        } else {
            bytes
        };
        // Many 2160p textures are stored as 2176 rows. Remove padding, never scale.
        if w != sw {
            for row in 1..h as usize {
                let src = row * sw as usize * 4;
                data.copy_within(src..src + w as usize * 4, row * w as usize * 4);
            }
        }
        data.truncate((w * h * 4) as usize);
        RgbaImage::from_raw(w, h, data)
    }
}

#[test]
fn strips_match_padded_bc3() {
    let tex = Texture {
        format: Format::Bc3,
        dimensions: [7, 5],
        stored: [8, 8],
        bytes: 64,
        unpacked: None,
        start: 0,
    };
    let data = (0u8..64).collect::<Vec<_>>();
    let reference = tex.decode(data.clone()).unwrap();
    let png = tex.bc3_png(&data).unwrap();
    assert_eq!(
        image::load_from_memory(&png).unwrap().into_rgba8(),
        reference
    );
}

pub(super) fn render(
    f: &mut File,
    base: &Texture,
    overlays: &[(Texture, i64, i64)],
) -> Option<(&'static str, Vec<u8>)> {
    if overlays.is_empty()
        && let Some((_, mime)) = base.encoded()
    {
        return Some((mime, base.data(f)?));
    }
    // Limit concurrent large decodes when the user quickly changes tabs.
    static DECODE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = DECODE.lock().ok()?;
    let bytes = base.data(f)?;
    if overlays.is_empty() && base.format == Format::Bc3 {
        return Some(("image/png", base.bc3_png(&bytes)?));
    }
    let mut img = base.decode(bytes)?;
    for (layer, x, y) in overlays {
        if let Some(rgba) = layer.data(f).and_then(|b| layer.decode(b)) {
            image::imageops::overlay(&mut img, &rgba, *x, *y);
        }
    }
    let mut output = Vec::new();
    PngEncoder::new_with_quality(&mut output, CompressionType::Fast, FilterType::Sub)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(("image/png", output))
}
