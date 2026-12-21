//! Image recognition and pixel operations for textures, SVG caches and covers.
use crate::library::path;
use ffi::{Area, Kind, Size};
use std::fs::File;
use std::io::{self, BufReader, Read, Write};

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "images")]
mod native {
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Kind {
        #[cxx_name = "UNKNOWN"]
        Unknown,
        #[cxx_name = "BMP"]
        Bmp,
        #[cxx_name = "GIF"]
        Gif,
        #[cxx_name = "ICON"]
        Icon,
        #[cxx_name = "PNG"]
        Png,
        #[cxx_name = "JPEG"]
        Jpeg,
        #[cxx_name = "SVG"]
        Svg,
        #[cxx_name = "WEBP"]
        Webp,
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        fn identify(filename: &[u8]) -> Kind;
    }
}

pub mod ffi {
    pub use super::native::Kind;

    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub struct Size {
        pub width: u32,
        pub height: u32,
    }

    #[derive(Debug, Copy, Clone)]
    pub struct Area {
        pub x: u32,
        pub y: u32,
        pub width: u32,
        pub height: u32,
    }
}

pub fn identify(filename: &[u8]) -> Kind {
    crate::library::native_path(filename)
        .ok()
        .filter(|path| path.is_file())
        .and_then(|path| File::open(path).and_then(detect).ok())
        .unwrap_or(Kind::Unknown)
}

const HEADER: usize = 12;

/// Leave the signature in the buffer for the raster decoder. Other
/// formats, including SVGs with external references, use their path.
pub(crate) fn probe<R: Read + io::Seek>(reader: &mut BufReader<R>) -> io::Result<Kind> {
    let kind = detect(&mut *reader)?;
    if matches!(kind, Kind::Png | Kind::Jpeg | Kind::Webp) {
        reader.seek_relative(-(HEADER as i64))?;
    }
    Ok(kind)
}

fn detect(mut file: impl Read) -> io::Result<Kind> {
    let mut head = [0; HEADER];
    file.read_exact(&mut head)?;
    if head.starts_with(&[0xff, 0xd8]) {
        return Ok(Kind::Jpeg);
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(Kind::Png);
    }
    if head.starts_with(b"RIFF") && &head[8..] == b"WEBP" {
        return Ok(Kind::Webp);
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return Ok(Kind::Gif);
    }
    if head.starts_with(&[0, 0, 1, 0]) {
        return Ok(Kind::Icon);
    }
    if head.starts_with(b"BM") {
        return Ok(Kind::Bmp);
    }

    scan_svg(head, file)
}

fn scan_svg(head: [u8; HEADER], mut file: impl Read) -> io::Result<Kind> {
    let mut buffer = [0; 8192];
    buffer[..HEADER].copy_from_slice(&head);
    // SVG may start after comments or a doctype. Carry the last three
    // bytes across reads instead of storing an entire unbounded text line.
    let mut len = HEADER;
    loop {
        if buffer[..len].windows(4).any(|s| s == b"<svg") {
            return Ok(Kind::Svg);
        }
        buffer.copy_within(len - 3..len, 0);
        len = loop {
            match file.read(&mut buffer[3..]) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) => return Ok(Kind::Unknown),
                read => break read? + 3,
            }
        };
    }
}

pub fn mime(kind: Kind) -> &'static str {
    match kind {
        Kind::Bmp => "image/bmp",
        Kind::Gif => "image/gif",
        Kind::Icon => "image/x-icon",
        Kind::Png => "image/png",
        Kind::Jpeg => "image/jpg",
        Kind::Svg => "image/svg+xml",
        Kind::Webp => "image/webp",
        _ => "application/octet-stream",
    }
}

pub(crate) const MAX_DIMENSION: u32 = 16384;

fn checked_size(width: u32, height: u32) -> io::Result<Size> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid image dimensions: {width}x{height}"),
        ));
    }
    Ok(Size { width, height })
}

pub fn svg_size(width: f64, height: f64, factor: f32, round: bool) -> io::Result<Size> {
    let scale = |v: f64| {
        if round {
            (v * f64::from(factor) + 0.5) as u32
        } else {
            (v as f32 * factor) as u32
        }
    };
    checked_size(scale(width), scale(height))
}

pub struct Png {
    reader: png::Reader<BufReader<File>>,
    size: Size,
}

pub fn open_png(filename: &[u8]) -> io::Result<Box<Png>> {
    let path = path(filename)?;
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    read_png(BufReader::new(File::open(path)?))
}

pub(crate) fn read_png(file: BufReader<File>) -> io::Result<Box<Png>> {
    let mut decoder = png::Decoder::new(file);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let reader = decoder.read_info()?;
    let size = checked_size(reader.info().width, reader.info().height)?;
    Ok(Box::new(Png { reader, size }))
}

impl Png {
    pub fn size(&self) -> Size {
        self.size
    }

    /// Decode directly into the upload buffer. Widen grayscale and RGB
    /// backwards so that unread source pixels remain intact.
    pub fn decode(&mut self, pixels: &mut [u8]) -> io::Result<()> {
        let count = self.size.width as usize * self.size.height as usize;
        if pixels.len() != count * 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Wrong PNG buffer size",
            ));
        }
        let info = self.reader.next_frame(pixels)?;
        if info.width != self.size.width
            || info.height != self.size.height
            || info.bit_depth != png::BitDepth::Eight
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid PNG frame layout",
            ));
        }
        use png::ColorType;
        match info.color_type {
            ColorType::Rgba => (),
            ColorType::Rgb => {
                for i in (0..count).rev() {
                    pixels.copy_within(i * 3..i * 3 + 3, i * 4);
                    pixels[i * 4 + 3] = 255;
                }
            }
            ColorType::Grayscale | ColorType::GrayscaleAlpha => {
                let n = info.color_type.samples();
                for i in (0..count).rev() {
                    let gray = pixels[i * n];
                    let alpha = if n == 2 { pixels[i * n + 1] } else { 255 };
                    pixels[4 * i..4 * i + 4].copy_from_slice(&[gray, gray, gray, alpha]);
                }
            }
            ColorType::Indexed => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Unexpanded palette",
                ));
            }
        }
        Ok(())
    }
}

pub fn rgba_from_bgra(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

pub fn crop(pixels: &mut [u8], source: Size, area: Area, channels: u8) -> bool {
    if !matches!(channels, 3 | 4)
        || area.x > source.width
        || area.width > source.width - area.x
        || area.y > source.height
        || area.height > source.height - area.y
        || source.width > MAX_DIMENSION
        || source.height > MAX_DIMENSION
    {
        return false;
    }
    let stride = source.width as usize * usize::from(channels);
    if pixels.len() < stride * source.height as usize {
        return false;
    }
    let len = area.width as usize * usize::from(channels);
    let offset = area.y as usize * stride + area.x as usize * usize::from(channels);
    for row in 0..area.height as usize {
        let src = offset + row * stride;
        pixels.copy_within(src..src + len, row * len);
    }
    true
}

impl Size {
    // RGB screenshots and JPEG uploads use the default four-byte GL alignment.
    pub(crate) fn rgb_stride(self) -> usize {
        (self.width as usize * 3 + 3) & !3
    }

    fn validate(self, pixels: &[u8], stride: usize) -> io::Result<()> {
        if pixels.len() != stride * self.height as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Wrong pixel buffer size",
            ));
        }
        Ok(())
    }

    fn encoder<W: Write>(self, output: W, color: png::ColorType) -> io::Result<png::Writer<W>> {
        let mut encoder = png::Encoder::new(output, self.width, self.height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        // Both the original GL screenshots and linear premultiplied cache carry gAMA 1.0.
        encoder.set_source_gamma(png::ScaledFloat::from_scaled(100_000));
        Ok(encoder.write_header()?)
    }
}

/// Keep the dimensions and aligned readback buffer together. OpenGL can
/// fill the pixels, but cannot resize them or change the validated extent.
pub struct Screenshot {
    size: Size,
    pixels: Vec<u8>,
}

impl Screenshot {
    pub fn new(width: i32, height: i32) -> io::Result<Self> {
        let size = checked_size(width as u32, height as u32)?;
        let mut pixels = Vec::new();
        crate::textures::resize_pixels(&mut pixels, size.rgb_stride() * size.height as usize)
            .map_err(io::Error::other)?;
        Ok(Self { size, pixels })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub fn save(&self, home: &[u8]) -> io::Result<Vec<u8>> {
        save_screenshot(home, self.size, &self.pixels)
    }
}

pub fn save_screenshot(home: &[u8], size: Size, pixels: &[u8]) -> io::Result<Vec<u8>> {
    let home = path(home)?;
    checked_size(size.width, size.height)?;
    let stride = size.rgb_stride();
    size.validate(pixels, stride)?;
    let filename = crate::output::numbered(
        &home,
        |n| format!("Performous_{n}.png"),
        |out| {
            let mut png = size.encoder(out, png::ColorType::Rgb)?;
            let mut rows = png.stream_writer()?;
            for row in pixels.chunks_exact(stride).rev() {
                rows.write_all(&row[..size.width as usize * 3])?;
            }
            rows.finish()?;
            png.finish()?;
            Ok(())
        },
    )?;
    Ok(filename.into_os_string().into_encoded_bytes())
}

pub fn cache_current(source: &[u8], cache: &[u8]) -> bool {
    fn modified(name: &[u8]) -> io::Result<std::time::SystemTime> {
        let meta = path(name)?.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("Expected a regular file"));
        }
        meta.modified()
    }
    let Ok(cached) = modified(cache) else {
        return false;
    };
    modified(source).is_ok_and(|time| time <= cached)
}

pub fn save_svg_cache(filename: &[u8], size: Size, pixels: &[u8]) -> io::Result<()> {
    checked_size(size.width, size.height)?;
    size.validate(pixels, size.width as usize * 4)?;
    crate::output::replace_cache(&path(filename)?, |out| {
        let mut writer = size.encoder(out, png::ColorType::Rgba)?;
        writer.write_image_data(pixels)?;
        Ok(writer.finish()?)
    })
}

pub fn svg_cache_path(
    root: &[u8],
    relative: &[u8],
    source: &[u8],
    factor: f32,
) -> io::Result<Vec<u8>> {
    let source = path(source)?;
    let mut filename = source
        .file_name()
        .ok_or_else(|| io::Error::other("Missing SVG filename"))?
        .to_owned();
    filename.push(format!(".cache_{factor:.2}.premul.png"));
    Ok(path(root)?
        .join("misc")
        .join(path(relative)?)
        .join(filename)
        .into_os_string()
        .into_encoded_bytes())
}

#[test]
fn svg_signature_survives_an_interrupted_read_after_the_header() {
    struct Interruption(bool);
    impl Read for Interruption {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::take(&mut self.0) {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(0)
            }
        }
    }

    let input = b"         <sv"
        .as_slice()
        .chain(Interruption(true))
        .chain(b"g/>".as_slice());
    assert_eq!(detect(input).unwrap(), Kind::Svg);
}
