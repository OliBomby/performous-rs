//! Karaoke graph. Preserve single precision coordinates and texture interpolation
//! while using double precision song time, just as in the original renderer.
mod color;
pub use color::{Color, color};
mod layers;
mod media;
pub use media::Media;
mod meter;
pub(crate) use meter::{score_progress, song_progress};
pub(crate) use skins::{
    IntroTheme, audio_devices_theme, counters, instrument_menu_theme, intro_theme, load_label,
    playlist_screen_theme, popup_text, result_text, sing_theme, songs_theme,
};
pub(crate) type AssetResult<T> = Result<T, Box<dyn std::error::Error>>;
mod glyphs;
mod lyrics;
mod skins;
pub use glyphs::{MenuLabels, Text, menu_labels, text};
mod run;
mod staff;
mod voice;
pub use staff::{Graph, graph};
pub(crate) use voice::VocalArt;
mod text;
pub use text::{cells, font, tab_stops};
mod theme;
use crate::animation::remainder;
use crate::vocals::{frequency_to_note, pitch_difference};
pub use lyrics::{Lyrics, layout, lyrics, score_layout};
use std::f64::consts::TAU;
#[cfg(feature = "desktop-sdl")]
pub(crate) use theme::load_fonts;
pub use theme::{text_layout, text_theme};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "notegraph")]
pub mod ffi {
    #[derive(Debug, Default, Copy, Clone)]
    struct Font {
        alignment: i32,
        weight: i32,
        style: i32,
        scale: f32,
        absolute_size: f32,
        border: f32,
        join: u8,
        cap: u8,
    }
    #[derive(Debug, Default, Copy, Clone)]
    struct Cell {
        start: usize,
        len: usize,
        column: usize,
        width: f32,
    }
    #[derive(Debug, Default)]
    struct TabStops {
        positions: [i32; 32],
        count: usize,
    }

    #[derive(Debug, Default, Copy, Clone)]
    struct TextPart {
        width: f32,
        height: f32,
        factor: f32,
        center: f32,
    }
    #[derive(Clone)]
    struct GlyphImage {
        texture: SharedPtr<Texture>,
    }
    #[derive(Debug, Default)]
    struct Glyph {
        end: usize,
        width: f32,
        height: f32,
        factor: f32,
    }
    #[derive(Default)]
    struct TextRun {
        bytes: Vec<u8>,
        glyphs: Vec<Glyph>,
        parts: Vec<TextPart>,
        lyrics: bool,
    }

    #[derive(Debug, Default)]
    struct TextSize {
        width: f32,
        height: f32,
    }

    struct Ink {
        fill: [f32; 4],
        stroke: [f32; 4],
        inset: f32,
        border: f32,
        miter_limit: f32,
        join: u8,
        cap: u8,
        fill_enabled: bool,
        stroke_enabled: bool,
    }

    #[repr(u8)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    enum Align {
        AsIs,
        Left,
        Center,
        Right,
    }

    struct Origin {
        x: f32,
        y: f32,
        align: Align,
    }

    #[derive(Debug)]
    struct TextTheme {
        width: f32,
        height: f32,
        x: f32,
        y: f32,
        font_size: f32,
        font_family: String,
        font_style: String,
        font_weight: String,
        anchor: String,
        stroke_width: f32,
        miter_limit: f32,
        join: String,
        cap: String,
        fill: [f32; 4],
        stroke: [f32; 4],
        unknown_colors: Vec<String>,
    }
    #[derive(Copy, Clone)]
    struct Range {
        min1: f32,
        min2: f32,
        max1: f32,
        max2: f32,
    }
    #[derive(Copy, Clone)]
    struct Pitch {
        frequency: f64,
        db: f64,
    }
    #[derive(Debug, Default)]
    struct Staff {
        time: f64,
        first: usize,
        end: usize,
        alpha: f32,
    }
    #[derive(Debug)]
    struct Placement {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        small_stars: bool,
    }
    #[derive(Default)]
    struct Freestyle {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        offset: f32,
    }
    #[derive(Default)]
    struct View {
        time: f64,
        unit: f32,
        base_x: f32,
        base_y: f32,
        min: f32,
        max: f32,
    }
    extern "C++" {
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type Vertex = crate::textures::ffi::Vertex;
        #[namespace = "textures"]
        type Layout = crate::textures::ffi::Layout;
        #[namespace = "textures"]
        type Storage = crate::textures::ffi::Storage;
        #[namespace = "textures"]
        type Gauge = crate::textures::ffi::Gauge;
        #[namespace = "textures"]
        type Quad = crate::textures::ffi::Quad;
        #[namespace = "textures"]
        type Raster = crate::textures::ffi::Raster;
        include!("performous-core/src/assets.rs.h");
        #[namespace = "assets"]
        type Backgrounds = crate::assets::Backgrounds;
        include!("encodinghost.hh");
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
    }
    // SAFETY: the painter reads the text and style during the call only.
    // The returned image owns its texture on the display thread. Painting
    // borrows the window and slice synchronously and retains neither.
    // Uploads and mip changes operate on a screen-owned texture with no
    // outstanding borrows of its contents. Settings outlive the painter.
    // The transform stack belongs to the window. Its mutable borrow ends
    // before uploading uniforms or letting another layer draw.
    unsafe extern "C++" {
        include!("texthost.hh");
        include!("performous-core/src/shader.rs.h");
        #[namespace = "shaders"]
        type Change = crate::shader::ffi::Change;
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type LyricColors = crate::display::ffi::LyricColors;
        #[namespace = "display"]
        type Transforms = crate::display::ffi::Transforms;
        #[namespace = ""]
        type Window;
        // A non-null handle owns one reference on the startup thread.
        // Fontconfig retains a separate reference when it becomes current.
        type FontConfig;
        fn font_config() -> Result<SharedPtr<FontConfig>>;
        fn add_font(db: &SharedPtr<FontConfig>, file: &[u8]) -> Result<bool>;
        fn build_fonts(db: &SharedPtr<FontConfig>) -> bool;
        fn use_fonts(db: &SharedPtr<FontConfig>);
        fn font_map() -> Result<String>;
        fn uses_freetype() -> bool;
        fn switch_to_freetype() -> Result<String>;
        type Painter;
        #[namespace = ""]
        type Texture;
        fn codecs(self: &Painter) -> &Codecs;
        fn blank_texture(self: &Painter) -> Result<SharedPtr<Texture>>;
        fn storage(self: &Painter, image: &Texture) -> Storage;
        fn open_image(self: &Painter, file: &[u8]) -> Result<SharedPtr<Texture>>;
        fn upload_image(
            self: &Painter,
            image: &SharedPtr<Texture>,
            frame: &Raster,
            premultiplied: bool,
            levels: u8,
        ) -> Result<()>;
        fn ensure_levels(self: &Painter, image: &SharedPtr<Texture>, levels: u8) -> Result<()>;
        fn settings(self: &Painter) -> &Registry;
        fn set_area(self: &Painter, image: &SharedPtr<Texture>, area: &Layout) -> Result<()>;
        fn fill_background(self: &Painter, window: Pin<&mut Window>, quad: &Quad) -> Result<()>;
        fn draw_error(self: &Painter) -> u32;
        fn depth_test(self: &Painter, enabled: bool, clear: bool);
        fn bind_image(self: &Painter, window: Pin<&mut Window>, image: &Texture) -> Result<Change>;
        fn restore_program(self: &Painter, window: Pin<&mut Window>, change: &Change);
        fn bound_strip(self: &Painter, vertices: &[Vertex]) -> Result<()>;
        fn solid_strip(self: &Painter, window: Pin<&mut Window>, vertices: &[Vertex])
        -> Result<()>;
        fn object(self: &Painter, window: Pin<&mut Window>, vertices: &[Vertex]) -> Result<()>;
        fn solid_triangles(
            self: &Painter,
            window: Pin<&mut Window>,
            vertices: &[Vertex],
        ) -> Result<()>;
        fn triangles(
            self: &Painter,
            window: Pin<&mut Window>,
            image: &Texture,
            vertices: &[Vertex],
        ) -> Result<()>;
        fn glyph_quads(
            self: &Painter,
            window: Pin<&mut Window>,
            images: &[GlyphImage],
            vertices: &[Vertex],
        ) -> Result<()>;
        fn blended_quad(
            self: &Painter,
            window: Pin<&mut Window>,
            image: &Texture,
            quad: &Quad,
        ) -> Result<()>;
        fn paint_quad(
            self: &Painter,
            window: Pin<&mut Window>,
            image: &Texture,
            quad: &Quad,
        ) -> Result<()>;
        fn strips(
            self: &Painter,
            window: Pin<&mut Window>,
            image: &Texture,
            vertices: &[Vertex],
            first: &[i32],
            counts: &[i32],
        ) -> Result<()>;
        fn layers<'w>(self: &Painter, window: Pin<&'w mut Window>) -> &'w mut Transforms;
        fn sync_layers(self: &Painter, window: Pin<&mut Window>, color_only: bool);
        fn translate(self: &Painter, key: &str) -> Result<String>;
        fn text_layout(self: &Painter, font: &Font, family: &str) -> Result<UniquePtr<TextLayout>>;
        // Pango copies the family, text and stops. Cairo releases its surface
        // before returning the exclusive bitmap borrow to Rust.
        type TextLayout;
        fn paint(self: Pin<&mut TextLayout>, ink: &Ink, bitmap: &mut Raster) -> Result<()>;
        fn clear_tabs(self: Pin<&mut TextLayout>);
        fn extents(self: Pin<&mut TextLayout>, bytes: &[u8]) -> Result<TextSize>;
        fn tabs(self: Pin<&mut TextLayout>, stops: &TabStops) -> Result<()>;
        fn lyric_colors(self: &Painter, window: Pin<&mut Window>, colors: &LyricColors);
    }

    struct Counters {
        score: Box<Text>,
        streak: Box<Text>,
    }

    struct Label {
        dimensions: Layout,
        text: Box<Text>,
        size: TextSize,
    }
    struct SongsTheme {
        bg: SharedPtr<Texture>,
        song: Label,
        order: Label,
        has_hiscore: Label,
        hiscores: Label,
    }
    struct ProgressBar {
        dimensions: Layout,
        gauge: Gauge,
        bar: SharedPtr<Texture>,
        bg: SharedPtr<Texture>,
    }
    struct SingTheme {
        bg: SharedPtr<Texture>,
        bg_top: SharedPtr<Texture>,
        bg_bottom: SharedPtr<Texture>,
        lyrics_now: Label,
        lyrics_next: Label,
        timer: Label,
        songinfo: Label,
    }
    struct AudioDevicesTheme {
        bg: SharedPtr<Texture>,
        device: Label,
        device_bg: SharedPtr<Texture>,
        comment: Label,
        comment_bg: SharedPtr<Texture>,
        back_h: SharedPtr<Texture>,
    }
    struct InstrumentMenuTheme {
        bg: SharedPtr<Texture>,
        back_h: SharedPtr<Texture>,
        options: Box<MenuLabels>,
        option_selected: Label,
        comment: Label,
    }
    struct PlaylistScreenTheme {
        bg: SharedPtr<Texture>,
        options: Box<MenuLabels>,
        option_selected: Label,
        comment: Label,
        short_comment: Label,
        comment_bg: SharedPtr<Texture>,
        short_comment_bg: SharedPtr<Texture>,
    }

    struct Strip {
        first: usize,
        count: usize,
    }
    #[derive(Default)]
    struct WaveMesh {
        vertices: Vec<Vertex>,
        strips: Vec<Strip>,
    }
    struct Star {
        x: f32,
        y: f32,
        rotation: f32,
        zoom: f32,
    }
    #[derive(Default)]
    struct Bar {
        vertices: [Vertex; 8],
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Style {
        Normal,
        Golden,
        Freestyle,
    }
    struct PaintedBar {
        style: Style,
        power: f32,
        bar: Bar,
        strip: Freestyle,
    }
    struct Award {
        star: Star,
        color: StarColor,
    }
    #[derive(Default)]
    struct StaffFrame {
        view: View,
        alpha: f32,
        wave_width: f32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        texture_top: f32,
        texture_bottom: f32,
        bars: Vec<PaintedBar>,
        stars: Vec<Award>,
    }
    #[derive(PartialEq, Eq)]
    enum SingerPosition {
        #[cxx_name = "FULL"]
        Full,
        #[cxx_name = "TOP"]
        Top,
        #[cxx_name = "BOTTOM"]
        Bottom,
        #[cxx_name = "LEFT"]
        Left,
        #[cxx_name = "RIGHT"]
        Right,
    }

    #[derive(PartialEq, Eq, Debug)]
    enum Rank {
        Hidden,
        Perfect,
        Excellent,
        Great,
        Good,
        Ok,
    }

    struct ScoreLayout {
        icon_x: f32,
        icon_y: f32,
        icon_size: f32,
        score_x: f32,
        score_size: f32,
        y: f32,
        rank_x: f32,
        rank_y: f32,
        rank_size: f32,
        rank_alpha: f32,
        rank: Rank,
        align_right: bool,
        center_y: bool,
    }

    struct LyricLayout {
        y: f32,
        bottom: bool,
        spacing: f32,
    }

    #[derive(Default)]
    struct Line {
        start: usize,
        current: bool,
        bottom: bool,
        y: f32,
        alpha: f32,
        offset: f32,
        zoom: Vec<f32>,
    }
    impl Vec<Pitch> {}
    extern "C++" {
        include!("performous-core/src/charts.rs.h");
        #[namespace = "charts"]
        type SungNote = crate::charts::ffi::SungNote;
        #[namespace = "charts"]
        type VocalPart = crate::charts::ffi::VocalPart;
        #[namespace = "charts"]
        type VocalLine = crate::charts::ffi::VocalLine;
        include!("performous-core/src/vocals.rs.h");
        #[namespace = "vocals"]
        type StarColor = crate::vocals::ffi::StarColor;
    }
    extern "Rust" {
        type MenuLabels;
        type Text;
        fn prepare_string(self: &mut Text, painter: &Painter, text: &CxxString) -> Result<()>;
        fn area(self: &mut Text) -> &mut Layout;
        fn prepare(self: &mut Text, painter: &Painter, bytes: &[u8]) -> Result<()>;
        type Graph;
        fn graph(vocal: &VocalPart, mode: u32) -> Box<Graph>;
        fn is_fixed(self: &Graph) -> bool;
        fn range(self: &Graph, vocal: &VocalPart, time: f64) -> Range;
    }
}

use crate::charts::ffi::SungNote;
use crate::textures::ffi::Vertex;
use ffi::{Bar, Pitch, Range, Star, View, WaveMesh};

const PIXELS: f32 = 0.2;
const STEP: f64 = 0.01;

pub fn fixed(mode: u32, span: f32) -> bool {
    match mode {
        1 => true,
        2..=5 => span <= (mode * 6) as f32,
        _ => false,
    }
}

pub fn scale(notes: &[SungNote], low: f32, high: f32, time: f64, dynamic: bool) -> Range {
    let mut result = Range {
        min1: high,
        min2: high,
        max1: low,
        max2: low,
    };
    for n in notes {
        if dynamic && (n.begin >= time + 15.0 || time.is_nan() || n.begin.is_nan()) {
            break;
        }
        if n.kind == b'-' {
            continue;
        }
        result.min1 = result.min1.min(n.pitch);
        result.max1 = result.max1.max(n.pitch);
        if !dynamic || n.begin <= time + 8.0 {
            result.min2 = result.min2.min(n.pitch);
            result.max2 = result.max2.max(n.pitch);
        }
    }
    result
}

pub fn project(time: f64, top: f64, bottom: f64, height: f32, x: f32, y: f32) -> View {
    let max = (top + 7.0) as f32;
    let min = (bottom - 7.0) as f32;
    let unit = -height / (48.0 * height).max(max - min);
    View {
        time,
        unit,
        base_x: (f64::from(-PIXELS) - time * f64::from(PIXELS) + f64::from(x)) as f32,
        base_y: -0.5 * (min + max) * unit + y,
        min,
        max,
    }
}

impl ffi::Staff {
    pub fn scroll(&mut self, notes: &[SungNote], time: f64) {
        // Compute the cutoffs in the original single precision before
        // applying them to the double precision song clock.
        let left = time - f64::from((-PIXELS + 0.5) / PIXELS);
        let right = time - f64::from((-PIXELS - 0.5) / PIXELS);
        if time < self.time || self.first > notes.len() {
            self.first = 0;
        }
        self.time = time;
        while self.first < notes.len() {
            let note = notes[self.first];
            if note.kind == b'-' || note.end < left {
                self.first += 1;
            } else {
                break;
            }
        }
        if self.first == notes.len() || notes[self.first].begin > time + 3.0 {
            self.alpha = (self.alpha - 0.02).max(0.0);
        } else if self.alpha < 1.0 {
            // The original allows a final increment just beyond 1.0.
            self.alpha += 0.02;
        }
        self.end = self.first;
        if self.alpha > 0.0 {
            while self.end < notes.len() && notes[self.end].begin < right {
                self.end += 1;
            }
        }
    }
}

pub fn placement(position: ffi::SingerPosition) -> ffi::Placement {
    use ffi::SingerPosition as P;
    let (x, y, width, height, small_stars) = match position {
        P::Top => (0.0, -0.16, 1.0, 0.32, true),
        P::Bottom => (0.0, 0.16, 1.0, 0.32, true),
        // The original sends both side-by-side singer positions to the left staff.
        P::Left | P::Right => (-0.25, 0.0, 0.5, 0.5, false),
        _ => (0.0, 0.0, 1.0, 0.5, false),
    };
    ffi::Placement {
        x,
        y,
        width,
        height,
        small_stars,
    }
}

impl View {
    pub fn freestyle(&self, n: &SungNote, aspect: f32) -> ffi::Freestyle {
        ffi::Freestyle {
            x: (f64::from(self.base_x) + 0.5 * (n.begin + n.end) * f64::from(PIXELS)) as f32,
            y: self.base_y + n.pitch * self.unit,
            width: (n.end - n.begin) as f32 * PIXELS,
            height: -self.unit * 12.0,
            offset: (0.1 * self.time / f64::from(aspect)) as f32,
        }
    }

    fn left(&self, n: &SungNote) -> f32 {
        (f64::from(self.base_x) + n.begin * f64::from(PIXELS) + f64::from(self.unit)) as f32
    }

    pub fn star(&self, n: &SungNote, offset: f32, small: bool) -> Star {
        let w = ((n.end - n.begin) * f64::from(PIXELS) - f64::from(self.unit * 2.0)) as f32;
        let rotation = remainder(self.time * 5.0, TAU) as f32;
        Star {
            x: self.left(n) + w - (offset + 1.2) * -self.unit,
            y: self.base_y + (n.pitch + 0.4) * self.unit,
            rotation,
            zoom: (((rotation - 180.0) / 360.0).abs() * 0.8 + 0.6)
                * (if small { 2.3 } else { 2.0 })
                * -self.unit,
        }
    }

    pub fn bar(&self, n: &SungNote, height: f32) -> Bar {
        let x = self.left(n);
        let y0 = self.base_y + (n.previous + height) * self.unit;
        let y1 = self.base_y + (n.pitch + height) * self.unit;
        let cap = -self.unit * 2.0;
        let w = (n.end - n.begin) as f32 * PIXELS + cap;
        let h = cap * height;
        let mut vertices = [Vertex::default(); 8];
        let mut column = |i: usize, x: f32, y: f32, u: f32| {
            vertices[2 * i] = Vertex::flat(x, y, u, 0.);
            vertices[2 * i + 1] = Vertex::flat(x, y + h, u, 1.);
        };
        column(0, x, y0, 0.0);
        if w >= 2.0 * cap {
            let t = cap / w;
            column(1, x + cap, (1.0 - t) * y0 + t * y1, 0.5);
            column(2, x + w - cap, t * y0 + (1.0 - t) * y1, 0.5);
        } else {
            // Short notes crop the two caps, preserving their aspect ratio.
            let mid = 0.5 * (y0 + y1);
            let crop = 0.25 * w / cap;
            column(1, x + 0.5 * w, mid, crop);
            column(2, x + 0.5 * w, mid, 1.0 - crop);
        }
        column(3, x + w, y1, 1.0);
        Bar { vertices }
    }

    pub fn wave(
        &self,
        notes: &[SungNote],
        pitch: &[Pitch],
        tuning: f64,
        width: f32,
        color: crate::vocals::ffi::StarColor,
        mesh: &mut WaveMesh,
    ) {
        mesh.vertices.clear();
        mesh.strips.clear();
        self.append_wave(notes, pitch, tuning, width, color, mesh);
    }

    fn append_wave(
        &self,
        notes: &[SungNote],
        pitch: &[Pitch],
        tuning: f64,
        width: f32,
        color: crate::vocals::ffi::StarColor,
        mesh: &mut WaveMesh,
    ) {
        let mut strip = mesh.vertices.len();
        let vertex = |x, y, u, v| Vertex {
            color: [color.r, color.g, color.b, 1.],
            ..Vertex::flat(x, y, u, v)
        };
        if notes.is_empty() {
            return;
        }
        let first = ((self.time - 0.5 / f64::from(PIXELS)).max(0.0) / STEP) as usize;
        if first >= pitch.len() {
            return;
        }
        // Texture phase is accumulated from the last break, even offscreen.
        let mut start = first;
        while start > 0 && !pitch[start].frequency.is_nan() {
            start -= 1;
        }
        let offset = (2.0 * self.time) as f32;
        let mut u = offset;
        let mut time = start as f64 * STEP;
        let mut last = f64::NAN;
        let mut next = 0;
        for (index, s) in pitch.iter().enumerate().skip(start) {
            let t = time;
            time += STEP;
            if s.frequency.is_nan() {
                last = f64::NAN;
                u = offset;
                continue;
            }
            u += (s.frequency * 0.001) as f32;
            if index < first {
                continue;
            }
            let x = (f64::from(-PIXELS) + (t - self.time) * f64::from(PIXELS)) as f32;
            while notes.get(next).is_some_and(|n| n.kind == b'-' || t > n.end) {
                next += 1;
            }
            // After the last note the old renderer dereferenced the end iterator.
            let mut prev = next.min(notes.len() - 1);
            while prev > 0 && (notes[prev].kind == b'-' || t < notes[prev].begin) {
                prev -= 1;
            }
            let previous = &notes[prev];
            let target = match notes.get(next) {
                Some(n) if previous.kind != b'-' && t >= previous.begin => {
                    0.5 * f64::from(n.pitch + previous.pitch)
                }
                Some(n) => f64::from(n.pitch),
                None => f64::from(previous.pitch),
            };
            let value = target + pitch_difference(target, frequency_to_note(s.frequency, tuning));
            let y = (f64::from(self.base_y) + value * f64::from(self.unit)) as f32;
            if last.is_nan() || (last - value).abs() > 1.0 {
                mesh.finish_strip(strip);
                strip = mesh.vertices.len();
                mesh.vertices.push(vertex(x, y, u, 0.5));
            } else {
                let mut h = (1.0 + s.db / 60.0).clamp(0.0, 1.0) + 0.5;
                h *=
                    f64::from(width) * (1.0 + 0.2 * (f64::from(u) - 2.0 * f64::from(offset)).sin());
                h *= f64::from(-self.unit);
                mesh.vertices.push(vertex(x, y - h as f32, u, 0.));
                mesh.vertices.push(vertex(x, y + h as f32, u, 1.));
            }
            last = value;
        }
        mesh.finish_strip(strip);
    }
}

impl WaveMesh {
    fn finish_strip(&mut self, first: usize) {
        let count = self.vertices.len() - first;
        if count > 3 {
            self.strips.push(ffi::Strip { first, count });
        }
    }
}
