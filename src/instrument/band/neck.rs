//! Draw in the same order as the animated reads. In particular, sustain
//! tails sample the live audio clock individually and use the platform
//! random sequence shared with whammy and miss sounds.
use super::BandSession;
use crate::graph::Image;
use crate::guitar::{
    TailRow, append_tail_strip, bar,
    ffi::{RenderedFret, Tint},
    fill_strip, fret_color, fret_x, fret_y, shake, tail, tail_strip,
};
use crate::{
    display::{
        self, Marker,
        ffi::{Layer, Matrix},
    },
    graph::ffi::Counters,
    instrument::{
        Artwork, Overlay, Tracks,
        art::DrawResult,
        ffi::{Band, BandInfo, DrawState, NeckScene, Painter, Texture, Vertex},
    },
};

pub struct Neck {
    alternate: Option<Box<crate::textures::Prefetch>>,
    counters: Counters,
    board: Image,
    fret: Vec<Vertex>,
    cap: Vec<Vertex>,
    glow: Image,
    tap: Image,
    power_flame: Image,
    flame: Image,
    fill: Image,
    bright_tail: Image,
    tail: Image,
}

pub fn neck(
    painter: &Painter,
    tracks: &mut Tracks,
    band: &Band,
    slot: usize,
    drums: bool,
) -> Result<Box<Neck>, Box<dyn std::error::Error>> {
    let tail = painter.image("tail.svg")?;
    let bright_tail = painter.image("tail_glow.svg")?;
    let fill = painter.image("tail_drumfill.svg")?;
    let flame = painter.image("flame.svg")?;
    let power_flame = painter.image("flame_godmode.svg")?;
    let tap = painter.image("tap.svg")?;
    let glow = painter.image("neck_glow.svg")?;
    tracks.add_band(band);
    if !tracks.start(slot) {
        return Err(if drums {
            "No drum tracks found"
        } else {
            "No guitar tracks found"
        }
        .into());
    }
    let model = |name| -> Result<_, Box<dyn std::error::Error>> {
        let mut vertices = Vec::new();
        crate::textures::load_obj(&painter.theme_path(name)?, 1., &mut vertices)?;
        Ok(vertices)
    };
    Ok(Box::new(Neck {
        alternate: None,
        tail,
        bright_tail,
        fill,
        flame,
        power_flame,
        tap,
        glow,
        fret: model("fret.obj")?,
        cap: model("fret_tap.obj")?,
        board: Image::default(),
        counters: crate::graph::counters(painter)?,
    }))
}

impl Tint {
    fn tint_matrix(&self) -> Matrix {
        let [r, g, b, a] = self.channels;
        display::diagonal(a * r, a * g, a * b, a)
    }

    fn glow_matrix(&self) -> Matrix {
        let [r, g, b, a] = self.channels;
        display::diagonal(r, g, b, a)
    }
}

impl Neck {
    pub fn choose(&mut self, painter: &Painter, tracks: &Tracks) -> crate::graph::AssetResult<()> {
        self.board = painter.image(tracks.neck())?;
        self.alternate =
            crate::textures::prefetch_skin(painter.settings(), tracks.alternate_neck());
        Ok(())
    }

    pub fn has_skin(&self) -> bool {
        !self.board.is_null()
    }

    pub fn draw(
        &mut self,
        window: &mut DrawState,
        session: &mut BandSession,
        art: &mut Artwork,
        overlay: &mut Overlay,
        frame: NeckScene<'_>,
    ) -> DrawResult {
        let painter = frame.painter;
        display::report_marker(Marker::Guitar, painter.draw_error());
        let _check = DrawCheck(painter);
        let height = painter.screen_height();
        let view = display::projection(height, overlay.center(), 0., 0.75);
        painter.transformed(window, Layer::Frustum, &view, |window| {
            let jump = if session.game.drums() {
                session.effects.jump()
            } else {
                0.
            };
            let tilt = display::neck_transform(height, 1.4, overlay.neck_width(), jump);
            painter.transformed(window, Layer::Projection, &tilt, |window| {
                let mut pass = Pass {
                    painter,
                    window,
                    bound: None,
                    depth: false,
                    skin: self,
                };
                let first = first_neck_beat(&tilt, height, frame.time, frame.beats);
                session.draw_neck(&frame, first, &art.button, &mut pass)
            })?;

            let glow = session.effects.neck_glow();
            if glow.channels[3] > 0. {
                painter.transformed(window, Layer::Color, &glow.glow_matrix(), |window| {
                    let mut area = painter.area(&self.glow);
                    area.screen_bottom(0.)
                        .middle(0.)
                        .fixed_width(overlay.neck_width());
                    painter.image_at(window, &self.glow, &area)
                })?;
            }
            art.band_info(
                painter,
                window,
                session,
                overlay,
                &mut self.counters,
                BandInfo {
                    time: frame.time,
                    menu: frame.menu,
                },
            )
        })
    }
}

struct DrawCheck<'a>(&'a Painter);

impl Drop for DrawCheck<'_> {
    fn drop(&mut self) {
        display::report_marker(Marker::End, self.0.draw_error());
    }
}

struct Pass<'a> {
    painter: &'a Painter,
    window: &'a mut DrawState,
    bound: Option<crate::shader::Change>,
    depth: bool,
    skin: &'a Neck,
}

// The board and each sustain borrow the texture program. A failed
// upload or model draw must unwind it before leaving depth mode.
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        self.release();
        if self.depth {
            self.painter.depth_test(false, false);
        }
    }
}

impl Pass<'_> {
    fn bind(&mut self, image: &Texture) {
        debug_assert!(self.bound.is_none());
        self.bound = Some(self.painter.bind_image(self.window, image));
    }

    fn release(&mut self) {
        if let Some(saved) = self.bound.take() {
            self.painter.restore_program(self.window, &saved);
        }
    }

    fn bar(&mut self, color: Tint, vertices: &[Vertex]) -> DrawResult {
        self.painter
            .transformed(self.window, Layer::Color, &color.tint_matrix(), |window| {
                self.painter.solid_strip(window, vertices)
            })
    }

    fn button(
        &mut self,
        button: &Texture,
        x: f32,
        y: f32,
        color: Tint,
        level: f32,
    ) -> Result<(), crate::HostError> {
        let mut area = self.painter.area(button);
        area.center(y).middle(x);
        self.painter
            .transformed(self.window, Layer::Color, &color.tint_matrix(), |window| {
                self.painter.image_at(window, button, &area)
            })?;
        let tap = display::diagonal(level, level, level, 1.);
        self.painter
            .transformed(self.window, Layer::Color, &tap, |window| {
                self.painter.image_at(window, &self.skin.tap, &area)
            })
    }

    fn model(
        &mut self,
        vertices: &[Vertex],
        x: f32,
        y: f32,
        scale: f32,
        color: Tint,
    ) -> DrawResult {
        let transform = display::positioned(x, y, 0., scale);
        self.painter
            .tinted_model(self.window, &transform, &color.tint_matrix(), |window| {
                self.painter.object(window, vertices)
            })
    }
}

#[derive(Default)]
pub(super) struct Buffers {
    visible: Vec<RenderedFret>,
    strip: Vec<TailRow>,
    vertices: Vec<Vertex>,
}

fn pads(drums: bool) -> std::ops::Range<u32> {
    u32::from(drums)..5
}

// Unlike the cursor and notes, the drum fill is never mirrored.
fn fill_lanes(drums: bool, rows: &[TailRow], vertices: &mut Vec<Vertex>) -> ([i32; 5], i32) {
    // All pads use the same bounded row list, two vertices per row. Keep
    // separate strips to avoid generating triangles between adjacent pads.
    vertices.clear();
    let mut first = [0; 5];
    let count = (rows.len() * 2) as i32;
    vertices.reserve(pads(drums).len() * rows.len() * 2);
    for (offset, fret) in first.iter_mut().zip(pads(drums)) {
        *offset = vertices.len() as i32;
        append_tail_strip(
            fret_x(fret, drums, false),
            rows,
            fret_color(fret, drums),
            0.,
            vertices,
        );
    }
    (first, count)
}

fn first_neck_beat(tilt: &Matrix, height: f32, time: f64, beats: &[f64]) -> usize {
    // A kick can lift the board above its usual bottom edge as the lane
    // grows in. Only clip if a two-second-old row is already below the
    // screen and older rows project farther down and closer to the eye.
    let m = &tilt.values;
    if m[5] > 0. && m[6] >= 0. && m[13] + m[5] * fret_y(-2.) > 0.5 * height + 0.001 {
        crate::instrument::first_beat(beats, time - 2.)
    } else {
        0
    }
}

impl BandSession {
    fn draw_neck(
        &mut self,
        frame: &NeckScene<'_>,
        first: usize,
        button: &Texture,
        pass: &mut Pass<'_>,
    ) -> DrawResult {
        let (time, joining, menu, lefty) = (frame.time, frame.joining, frame.menu, frame.lefty);
        let skin = pass.skin;
        let drums = self.game.drums();
        let Buffers {
            visible,
            strip,
            vertices,
        } = &mut self.buffers;
        pass.bind(&skin.board);
        self.game
            .neck_strip_from(time, frame.beats, first, vertices);
        pass.painter.bound_strip(vertices)?;
        pass.release();

        if !menu {
            let level = self.effects.brightness(0);
            bar(0., 0.01, vertices);
            pass.bar(
                Tint {
                    channels: [level, level, level, 1.],
                },
                vertices,
            )?;
            for fret in pads(drums) {
                let x = fret_x(fret, drums, lefty);
                let tap = self.effects.brightness(fret + u32::from(!drums));
                let color = self.game.fret_tint(fret, time);
                pass.button(button, x, fret_y(0.), color, tap)?;
            }
        }

        pass.painter.depth_test(true, true);
        pass.depth = true;
        let fill = self
            .effects
            .prepare_notes(&self.game, time, joining, visible);
        if fill.visible {
            fill_strip(fill.begin, fill.end, strip);
            let (first, count) = fill_lanes(drums, strip, vertices);
            let n = pads(drums).len();
            pass.painter.strips(
                pass.window,
                &skin.fill,
                vertices,
                &first[..n],
                &[count; 5][..n],
            )?;
        }

        for note in visible {
            if note.kick {
                bar(note.begin, 0.015, vertices);
                pass.bar(note.color, vertices)?;
                continue;
            }
            let x = fret_x(note.fret, drums, lefty);
            let head = &note.head;
            let scale = if head.sustain {
                let image = if note.glow {
                    &skin.bright_tail
                } else {
                    &skin.tail
                };
                pass.bind(image);
                let now = frame.output.position();
                tail(head, note.glow, now, note.whammy, strip);
                shake(strip, || crate::platform::random::draw().centered());
                tail_strip(x, strip, note.color, note.whammy, vertices);
                pass.painter.depth_test(false, false);
                pass.painter.bound_strip(vertices)?;
                pass.painter.depth_test(true, false);
                1.
            } else {
                head.scale
            };
            // A sustain keeps its texture bound through the fret model.
            pass.model(&skin.fret, x, head.y, scale, note.color)?;
            if head.sustain {
                pass.release();
            }
            if note.cap > 0. {
                let tint = Tint {
                    channels: [note.cap, note.cap, note.cap, note.cap_scale],
                };
                pass.model(&skin.cap, x, head.cap, note.cap_scale, tint)?;
            }
        }
        pass.painter.depth_test(false, false);
        pass.depth = false;

        self.effects.draw_flames(
            drums,
            lefty,
            vertices,
            || self.game.starpower() > f64::from(0.01_f32),
            |powered, batch| {
                let image = if powered {
                    &skin.power_flame
                } else {
                    &skin.flame
                };
                pass.painter.triangles(pass.window, image, batch)
            },
        )?;
        self.effects.meter(vertices);
        pass.painter.solid_triangles(pass.window, vertices)
    }
}

#[test]
fn flame_batches_keep_fret_order_and_split_when_power_expires() {
    use crate::{animation::WALL, guitar::new_effects};
    WALL.set(0);
    let mut effects = new_effects();
    let mut vertices = Vec::new();
    for drums in [false, true] {
        for fret in 0..5 {
            effects.ignite(fret);
        }
        let mut draws = Vec::new();
        let mut power_reads = 0;
        effects
            .draw_flames(
                drums,
                true,
                &mut vertices,
                || {
                    power_reads += 1;
                    power_reads <= 2
                },
                |power, batch| {
                    draws.push((
                        power,
                        batch
                            .as_chunks::<6>()
                            .0
                            .iter()
                            .map(|quad| quad[0].position[0])
                            .collect::<Vec<_>>(),
                    ));
                    Ok::<_, ()>(())
                },
            )
            .unwrap();
        assert_eq!(power_reads, pads(drums).len());
        assert_eq!(draws.len(), 2);
        let x: Vec<_> = pads(drums).map(|f| fret_x(f, drums, true) - 0.5).collect();
        assert_eq!(draws[0], (true, x[..2].to_vec()));
        assert_eq!(draws[1], (false, x[2..].to_vec()));

        WALL.set(WALL.get() + 500_000_000);
        effects
            .draw_flames(
                drums,
                false,
                &mut vertices,
                || false,
                |_, _| Err("expired flames"),
            )
            .unwrap();
    }
}

#[test]
fn clipped_neck_waits_for_a_jumping_lane_to_clear_the_screen() {
    let beats = [0., 1., 2., 3., 4., 5.];
    for height in [0.5625, 0.75] {
        let entering = display::neck_transform(height, 1.4, 0.001, -0.01);
        assert_eq!(first_neck_beat(&entering, height, 5., &beats), 0);
        for jump in [-0.01, 0.] {
            let tilt = display::neck_transform(height, 1.4, 0.25, jump);
            assert_eq!(first_neck_beat(&tilt, height, 5., &beats), 2);
            assert_eq!(first_neck_beat(&tilt, height, 0., &beats), 0);
        }
    }
}

#[test]
fn drum_fill_starts_after_the_kick_and_keeps_left_to_right_pad_colors() {
    let mut strip = vec![];
    let mut vertices = vec![];
    fill_strip(0., 1., &mut strip);
    let mut centers = vec![];
    let (first, count) = fill_lanes(true, &strip, &mut vertices);
    assert_eq!(vertices.len(), 4 * strip.len() * 2);
    assert_eq!(count as usize, 2 * strip.len());
    for (offset, fret) in first.into_iter().zip(pads(true)) {
        let start = offset as usize;
        let lane = &vertices[start..start + count as usize];
        centers.push((lane[0].position[0] + lane[1].position[0]) * 0.5);
        assert_eq!(&lane[0].color[..3], &fret_color(fret, true).channels[..3]);
    }
    assert_eq!(centers, [-1.5, -0.5, 0.5, 1.5]);
    assert_eq!(pads(false).len(), 5);
}

#[test]
fn cap_opacity_scales_brightness_once_and_neck_glow_keeps_raw_channels() {
    let color = Tint {
        channels: [0.75, 0.75, 0.75, 0.5],
    };
    assert_eq!(
        color.tint_matrix().values,
        crate::display::diagonal(0.375, 0.375, 0.375, 0.5).values
    );
    assert_eq!(
        color.glow_matrix().values,
        crate::display::diagonal(0.75, 0.75, 0.75, 0.5).values
    );
}
