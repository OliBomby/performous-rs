use performous::image::{
    crop, identify, mime, open_png, rgba_from_bgra, svg_size,
    types::{Area, Kind, Size},
};
use png::{BitDepth, ColorType};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        static ID: AtomicUsize = AtomicUsize::new(0);
        Temp(std::env::temp_dir().join(format!(
            "performous-image-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        )))
    }
    fn name(&self) -> &[u8] {
        self.0.as_os_str().as_encoded_bytes()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn signatures_require_twelve_bytes_and_svg_can_span_reads() {
    let file = Temp::new();
    assert_eq!(identify(file.name()), Kind::Unknown);
    for (header, kind) in [
        (b"\xff\xd8".as_slice(), Kind::Jpeg),
        (b"\x89PNG\r\n\x1a\n", Kind::Png),
        (b"RIFF1234WEBP", Kind::Webp),
        (b"RIFF1234WAVE", Kind::Unknown),
        (b"GIF87a", Kind::Gif),
        (b"GIF89a", Kind::Gif),
        (b"BM", Kind::Bmp),
        (&[0, 0, 1, 0], Kind::Icon),
    ] {
        let mut bytes = header.to_vec();
        bytes.resize(12, 0);
        fs::write(&file.0, &bytes).unwrap();
        assert_eq!(identify(file.name()), kind);
        fs::write(&file.0, &bytes[..11]).unwrap();
        assert_eq!(identify(file.name()), Kind::Unknown);
    }
    for pad in [0, 9, 10, 11, 8198, 8200, 8201, 90000] {
        let mut data = vec![b' '; pad];
        data.extend_from_slice(b"<svg width=\"4\"/>");
        fs::write(&file.0, data).unwrap();
        assert_eq!(identify(file.name()), Kind::Svg);
    }
    assert_eq!(mime(Kind::Jpeg), "image/jpg");
    assert_eq!(mime(Kind::Unknown), "application/octet-stream");
}

fn encode(color: ColorType, depth: BitDepth, data: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut result, 3, 1);
        enc.set_color(color);
        enc.set_depth(depth);
        if color == ColorType::Indexed {
            enc.set_palette([9, 8, 7, 6, 5, 4, 3, 2, 1].as_slice());
            enc.set_trns([128, 0].as_slice());
        }
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(data).unwrap();
    }
    result
}

#[test]
fn expands_palette_grayscale_and_rgb_without_premultiplying_and_strips_low_bits() {
    let file = Temp::new();
    for (color, depth, input, expected) in [
        (
            ColorType::Indexed,
            BitDepth::Two,
            [0b00011000].as_slice(),
            [9, 8, 7, 128, 6, 5, 4, 0, 3, 2, 1, 255],
        ),
        (
            ColorType::Grayscale,
            BitDepth::Two,
            &[0b00101100],
            [0, 0, 0, 255, 170, 170, 170, 255, 255, 255, 255, 255],
        ),
        (
            ColorType::GrayscaleAlpha,
            BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6],
            [1, 1, 1, 2, 3, 3, 3, 4, 5, 5, 5, 6],
        ),
        (
            ColorType::Rgb,
            BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6, 7, 8, 9],
            [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255],
        ),
        (
            ColorType::Rgba,
            BitDepth::Sixteen,
            &[
                1, 9, 2, 9, 3, 9, 4, 9, 5, 9, 6, 9, 7, 9, 8, 9, 9, 9, 10, 9, 11, 9, 12, 9,
            ],
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        ),
    ] {
        fs::write(&file.0, encode(color, depth, input)).unwrap();
        let mut png = open_png(file.name()).unwrap();
        assert_eq!(
            png.size(),
            Size {
                width: 3,
                height: 1
            }
        );
        assert!(png.decode(&mut [0; 11]).is_err());
        let mut pixels = [0; 12];
        png.decode(&mut pixels).unwrap();
        assert_eq!(pixels, expected);
    }
}

#[test]
fn incomplete_png_data_cannot_supply_a_frame() {
    let bytes = encode(
        ColorType::Rgb,
        BitDepth::Eight,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9],
    );
    let file = Temp::new();
    for len in 0..bytes.len() - 17 {
        fs::write(&file.0, &bytes[..len]).unwrap();
        assert!(
            open_png(file.name())
                .and_then(|mut png| png.decode(&mut [0; 12]))
                .is_err()
        );
    }
}

#[test]
fn svg_scaling_and_channel_conversion_match_cairo_layout() {
    let size = svg_size(3., 7., 1.5, true).unwrap();
    assert_eq!(
        size,
        Size {
            width: 5,
            height: 11
        }
    );
    assert_eq!(
        svg_size(3., 7., 1.5, false).unwrap(),
        Size {
            width: 4,
            height: 10
        }
    );
    for value in [f64::NAN, f64::INFINITY, 0., -1., 16385.] {
        assert!(svg_size(1., value, 1., true).is_err());
    }
    let mut pixels = [0, 1, 2, 3, 4, 5, 6, 7];
    rgba_from_bgra(&mut pixels);
    assert_eq!(pixels, [2, 1, 0, 3, 6, 5, 4, 7]);
}

#[test]
fn crop_moves_overlapping_rows_in_place_and_rejects_bad_extents_before_writing() {
    let size = Size {
        width: 4,
        height: 3,
    };
    let area = Area {
        x: 1,
        y: 0,
        width: 3,
        height: 3,
    };
    for channels in [3, 4] {
        let mut data = (0..12 * channels).collect::<Vec<_>>();
        let original = data.clone();
        assert!(!crop(
            &mut data,
            size,
            Area {
                x: u32::MAX,
                ..area
            },
            channels
        ));
        assert!(!crop(
            &mut data,
            size,
            Area {
                height: u32::MAX,
                ..area
            },
            channels
        ));
        assert!(!crop(&mut data[..3], size, area, channels));
        assert_eq!(data, original);
        assert!(crop(&mut data, size, area, channels));
        let stride = usize::from(channels);
        for row in 0..3 {
            assert_eq!(
                data[row * 3 * stride..(row + 1) * 3 * stride],
                original[(row * 4 + 1) * stride..(row + 1) * 4 * stride]
            );
        }
    }
}

fn check_png(file: &std::path::Path, color: ColorType, expected: &[u8]) {
    let reader = std::io::BufReader::new(fs::File::open(file).unwrap());
    let mut png = png::Decoder::new(reader).read_info().unwrap();
    assert_eq!(png.info().color_type, color);
    assert_eq!(png.info().bit_depth, BitDepth::Eight);
    assert_eq!(png.info().gama_chunk.unwrap().into_scaled(), 100_000);
    let mut decoded = vec![0; png.output_buffer_size().unwrap()];
    png.next_frame(&mut decoded).unwrap();
    assert_eq!(decoded, expected);
    png.finish().unwrap();
}

#[test]
fn screenshots_skip_used_numbers_and_drop_rgb_padding_before_writing() {
    use performous::image::{Screenshot, save_screenshot};
    let home = Temp::new();
    fs::create_dir(&home.0).unwrap();
    let first = home.0.join("Performous_1.png");
    fs::write(&first, b"saved").unwrap();
    let size = Size {
        width: 2,
        height: 2,
    };
    assert!(Screenshot::new(-1, 2).is_err());
    assert!(Screenshot::new(0, 2).is_err());
    assert!(Screenshot::new(16385, 2).is_err());
    let mut screenshot = Screenshot::new(2, 2).unwrap();
    assert_eq!(screenshot.size(), size);
    let pixels = screenshot.pixels();
    pixels.copy_from_slice(&[7, 8, 9, 10, 11, 12, 77, 88, 1, 2, 3, 4, 5, 6, 99, 111]);
    assert!(save_screenshot(home.name(), size, &pixels[..15]).is_err());
    let second = home.0.join("Performous_2.png");
    assert_eq!(
        screenshot.save(home.name()).unwrap(),
        second.as_os_str().as_encoded_bytes()
    );
    assert_eq!(fs::read(first).unwrap(), b"saved");
    check_png(
        &second,
        ColorType::Rgb,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
    );
    fs::remove_dir_all(&home.0).unwrap();
}

#[test]
fn cache_keeps_premultiplied_rgba_and_ignores_stale_or_missing_files() {
    use performous::image::{cache_current, save_svg_cache, svg_cache_path};
    let root = Temp::new();
    let source = Temp::new();
    let name = svg_cache_path(root.name(), b"theme", "art/星.svg".as_bytes(), 1.2751).unwrap();
    let file = root
        .0
        .join("misc")
        .join("theme")
        .join("星.svg.cache_1.28.premul.png");
    assert_eq!(name, file.as_os_str().as_encoded_bytes());
    fs::write(&source.0, b"<svg/>").unwrap();
    assert!(!cache_current(source.name(), &name));
    let size = Size {
        width: 1,
        height: 2,
    };
    let pixels = [0, 0, 0, 0, 1, 5, 7, 8];
    save_svg_cache(&name, size, &pixels).unwrap();
    assert!(cache_current(source.name(), &name));
    assert!(save_svg_cache(&name, size, &pixels[..7]).is_err());
    check_png(&file, ColorType::Rgba, &pixels);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    assert!(!cache_current(source.name(), &name));
    save_svg_cache(&name, size, &[128; 8]).unwrap();
    check_png(&file, ColorType::Rgba, &[128; 8]);
    fs::remove_dir_all(&root.0).unwrap();
}
