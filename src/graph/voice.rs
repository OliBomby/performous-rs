//! Draw vocal staff layers in order with one wave texture binding for all
//! microphones on the same part.
use super::{
    Graph, WaveCursor,
    ffi::{
        DrawState, PaintedBar, Painter, Rank, SingerPosition, StaffFrame, Strip, Style, Texture,
        WaveMesh,
    },
    graph,
    skins::{SingerLabels, singer_labels},
};
use crate::graph::Image;
use crate::{
    charts::ffi::VocalPart,
    display::{self, ffi::Layer},
    playback::Singers,
    sing::ffi::VocalFrame,
    textures::{
        ffi::{Layout, Uv, Vertex},
        rectangle,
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
        painter: &Painter,
        window: &mut DrawState,
        (index, part): (usize, &VocalPart),
        singers: &Singers,
        frame: &VocalFrame,
        position: SingerPosition,
    ) -> DrawResult {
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
        painter.alpha(window, staff.alpha, |window| {
            self.art.notes(painter, window, staff, &mut self.batch)?;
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
                self.batch.draw(painter, window, &self.art.wave)?;
            }
            self.art.stars(painter, window, staff)?;
            Ok::<_, Box<dyn std::error::Error>>(())
        })?;
        Ok(())
    }

    pub fn score(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        singers: &mut Singers,
        name: &str,
        position: SingerPosition,
    ) -> DrawResult {
        singers.prepare_scores(name, position);
        for row in singers.score_rows() {
            let color = row.color;
            let layout = &row.layout;
            let score = self.labels.score(row.slot);
            score.prepare(painter, row.text.as_bytes())?;
            let mut area = painter.area(&self.icon);
            layout.place_score(&mut area, score.area());
            painter.tinted(window, color, |window| {
                painter.image_at(window, &self.icon, &area)?;
                score.draw_simple(painter, window)
            })?;
            if let Some(key) = rank_text(layout.rank) {
                let rank = self.labels.ranks.prepare(painter, key, false)?;
                layout.place_rank(rank.area());
                let mut tint = color;
                tint.a = layout.rank_alpha;
                painter.tinted(window, tint, |window| rank.draw_simple(painter, window))?;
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

    fn bars(&mut self, notes: &[PaintedBar]) {
        let mesh = self.clear();
        for note in notes {
            let vertices = &note.bar.vertices;
            mesh.strips.push(Strip {
                first: mesh.vertices.len(),
                count: vertices.len(),
            });
            mesh.vertices.extend_from_slice(vertices);
        }
    }

    fn ranges(&mut self) -> DrawResult {
        self.first.clear();
        self.counts.clear();
        i32::try_from(self.mesh.vertices.len())?;
        for strip in &self.mesh.strips {
            if strip.first > self.mesh.vertices.len()
                || strip.count > self.mesh.vertices.len() - strip.first
            {
                return Err("Triangle strip outside vertex buffer".into());
            }
            self.first.push(strip.first as i32);
            self.counts.push(strip.count as i32);
        }
        Ok(())
    }

    fn draw(&mut self, painter: &Painter, window: &mut DrawState, image: &Texture) -> DrawResult {
        self.ranges()?;
        Ok(painter.strips(
            window,
            image,
            &self.mesh.vertices,
            &self.first,
            &self.counts,
        )?)
    }
}

// A highlight must be painted immediately after its base. Freestyle
// notes have individual UV offsets and consume the shared random stream.
fn same_run(a: &PaintedBar, b: &PaintedBar) -> bool {
    a.style == b.style && a.style != Style::Freestyle && a.power <= 0.
}

impl Painter {
    pub(crate) fn strip(
        &self,
        window: &mut DrawState,
        image: &Texture,
        vertices: &[Vertex],
    ) -> DrawResult {
        Ok(self.strips(
            window,
            image,
            vertices,
            &[0],
            &[i32::try_from(vertices.len())?],
        )?)
    }

    fn quad(
        &self,
        window: &mut DrawState,
        image: &Texture,
        area: Layout,
        uv: Uv,
    ) -> Result<(), crate::HostError> {
        self.paint_quad(
            window,
            image,
            &area.quad(self.screen_height(), uv, false, &[]),
        )
    }
}

impl StaffArt {
    fn notes(
        &self,
        painter: &Painter,
        window: &mut DrawState,
        frame: &StaffFrame,
        batch: &mut StripBatch,
    ) -> DrawResult {
        painter.quad(
            window,
            &self.lines,
            rectangle(frame.x, frame.y, frame.width, frame.height),
            Uv {
                top: frame.texture_top,
                bottom: frame.texture_bottom,
                ..Uv::FULL
            },
        )?;
        for run in frame.bars.chunk_by(same_run) {
            let item = &run[run.len() - 1];
            if item.style == Style::Freestyle {
                let strip = &item.strip;
                let area = rectangle(strip.x, strip.y, strip.width, strip.height);
                let mut paint = |texture: &Texture, offset: f32| {
                    let right = offset + area.aspect / painter.area(texture).aspect;
                    painter.quad(
                        window,
                        texture,
                        area,
                        Uv {
                            left: offset,
                            right,
                            ..Uv::FULL
                        },
                    )
                };
                paint(&self.freestyle, strip.offset)?;
                if item.power > 0. {
                    paint(
                        &self.freestyle_highlight,
                        crate::platform::random::draw().unit() as f32,
                    )?;
                }
                continue;
            }
            let (base, highlight) = if item.style == Style::Golden {
                (&self.gold, &self.gold_highlight)
            } else {
                (&self.note, &self.highlight)
            };
            let vertices = &item.bar.vertices;
            if run.len() == 1 {
                painter.strip(window, base, vertices)?;
            } else {
                batch.bars(run);
                batch.draw(painter, window, base)?;
            }
            if item.power > 0. {
                painter.alpha(window, item.power, |window| {
                    painter.strip(window, highlight, vertices)
                })?;
            }
        }
        Ok(())
    }

    fn stars(
        &self,
        painter: &Painter,
        window: &mut DrawState,
        frame: &StaffFrame,
    ) -> Result<(), crate::HostError> {
        for award in &frame.stars {
            let star = &award.star;
            let transform = display::star_transform(star.x, star.y, star.rotation);
            painter.transformed(window, Layer::Model, &transform, |window| {
                let size = star.zoom * 1.2;
                painter.tinted(window, award.color, |window| {
                    painter.quad(window, &self.glow, rectangle(0., 0., size, size), Uv::FULL)
                })?;
                painter.quad(
                    window,
                    &self.star,
                    rectangle(0., 0., star.zoom, star.zoom),
                    Uv::FULL,
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        charts::ffi::SungNote,
        graph::{
            ffi::{Pitch, WaveMesh},
            project,
        },
        vocals::ffi::StarColor,
    };

    use super::{PaintedBar, Strip, StripBatch, Style, same_run};
    use crate::graph::WaveCursor;

    #[test]
    fn texture_changes_highlights_and_freestyle_end_a_note_batch() {
        let bar = |style, power, x| {
            let mut item = PaintedBar {
                style,
                power,
                bar: Default::default(),
                strip: Default::default(),
            };
            item.bar.vertices[0].position[0] = x;
            item
        };
        let notes = [
            bar(Style::Normal, 0., 1.),
            bar(Style::Normal, 0.6, 2.),
            bar(Style::Normal, 0., 3.),
            bar(Style::Golden, 0., 4.),
            bar(Style::Golden, 0., 5.),
            bar(Style::Freestyle, 0., 6.),
            bar(Style::Freestyle, 1., 7.),
        ];
        let groups: Vec<_> = notes.chunk_by(same_run).collect();
        assert_eq!(
            groups.iter().map(|g| g.len()).collect::<Vec<_>>(),
            [2, 1, 2, 1, 1]
        );
        let mut batch = StripBatch::default();
        for group in groups {
            batch.bars(group);
            batch.ranges().unwrap();
            assert_eq!(batch.first.len(), group.len());
            assert_eq!(batch.counts.len(), group.len());
            for (i, note) in group.iter().enumerate() {
                let start = batch.first[i] as usize;
                assert_eq!(start, i * 8);
                assert_eq!(batch.counts[i], 8);
                assert_eq!(
                    batch.mesh.vertices[start].position,
                    note.bar.vertices[0].position
                );
            }
        }
    }

    #[test]
    fn pitch_gaps_keep_their_offsets_and_invalid_ranges_never_reach_gl() {
        let mut batch = StripBatch::default();
        let mesh = batch.clear();
        mesh.vertices.resize(17, Default::default());
        mesh.strips.push(Strip { first: 1, count: 6 });
        mesh.strips.push(Strip {
            first: 10,
            count: 7,
        });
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
            view.append_wave(
                (&notes, &mut cursor),
                &pitch[..end],
                440.,
                0.5,
                color,
                &mut live,
            );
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
                StarColor {
                    r,
                    g: 0.,
                    b: 1.,
                    a: 1.,
                },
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
