//! Draw vocal staff layers in order with one wave texture binding for all
//! microphones on the same part.
use super::{
    Graph, WaveCursor, graph,
    skins::{SingerLabels, singer_labels},
    types::{DrawState, Painter, Rank, SingerPosition, StaffDraw, StaffFrame, Texture, WaveMesh},
};
use crate::graph::Image;
use crate::{
    charts::types::VocalPart,
    display::{self, types::Layer},
    playback::Singers,
    sing::types::VocalFrame,
    textures::{
        rectangle,
        types::{Layout, Uv, Vertex},
    },
};

type DrawResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) struct VocalArt {
    labels: SingerLabels,
    icon: Image,
    graph: Graph,
    cursors: Vec<WaveCursor>,
    batch: StripBatch,
    art: StaffArt,
}

struct StaffArt {
    lines: Image,
    wave: Image,
    star: Image,
    glow: Image,
    note: Image,
    highlight: Image,
    freestyle: Image,
    freestyle_highlight: Image,
    gold: Image,
    gold_highlight: Image,
}

impl VocalArt {
    pub fn load(painter: &Painter, part: &VocalPart, mode: u32) -> crate::graph::AssetResult<Self> {
        let art = StaffArt {
            lines: painter.image("notelines.svg")?,
            wave: painter.image("wave.svg")?,
            star: painter.image("star.svg")?,
            glow: painter.image("star_glow.svg")?,
            note: painter.image("notebar.svg")?,
            highlight: painter.image("notebar_hi.svg")?,
            freestyle: painter.image("notebarfs.svg")?,
            freestyle_highlight: painter.image("notebarfs_hi.svg")?,
            gold: painter.image("notebargold.svg")?,
            gold_highlight: painter.image("notebargold_hi.svg")?,
        };
        Ok(Self {
            art,
            graph: graph(part, mode),
            cursors: Vec::new(),
            batch: StripBatch::default(),
            labels: singer_labels(painter)?,
            icon: painter.image("sing_pbox.svg")?,
        })
    }

    pub fn staff(
        &mut self,
        window: &mut DrawState,
        (index, part): (usize, &VocalPart),
        singers: &Singers,
        frame: &VocalFrame,
        position: SingerPosition,
    ) -> DrawResult {
        let painter = Painter::current();
        self.graph.prepare(
            part,
            singers.highlights(index),
            frame.scene.time,
            position,
            frame.difficulty,
            painter.area(&self.art.freestyle).aspect,
        )?;
        let staff = self.graph.frame();
        if staff.alpha == 0. {
            return Ok(());
        }
        window.alpha(staff.alpha, |window| {
            self.art.notes(window, staff)?;
            if frame.pitch && !part.line.notes.is_empty() {
                let mesh = self.batch.clear();
                let order = singers.wave_order();
                self.cursors.resize(order.len(), WaveCursor::default());
                for &index in order {
                    let wave = singers.wave(index);
                    if wave.name == part.name {
                        staff.view.append_wave(
                            (&part.line.notes, &mut self.cursors[index]),
                            &wave.pitch,
                            part.tuning,
                            staff.wave_width,
                            wave.color,
                            mesh,
                        );
                    }
                }
                self.batch.draw(window, &self.art.wave)?;
            }
            self.art.stars(window, staff);
            Ok(())
        })
    }

    pub fn score(
        &mut self,
        window: &mut DrawState,
        singers: &mut Singers,
        name: &str,
        position: SingerPosition,
    ) -> DrawResult {
        let painter = Painter::current();
        singers.prepare_scores(name, position);
        for row in singers.score_rows() {
            let color = row.color;
            let layout = &row.layout;
            let score = self.labels.score(row.slot);
            score.prepare(painter, row.text.as_bytes())?;
            let mut area = painter.area(&self.icon);
            layout.place_score(&mut area, score.area());
            window.tinted(color, |window| {
                window.image_at(&self.icon, &area);
                score.draw_simple(window)
            });
            if let Some(key) = rank_text(layout.rank) {
                let rank = self.labels.ranks.prepare(painter, key, false)?;
                layout.place_rank(rank.area());
                let mut tint = color;
                tint.a = layout.rank_alpha;
                window.tinted(tint, |window| rank.draw_simple(window));
            }
        }
        Ok(())
    }
}

fn rank_text(rank: Rank) -> Option<&'static str> {
    match rank {
        Rank::Perfect => Some("Perfect"),
        Rank::Excellent => Some("Excellent"),
        Rank::Great => Some("Great"),
        Rank::Good => Some("Good"),
        Rank::Ok => Some("OK"),
        _ => None,
    }
}

// Each range starts a fresh triangle strip. Joining strips would draw
// extra triangles across rests, pitch jumps, microphones and note caps.
#[derive(Default)]
struct StripBatch {
    mesh: WaveMesh,
    first: Vec<i32>,
    counts: Vec<i32>,
}

impl StripBatch {
    fn clear(&mut self) -> &mut WaveMesh {
        self.mesh.vertices.clear();
        self.mesh.strips.clear();
        &mut self.mesh
    }

    fn ranges(&mut self) -> DrawResult {
        self.first.clear();
        self.counts.clear();
        i32::try_from(self.mesh.vertices.len())?;
        for strip in &self.mesh.strips {
            if strip.first > self.mesh.vertices.len() || strip.count > self.mesh.vertices.len() - strip.first {
                return Err("Triangle strip outside vertex buffer".into());
            }
            self.first.push(strip.first as i32);
            self.counts.push(strip.count as i32);
        }
        Ok(())
    }

    fn draw(&mut self, window: &mut DrawState, image: &Texture) -> DrawResult {
        let painter = Painter::current();
        self.ranges()?;
        painter.strips(window, image, &self.mesh.vertices, &self.first, &self.counts)
    }
}

impl Painter {
    pub(crate) fn strip(&self, window: &mut DrawState, image: &Texture, vertices: &[Vertex]) -> DrawResult {
        self.strips(window, image, vertices, &[0], &[i32::try_from(vertices.len())?])
    }
}

impl DrawState {
    fn quad(&mut self, image: &Texture, area: Layout, uv: Uv) {
        self.paint_quad(image, &area.quad(Painter::current().screen_height(), uv, false, &[]))
    }
}

impl StaffArt {
    fn notes(&self, window: &mut DrawState, frame: &StaffFrame) -> DrawResult {
        let painter = Painter::current();
        window.quad(
            &self.lines,
            rectangle(frame.x, frame.y, frame.width, frame.height),
            Uv {
                top: frame.texture_top,
                bottom: frame.texture_bottom,
                ..Uv::FULL
            },
        );
        for draw in &frame.draws {
            match draw {
                StaffDraw::Freestyle { strip, power } => {
                    let area = rectangle(strip.x, strip.y, strip.width, strip.height);
                    let mut paint = |texture: &Texture, offset: f32| {
                        let right = offset + area.aspect / painter.area(texture).aspect;
                        window.quad(
                            texture,
                            area,
                            Uv {
                                left: offset,
                                right,
                                ..Uv::FULL
                            },
                        )
                    };
                    paint(&self.freestyle, strip.offset);
                    if *power > 0. {
                        paint(&self.freestyle_highlight, fastrand::f32());
                    }
                }
                StaffDraw::Bars { golden, range, power } => {
                    let (base, highlight) = if *golden {
                        (&self.gold, &self.gold_highlight)
                    } else {
                        (&self.note, &self.highlight)
                    };
                    let bars = &frame.bars[range.clone()];
                    painter.strips(
                        window,
                        base,
                        bars.as_flattened(),
                        &frame.first[..bars.len()],
                        &frame.counts[..bars.len()],
                    )?;
                    if *power > 0. {
                        window.alpha(*power, |window| painter.strip(window, highlight, &bars[bars.len() - 1]))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn stars(&self, window: &mut DrawState, frame: &StaffFrame) {
        for award in &frame.stars {
            let star = &award.star;
            let transform = display::star_transform(star.x, star.y, star.rotation);
            window.transformed(Layer::Model, &transform, |window| {
                let size = star.zoom * 1.2;
                window.tinted(award.color, |window| {
                    window.quad(&self.glow, rectangle(0., 0., size, size), Uv::FULL)
                });
                window.quad(&self.star, rectangle(0., 0., star.zoom, star.zoom), Uv::FULL)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        charts::types::SungNote,
        graph::{
            project,
            types::{Pitch, WaveMesh},
        },
        vocals::types::StarColor,
    };

    use super::StripBatch;
    use crate::graph::{WaveCursor, types::Strip};

    #[test]
    fn pitch_gaps_keep_their_offsets_and_invalid_ranges_never_reach_gl() {
        let mut batch = StripBatch::default();
        let mesh = batch.clear();
        mesh.vertices.resize(17, Default::default());
        mesh.strips.push(Strip { first: 1, count: 6 });
        mesh.strips.push(Strip { first: 10, count: 7 });
        batch.ranges().unwrap();
        assert_eq!(batch.first, [1, 10]);
        assert_eq!(batch.counts, [6, 7]);
        batch.mesh.strips[1].count = usize::MAX;
        assert!(batch.ranges().is_err());
        batch.mesh.strips[1].first = usize::MAX;
        assert!(batch.ranges().is_err());
        batch.clear();
        batch.ranges().unwrap();
        assert!(batch.first.is_empty() && batch.counts.is_empty());
    }

    #[test]
    fn pitch_cursor_preserves_vertices_after_silence_rewind_and_overlapping_notes() {
        let notes: Vec<_> = (0..4096)
            .map(|i| SungNote {
                begin: i as f64 * 0.125,
                end: i as f64 * 0.125 + if i % 23 == 0 { 0.5 } else { 0.0625 },
                pitch: (60 + i % 13) as f32,
                kind: if i % 11 == 0 { b'-' } else { b':' },
                ..Default::default()
            })
            .collect();
        let pitch: Vec<_> = (0..52000)
            .map(|i| Pitch {
                frequency: if i % 157 < 3 { f64::NAN } else { 440. },
                db: -20.,
            })
            .collect();
        let color = StarColor {
            r: 0.2,
            g: 0.3,
            b: 0.4,
            a: 1.,
        };
        let mut cursor = WaveCursor::default();
        for end in [49000, 49001, 49005, 49009, 174, 178, 899, 52000] {
            let time = end as f64 * 0.01;
            let view = project(time, 72., 60., 0.5, 0., 0.);
            let mut reference = WaveMesh::default();
            view.wave(&notes, &pitch[..end], 440., 0.5, color, &mut reference);
            let mut live = WaveMesh::default();
            view.append_wave((&notes, &mut cursor), &pitch[..end], 440., 0.5, color, &mut live);
            assert_eq!(live.vertices.len(), reference.vertices.len());
            for (a, b) in live.vertices.iter().zip(&reference.vertices) {
                assert_eq!(a.position.map(f32::to_bits), b.position.map(f32::to_bits));
                assert_eq!(a.uv.map(f32::to_bits), b.uv.map(f32::to_bits));
            }
            assert!(
                live.strips
                    .iter()
                    .map(|s| (s.first, s.count))
                    .eq(reference.strips.iter().map(|s| (s.first, s.count)))
            );
            if time >= 490. {
                assert!(cursor.first > 3800);
            }
        }
    }

    #[test]
    fn pitch_strips_do_not_join_across_microphones() {
        let view = project(0.06, 72., 60., 0.5, 0., 0.);
        let notes = [SungNote {
            pitch: 69.,
            end: 1.,
            kind: b':',
            ..Default::default()
        }];
        let pitch = [Pitch {
            frequency: 440.,
            db: -20.,
        }; 6];
        let mut mesh = WaveMesh::default();
        for r in [0.2, 0.8] {
            view.append_wave(
                (&notes, &mut WaveCursor::default()),
                &pitch,
                440.,
                0.5,
                StarColor { r, g: 0., b: 1., a: 1. },
                &mut mesh,
            );
        }
        assert_eq!(mesh.strips.len(), 2);
        let first = &mesh.strips[0];
        let second = &mesh.strips[1];
        assert_eq!(first.first + first.count, second.first);
        assert_eq!(second.first + second.count, mesh.vertices.len());
        assert_eq!(mesh.vertices[first.first].color[0], 0.2);
        assert_eq!(mesh.vertices[second.first].color[0], 0.8);
    }
}
