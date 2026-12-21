//! Image dispatch and the premultiplied PNG cache for SVG artwork.
#[cfg(any(test, feature = "native-tests", not(feature = "librsvg-rebind")))]
use super::ffi;
use super::ffi::{Format, Raster};
use crate::{
    assets,
    image::{
        self,
        ffi::{Kind, Size},
    },
    library::native_path,
    logging::{
        ffi::{Level, System},
        record,
    },
    settings,
};
use std::fs::File;
use std::io::{self, BufReader, Read};

fn label(path: &[u8]) -> String {
    let name = assets::display_path(path, &assets::locations().base.bytes);
    let bytes = name.as_ref().map_or(path, |name| &name.bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

fn log(level: Level, message: String) {
    record(System::IMAGE, level, message.as_bytes());
}

fn png(path: &[u8], open: impl FnOnce() -> io::Result<Box<image::Png>>) -> Result<Raster, String> {
    log(
        Level::Debug,
        format!("Loading PNG file, path={}", label(path)),
    );
    let failed = || "Reading PNG failed".to_owned();
    let mut image = open().map_err(|_| failed())?;
    let size = image.size();
    let mut frame = Raster::default();
    frame
        .resize(size.width, size.height)
        .map_err(|_| failed())?;
    image.decode(&mut frame.pixels).map_err(|_| failed())?;
    Ok(frame)
}

fn cache_name(source: &[u8], factor: f32) -> io::Result<Vec<u8>> {
    let locations = assets::locations();
    let parent = native_path(source)?
        .parent()
        .unwrap_or(std::path::Path::new(""));
    let relative = assets::relative_name(parent, native_path(&locations.share.bytes)?)?;
    image::svg_cache_path(
        &locations.cache.bytes,
        relative.as_os_str().as_encoded_bytes(),
        source,
        factor,
    )
}

#[derive(Default)]
struct SvgBounds {
    width: f64,
    height: f64,
    modern: bool,
    intrinsic: bool,
}

fn measure_svg(
    path: &[u8],
    bounds: &mut SvgBounds,
    factor: f32,
    view_box: impl FnOnce(&mut f64, &mut f64) -> bool,
) -> Result<Size, String> {
    if !bounds.intrinsic {
        let path = label(path);
        log(
            Level::Warning,
            format!("SVG file, path={path} has no defined size, falling back to viewbox."),
        );
        if !view_box(&mut bounds.width, &mut bounds.height) {
            log(
                Level::Error,
                format!("SVG file, path={path} has no defined size nor a viewbox."),
            );
            return Err(format!("SVG file, path={path} can't be rendered."));
        }
    }
    image::svg_size(bounds.width, bounds.height, factor, bounds.modern)
        .map_err(|error| error.to_string())
}

#[cfg(feature = "librsvg-rebind")]
fn open_document(file: &std::ffi::CStr) -> Option<librsvg_rebind::Handle> {
    use librsvg_rebind::Handle;
    if let Ok(name) = file.to_str() {
        return Handle::from_file(name).ok().flatten();
    }
    #[cfg(unix)]
    {
        use librsvg_rebind::{HandleFlags, gio};
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        // GFile accepts the original filesystem bytes and preserves the
        // parent directory for relative links from the document.
        let source = gio::File::for_path(OsStr::from_bytes(file.to_bytes()));
        Handle::from_gfile_sync(&source, HandleFlags::empty(), gio::Cancellable::NONE)
            .ok()
            .flatten()
    }
    #[cfg(not(unix))]
    None
}

#[cfg(feature = "librsvg-rebind")]
fn render_svg(path: &[u8], factor: f32, frame: &mut Raster) -> Result<(), String> {
    use librsvg_rebind::{Rectangle, prelude::*};
    let file = assets::graphics_file(path).map_err(|e| e.to_string())?;
    let document =
        open_document(&file).ok_or_else(|| format!("Unable to load {}", file.to_string_lossy()))?;
    let dimensions = document.intrinsic_size_in_pixels();
    let (width, height) = dimensions.unwrap_or_default();
    let mut bounds = SvgBounds {
        width,
        height,
        modern: true,
        intrinsic: dimensions.is_some(),
    };
    let size = measure_svg(path, &mut bounds, factor, |w, h| {
        let Some(view) = document.intrinsic_dimensions().2 else {
            return false;
        };
        *w = view.width();
        *h = view.height();
        true
    })?;
    frame.resize(size.width, size.height)?;
    frame.format = Format::Argb;
    frame
        .paint_argb(|dc| {
            dc.scale(factor.into(), factor.into());
            let viewport = Rectangle::new(0., 0., bounds.width, bounds.height);
            // Keep partially rendered artwork on a drawing error, as the
            // original render_document call did with a null error argument.
            let _ = document.render_document(dc, &viewport);
            Ok(())
        })
        .map_err(|e| e.to_string())
}

#[cfg(not(feature = "librsvg-rebind"))]
fn render_svg(path: &[u8], factor: f32, frame: &mut Raster) -> Result<(), String> {
    let file = assets::graphics_file(path).map_err(|e| e.to_string())?;
    let (mut width, mut height) = (0, 0);
    let doc = ffi::open_svg(file.as_bytes_with_nul(), &mut width, &mut height)
        .map_err(|e| e.to_string())?;
    let doc = doc
        .as_ref()
        .ok_or_else(|| format!("Unable to load {}", file.to_string_lossy()))?;
    let size =
        image::svg_size(width.into(), height.into(), factor, false).map_err(|e| e.to_string())?;
    frame.resize(size.width, size.height)?;
    frame.format = Format::Argb;
    doc.rasterize(factor, frame).map_err(|e| e.to_string())
}

fn svg(
    source: &[u8],
    cache: io::Result<Vec<u8>>,
    render: impl FnOnce(&mut Raster) -> Result<(), String>,
) -> Result<Raster, String> {
    let skipped = |error: &str| {
        log(
            Level::Debug,
            format!("Skipping SVG cache for {}: {error}", label(source)),
        )
    };
    match &cache {
        Ok(path) if image::cache_current(source, path) => match png(path, || image::open_png(path))
        {
            Ok(frame) => return Ok(frame),
            Err(error) => skipped(&error),
        },
        Err(error) => skipped(&error.to_string()),
        _ => {}
    }
    log(
        Level::Debug,
        format!("Loading SVG file, path={}.", label(source)),
    );
    let mut frame = Raster::default();
    render(&mut frame)?;
    image::rgba_from_bgra(&mut frame.pixels);
    frame.format = Format::Rgba;
    let size = Size {
        width: frame.width,
        height: frame.height,
    };
    if let Ok(path) = cache
        && !path.is_empty()
        && let Err(error) = image::save_svg_cache(&path, size, &frame.pixels)
    {
        log(
            Level::Warning,
            format!("Unable to cache {}: {error}", label(source)),
        );
    }
    Ok(frame)
}

fn encoded(path: &[u8], kind: &str, mut file: BufReader<File>) -> Result<Vec<u8>, String> {
    log(
        Level::Debug,
        format!("Loading {kind} file, path={}", label(path)),
    );
    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|_| format!("File cannot be read: {}", String::from_utf8_lossy(path)))?;
    Ok(data)
}

fn jpeg(path: &[u8], mut data: Vec<u8>) -> Result<Raster, String> {
    use libjpeg_turbo_rs::{Decoder, PixelFormat};
    let failed = || file_error("Error in libjpeg when decoding ", path);
    // jpeg_mem_src supplies an end marker at EOF. Progressive covers can
    // display the scans that arrived before an interrupted download.
    if !data.ends_with(&[0xff, 0xd9]) {
        if !data.windows(2).any(|p| p == [0xff, 0xd9]) {
            use std::io::Write;
            let _ = writeln!(io::stderr(), "Premature end of JPEG file");
        }
        data.extend([0xff, 0xd9]);
    }
    let Ok(mut decoder) = Decoder::new(&data) else {
        return failed();
    };
    let header = decoder.header();
    let (width, height) = header.dimensions();
    let format = match header.components.len() {
        1 | 3 => PixelFormat::Rgb,
        4 => PixelFormat::Cmyk,
        _ => return failed(),
    };
    let mut frame = Raster::default();
    frame.resize(width as u32, height as u32)?;
    decoder.set_output_format(format);
    decoder.set_lenient(true);
    decoder.set_block_smoothing(true);
    let row = width * format.bytes_per_pixel();
    let Ok(decoded) = decoder.decode_image_into(&mut frame.pixels[..row * height]) else {
        return failed();
    };
    if (decoded.width, decoded.height, decoded.bytes_written) != (width, height, row * height) {
        return failed();
    }
    frame.align_jpeg(row);
    Ok(frame)
}

fn file_error(prefix: &str, path: &[u8]) -> Result<Raster, String> {
    let name = assets::narrow_bytes(path).map_err(|e| e.to_string())?;
    Err(format!("{prefix}{}", String::from_utf8_lossy(&name)))
}

#[cfg(feature = "libwebp")]
fn webp(data: &[u8]) -> Result<Raster, String> {
    let (width, height) = libwebp::WebPGetInfo(data)
        .ok()
        .filter(|&(w, h)| w > 0 && h > 0)
        .ok_or("Failed Checking WEBP file")?;
    let mut frame = Raster::default();
    frame.resize(width, height)?;
    // resize bounds the dimensions before forming the signed row stride.
    libwebp::WebPDecodeRGBAInto(data, &mut frame.pixels, width * 4)
        .map_err(|_| "Failed Decoding WEBP file")?;
    Ok(frame)
}

#[cfg(not(feature = "libwebp"))]
fn webp(_: &[u8]) -> Result<Raster, String> {
    Err("Failed Checking WEBP file".into())
}

fn decode(path: &[u8]) -> Result<Raster, String> {
    let source = native_path(path).ok().filter(|file| file.is_file());
    if let Some(mut file) = source
        .and_then(|file| File::open(file).ok())
        .map(BufReader::new)
    {
        match image::probe(&mut file).unwrap_or(Kind::Unknown) {
            Kind::Png => return png(path, || image::read_png(file)),
            Kind::Webp => return webp(&encoded(path, "WEBP", file)?),
            Kind::Jpeg => return jpeg(path, encoded(path, "JPEG", file)?),
            Kind::Svg => {
                drop(file);
                let factor = settings::svg_lod();
                return svg(path, cache_name(path, factor), |frame| {
                    render_svg(path, factor, frame)
                });
            }
            _ => {}
        }
    }
    #[cfg(feature = "native-tests")]
    {
        let mut frame = Raster::default();
        if ffi::decode_other(path, &mut frame).map_err(|e| e.to_string())? {
            return Ok(frame);
        }
    }
    let reason = if source.is_some() {
        "Unknown image file format: "
    } else {
        "File not found: "
    };
    file_error(reason, path)
}

pub(super) fn load(path: &[u8]) -> Raster {
    decode(path).unwrap_or_else(|error| {
        log(
            Level::Error,
            format!("Error loading texture, exception={error}"),
        );
        Raster::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[cfg(feature = "libwebp")]
    #[test]
    fn webp_preserves_alpha_and_reports_header_and_payload_errors_separately() {
        let pixels = [
            12, 31, 254, 255, 66, 111, 32, 127, 3, 5, 6, 1, 21, 22, 23, 24,
        ];
        let encoded = libwebp::WebPEncodeLosslessRGBA(&pixels, 2, 2, 8).unwrap();
        let image = webp(&encoded).unwrap();
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(image.format, Format::Rgba);
        assert_eq!(image.pixels, pixels);
        assert_eq!(
            webp(&encoded[..8]).err().as_deref(),
            Some("Failed Checking WEBP file")
        );
        assert_eq!(
            webp(&encoded[..25]).err().as_deref(),
            Some("Failed Decoding WEBP file")
        );
    }

    #[test]
    fn jpeg_expands_grayscale_and_finishes_a_progressive_cover_missing_its_end_marker() {
        use libjpeg_turbo_rs::{PixelFormat, Subsampling, compress_progressive};
        let pixels = [120; 3 * 35];
        let mut encoded = compress_progressive(
            &pixels,
            3,
            35,
            PixelFormat::Grayscale,
            100,
            Subsampling::S444,
        )
        .unwrap();
        let image = jpeg(b"mono.jpg", encoded.clone()).unwrap();
        assert_eq!((image.width, image.height), (3, 35));
        assert_eq!(image.format, Format::Rgb);
        for row in image.pixels.chunks_exact(12) {
            assert_eq!(row[..9], [120; 9]);
            assert_eq!(row[9..], [0; 3]);
        }
        encoded.truncate(encoded.len() - 2);
        assert_eq!(
            jpeg(b"partial.jpg", encoded.clone()).unwrap().pixels,
            image.pixels
        );
        encoded.truncate(12);
        assert_eq!(
            jpeg(b"broken.jpg", encoded).err().as_deref(),
            Some("Error in libjpeg when decoding broken.jpg")
        );
    }

    #[test]
    fn four_component_jpeg_preserves_the_original_row_overlap() {
        let mut frame = Raster::default();
        frame.resize(4, 3).unwrap();
        frame
            .pixels
            .copy_from_slice(&std::array::from_fn::<_, 48, _>(|i| i as u8));
        frame.align_jpeg(16);
        assert_eq!(&frame.pixels[..12], &(0..12).collect::<Vec<_>>());
        assert_eq!(&frame.pixels[12..24], &(16..28).collect::<Vec<_>>());
        assert_eq!(&frame.pixels[24..40], &(32..48).collect::<Vec<_>>());
        assert_eq!(frame.pixels[40..], [0; 8]);
    }

    #[test]
    fn raster_decoders_receive_the_signature_even_across_short_reads() {
        for (kind, bytes) in [
            (Kind::Png, &b"\x89PNG\r\n\x1a\n123456"[..]),
            (Kind::Webp, &b"RIFF1234WEBPdata"[..]),
            (Kind::Jpeg, &b"\xff\xd8abcdefghijklmnop"[..]),
        ] {
            for capacity in [5, 8192] {
                let mut reader = io::BufReader::with_capacity(capacity, io::Cursor::new(bytes));
                assert_eq!(image::probe(&mut reader).unwrap(), kind);
                let mut encoded = Vec::new();
                io::Read::read_to_end(&mut reader, &mut encoded).unwrap();
                assert_eq!(encoded, bytes);
            }
        }
    }

    #[test]
    fn texture_errors_distinguish_unsupported_files_from_missing_images() {
        for (path, message) in [
            ("Cargo.toml", "Unknown image file format"),
            ("src", "File not found"),
            ("absent-texture-test.png", "File not found"),
        ] {
            let error = decode(path.as_bytes()).err().expect("invalid artwork");
            assert_eq!(error, format!("{message}: {path}"));
        }
    }

    #[test]
    fn texture_transfer_keeps_display_aspect_independent_of_row_padding() {
        let mut image = ffi::Storage::default();
        let frame = Raster {
            width: 1276,
            height: 720,
            aspect: 1274. / 720.,
            format: Format::Rgb,
            ..Raster::default()
        };
        let first = image.transfer(&frame, false, 1).unwrap();
        assert!(!first.reuse);
        assert_eq!((image.width, image.height), (1276, 720));
        assert_eq!(
            (image.area.width, image.area.height),
            (1., 1. / frame.aspect)
        );
        let next = image.transfer(&frame, false, 1).unwrap();
        assert!(next.reuse && !next.configure);
        let invalid = Raster {
            format: Format { repr: 99 },
            ..Raster::default()
        };
        assert!(image.transfer(&invalid, true, 0).is_err());
        assert_eq!(
            (image.area.width, image.area.height),
            (1., 1. / frame.aspect)
        );
        assert_eq!(image.width, 1276);
    }

    #[test]
    fn svg_measurement_only_uses_the_viewbox_when_intrinsic_size_is_missing() {
        let mut bounds = SvgBounds {
            width: 3.,
            height: 7.,
            modern: true,
            intrinsic: true,
        };
        let size = measure_svg(b"icon.svg", &mut bounds, 1.5, |_, _| unreachable!()).unwrap();
        assert_eq!((size.width, size.height), (5, 11));
        bounds.modern = false;
        let size = measure_svg(b"icon.svg", &mut bounds, 1.5, |_, _| unreachable!()).unwrap();
        assert_eq!((size.width, size.height), (4, 10));
        bounds.modern = true;
        bounds.intrinsic = false;
        let size = measure_svg(b"icon.svg", &mut bounds, 1.5, |w, h| {
            *w = 8.5;
            *h = 12.;
            true
        })
        .unwrap();
        assert_eq!((size.width, size.height), (13, 18));
        assert_eq!((bounds.width, bounds.height), (8.5, 12.));
        assert!(
            measure_svg(b"icon.svg", &mut bounds, 1., |_, _| false)
                .unwrap_err()
                .ends_with("can't be rendered.")
        );
    }

    #[cfg(feature = "librsvg-rebind")]
    #[test]
    fn svg_draws_intrinsic_and_viewbox_sizes_with_premultiplied_color() {
        let dir =
            std::env::temp_dir().join(format!("performous-svg-render-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("曲.svg");
        let path = file.as_os_str().as_encoded_bytes();
        for dimensions in [r#"width="8" height="4""#, r#"viewBox="0 0 8 4""#] {
            fs::write(
                &file,
                format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" {dimensions}>
                <rect width="8" height="4" fill="#ff0000" opacity="0.5"/></svg>"##
                ),
            )
            .unwrap();
            let mut frame = Raster::default();
            render_svg(path, 1.5, &mut frame).unwrap();
            assert_eq!((frame.width, frame.height), (12, 6));
            assert_eq!(frame.format, Format::Argb);
            assert!(
                frame
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&p| u32::from_ne_bytes(p) == 0x80800000)
            );
        }
        fs::write(&file, b"<svg").unwrap();
        assert!(
            render_svg(path, 1., &mut Raster::default())
                .unwrap_err()
                .starts_with("Unable to load ")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_svg_cache_is_replaced_then_reused_without_rendering() {
        let dir = std::env::temp_dir().join(format!("performous-svg-cache-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("logo.svg");
        let cache = dir.join("logo.png");
        fs::write(&source, b"<svg></svg>").unwrap();
        fs::write(&cache, b"truncated").unwrap();
        let source = source.as_os_str().as_encoded_bytes();
        let cache = cache.as_os_str().as_encoded_bytes();
        let first = svg(source, Ok(cache.into()), |raster| {
            raster.resize(2, 1)?;
            raster.format = Format::Argb;
            raster.pixels.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
            Ok(())
        })
        .unwrap();
        assert_eq!(first.pixels, [3, 2, 1, 4, 7, 6, 5, 8]);
        assert_eq!(first.format, Format::Rgba);
        let hit = svg(source, Ok(cache.into()), |_| panic!("render on cache hit")).unwrap();
        assert_eq!(first.pixels, hit.pixels);
        assert_eq!(hit.aspect, 2.);
        let direct = decode(cache).unwrap();
        assert_eq!(hit.pixels, direct.pixels);
        assert_eq!(hit.format, direct.format);
        fs::remove_dir_all(dir).unwrap();
    }
}
