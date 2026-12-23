//! The render thread drains completed scoring ticks in microphone order.
//! Players refer to the chosen part by index. Several can sing the same part.
use crate::animation::Animation;
use crate::charts::types::VocalParts;
use crate::graph::{
    score_layout,
    types::{Pitch, ScoreLayout, SingerPosition},
};
use crate::scores::{active, types::Category};
use crate::vocals::{
    Session,
    types::{Feedback, Highlight, Highlights, StarColor, Updates},
};

pub(crate) const MAX_ANALYZERS: usize = 11;

const PALETTE: [(&str, [f32; 3]); MAX_ANALYZERS] = [
    ("blue", [0., 43.75 / 255., 1.]),
    ("red", [1., 0., 0.]),
    ("green", [0., 1., 0.]),
    ("yellow", [1., 1., 0.]),
    ("fuchsia", [1., 0.06, 127. / 255.]),
    ("orange", [1., 52. / 255., 0.]),
    ("purple", [63. / 255., 0., 1.]),
    ("aqua", [0., 1., 1.]),
    ("white", [1.; 3]),
    ("gray", [24. / 255.; 3]),
    ("black", [3. / 255.; 3]),
];

pub(crate) fn mic_names() -> Vec<String> {
    PALETTE.iter().map(|(name, _)| (*name).into()).collect()
}

pub(crate) fn mic_color(name: &str) -> StarColor {
    let [r, g, b] = PALETTE
        .iter()
        .find(|(key, _)| *key == name)
        .map_or([0.5; 3], |(_, color)| *color);
    StarColor { r, g, b, a: 1. }
}

struct Live {
    session: Box<Session>,
    worker: crate::audio::Worker,
}

impl Live {
    fn stop(&mut self) {
        if !self.worker.stop() {
            use crate::logging::{
                record,
                types::{Level, System},
            };
            record(
                System::Singing,
                Level::Error,
                b"Singing engine stopped unexpectedly",
            );
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) struct ScoreRow {
    pub slot: usize,
    pub color: StarColor,
    score: u32,
    pub text: String,
    pub layout: ScoreLayout,
}

pub(crate) struct Wave {
    pub name: String,
    pub color: StarColor,
    pub pitch: Vec<Pitch>,
}

struct Player {
    part: usize,
    wave: Wave,
    feedback: Feedback,
    flash: Animation,
}

impl Player {
    fn score(&self) -> u32 {
        crate::instrument::displayed_score(self.feedback.score, 10_000.)
    }
}

#[derive(Default)]
pub struct Singers {
    live: Option<Live>,
    players: Vec<Player>,
    order: Vec<usize>,
    rows: Vec<ScoreRow>,
    active_rows: usize,
    updates: Updates,
    // One feedback stream per chart part, even with multiple microphones.
    // Unselected parts need no per-note storage.
    highlights: Vec<Highlights>,
}

pub fn singers() -> Box<Singers> {
    Box::default()
}

impl Singers {
    pub fn select_parts(
        &mut self,
        stage: &mut crate::sing::Stage,
        vocals: &VocalParts,
    ) -> crate::sing::types::Voices {
        self.clear();
        let mut voices = stage.start_parts(vocals);
        for &index in &voices.visible {
            let track = vocals.track(usize::from(index));
            if !voices.layout_names.is_empty() {
                voices.layout_names.push_str(", ");
            }
            voices.layout_names.push_str(&track.name);
        }
        voices
    }

    pub(crate) fn start_scoring(
        &mut self,
        inputs: &super::Inputs,
        vocals: &VocalParts,
        selected: &[u16],
        output: &super::Output,
    ) -> std::io::Result<()> {
        if inputs.count() != selected.len() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Engine requires the same number of vocal tracks as there are analyzers.",
            ));
        }
        self.clear();
        let mut live = Live {
            session: Session::for_parts(vocals, selected),
            worker: crate::audio::Worker::default(),
        };
        for (i, &part) in selected.iter().enumerate() {
            let first = !selected[..i].contains(&part);
            let tuning = self.add_player(vocals, part, mic_color(inputs.name(i)), first);
            live.worker.listen(inputs.mic(i), tuning);
        }
        live.worker.start(&live.session, output)?;
        self.live = Some(live);
        Ok(())
    }

    /// The render thread owns every pitch history, highlight and wave.
    /// On the last frame join the worker before draining the final ticks.
    pub(crate) fn update_scoring(&mut self, finish: bool) {
        let Some(live) = &mut self.live else {
            return;
        };
        if finish {
            live.stop();
        }
        live.session.receive(&mut self.updates);
        if finish {
            self.live = None;
        }
        self.apply_updates();
    }

    pub fn clear(&mut self) {
        self.live = None;
        self.players.clear();
        self.highlights.clear();
        self.order.clear();
        self.rows.clear();
        self.active_rows = 0;
        self.updates = Updates::default();
    }

    pub fn join(
        &mut self,
        session: &mut Session,
        vocals: &VocalParts,
        part: u16,
        color: StarColor,
    ) -> f64 {
        let track = vocals.track(usize::from(part));
        session.add_voice(&track.line.notes, track.factor, track.end);
        self.add_player(vocals, part, color, true)
    }

    fn add_player(
        &mut self,
        vocals: &VocalParts,
        part: u16,
        color: StarColor,
        reset_power: bool,
    ) -> f64 {
        let part = usize::from(part).min(vocals.tracks.len());
        let track = vocals.track(part);
        if self.highlights.len() <= part {
            self.highlights.resize_with(part + 1, Highlights::default);
        }
        if reset_power {
            self.highlights[part].reset_power(track.line.notes.len());
        }
        self.order.push(self.players.len());
        self.players.push(Player {
            part,
            wave: Wave {
                color,
                name: track.name.clone(),
                pitch: Vec::new(),
            },
            feedback: Feedback {
                score: 0.,
                previous_line: -1.,
                flash: false,
                activity: 0,
            },
            flash: Animation::new(0.0, 2.0),
        });
        track.tuning
    }

    pub(crate) fn highlights(&self, part: usize) -> &[Highlight] {
        self.highlights
            .get(part)
            .map_or(&[], |lights| &lights.notes)
    }

    fn apply_updates(&mut self) {
        let mut begin = 0;
        for frame in &self.updates.frames {
            let player = &mut self.players[frame.player];
            player.wave.pitch.push(Pitch {
                frequency: frame.frequency,
                db: frame.db,
            });
            player.feedback = frame.feedback;
            if frame.feedback.flash {
                player.flash.restart(1.);
            }
            self.highlights[player.part].apply(
                &self.updates.lights[begin..frame.light_end],
                player.wave.color,
            );
            begin = frame.light_end;
        }
        if !self.updates.frames.is_empty() {
            self.sort_waves();
        }
    }

    fn sort_waves(&mut self) {
        // Match a stable sort from microphone order even after a lead change.
        let players = &self.players;
        self.order.sort_unstable_by(|&a, &b| {
            players[a]
                .feedback
                .score
                .partial_cmp(&players[b].feedback.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(&b))
        });
    }

    pub fn wave_order(&self) -> &[usize] {
        &self.order
    }

    pub(crate) fn wave(&self, player: usize) -> &Wave {
        &self.players[player].wave
    }

    pub(crate) fn prepare_scores(&mut self, name: &str, position: SingerPosition) {
        use std::fmt::Write;
        let mut active = 0;
        for (index, player) in self.players.iter().enumerate() {
            if name != player.wave.name || player.feedback.activity == 0 {
                continue;
            }
            let mut color = player.wave.color;
            color.a = (f64::from(player.feedback.activity) / 300.) as f32;
            let layout = score_layout(
                position,
                self.players.len(),
                active,
                player.feedback.previous_line,
                player.flash.get(),
            );
            // Layout follows active singers, while each microphone keeps
            // its own digits when another singer goes quiet or comes back.
            let slot = index;
            let score = player.score();
            if let Some(row) = self.rows.get_mut(active) {
                row.slot = slot;
                row.color = color;
                row.layout = layout;
                if row.score != score {
                    row.score = score;
                    row.text.clear();
                    write!(row.text, "{score:04}").expect("writing to a String");
                }
            } else {
                self.rows.push(ScoreRow {
                    slot,
                    color,
                    layout,
                    score,
                    text: format!("{score:04}"),
                });
            }
            active += 1;
        }
        // Duets visit each part on every frame, including silent parts.
        // Keep the high-water mark of text buffers until the song ends.
        self.active_rows = active;
    }

    pub(crate) fn score_rows(&self) -> &[ScoreRow] {
        &self.rows[..self.active_rows]
    }

    pub(crate) fn finish(&mut self) -> impl ExactSizeIterator<Item = (u32, StarColor)> {
        self.players
            .retain(|p| active(p.score(), Category::Singing));
        self.order.clear();
        self.order.extend(0..self.players.len());
        self.sort_waves();
        self.players.iter().map(|p| (p.score(), p.wave.color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        charts::{types::SungNote, vocal_part, vocal_parts},
        vocals::{new_session, types::Reading},
    };

    #[test]
    fn perfect_vocal_score_survives_accumulation_roundoff() {
        for end in [0.75, 1.005] {
            let mut parts = vocal_parts(0);
            let mut track = vocal_part("Vocals", "Choir");
            track.end = end;
            track.factor = 1. / end;
            track.line.notes.push(SungNote {
                pitch: 69.,
                kind: b':',
                end,
                ..Default::default()
            });
            parts.insert(track);
            let mut players = singers();
            let mut session = new_session();
            players.join(&mut session, &parts, 0, mic_color("red"));
            let hit = Reading {
                detected: true,
                pitch: 69.,
                frequency: 440.,
                db: -15.,
            };
            for _ in 0..101 {
                session.record(&[hit], 1);
            }
            session.receive(&mut players.updates);
            players.apply_updates();
            assert_eq!(players.finish().next().unwrap().0, 10_000, "end {end}");
        }
    }

    #[test]
    fn score_textures_keep_distinct_microphones_when_activity_changes() {
        let mut parts = vocal_parts(0);
        parts.insert(vocal_part("Vocals", "Choir"));
        let mut singers = singers();
        for (index, (name, _)) in PALETTE.iter().enumerate() {
            singers.add_player(&parts, 0, mic_color(name), index == 0);
            let player = &mut singers.players[index];
            player.feedback.activity = 300;
            player.feedback.score = index as f64 / 16.;
        }
        singers.prepare_scores("Choir", SingerPosition::Full);
        assert_eq!(singers.score_rows().len(), MAX_ANALYZERS);
        for (index, row) in singers.score_rows().iter().enumerate() {
            assert_eq!(row.text, format!("{:04}", index * 625));
            assert_eq!(row.slot, index);
        }
        singers.players[0].feedback.activity = 0;
        singers.prepare_scores("Choir", SingerPosition::Full);
        let rows = singers.score_rows();
        assert_eq!(rows.len(), MAX_ANALYZERS - 1);
        assert_eq!(rows[3].slot, 4);
        assert_eq!(rows[3].text, "2500");
        assert_eq!(
            rows[3].layout.score_x,
            score_layout(SingerPosition::Full, MAX_ANALYZERS, 3, 0., 0.).score_x
        );
    }

    #[test]
    fn shared_parts_keep_mic_order_for_equal_scores_and_stars() {
        let mut parts = vocal_parts(0);
        let mut lead = vocal_part("Vocals", "Écho");
        lead.end = 0.02;
        lead.factor = 50.;
        lead.line.notes.push(SungNote {
            pitch: 60.,
            end: 0.02,
            kind: b':',
            ..Default::default()
        });
        parts.insert(lead);
        let session = Session::for_parts(&parts, &[0, 0, 0]);
        let mut players = singers();
        let red = StarColor {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        };
        let blue = StarColor {
            r: 0.,
            g: 0.,
            b: 1.,
            a: 1.,
        };
        let green = StarColor {
            r: 0.,
            g: 1.,
            b: 0.,
            a: 1.,
        };
        for (i, color) in [red, green, blue].into_iter().enumerate() {
            players.add_player(&parts, 0, color, i == 0);
        }
        let hit = Reading {
            detected: true,
            pitch: 60.,
            frequency: 261.63,
            db: -15.,
        };
        let miss = Reading {
            pitch: 64.,
            frequency: 329.63,
            ..hit
        };
        for _ in 0..2 {
            session.record(&[hit, miss, hit], 0);
        }
        session.receive(&mut players.updates);
        players.apply_updates();
        assert_eq!(players.wave_order(), [1, 0, 2]);
        assert_eq!(players.highlights(0)[0].stars, [red, blue]);
        assert_eq!(players.wave(1).pitch[1].frequency, 329.63);
        players.prepare_scores("Écho", SingerPosition::Full);
        let rows = players.score_rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text, "10000");
        assert_eq!(rows[1].text, "0000");
        assert_eq!(rows[2].slot, 2);
        players.prepare_scores("Other", SingerPosition::Full);
        assert!(players.score_rows().is_empty());
        assert_eq!(
            players.rows.len(),
            3,
            "keep text buffers for the next vocal view"
        );
        let score = players.players[0].feedback.score;
        players.players[0].feedback.score = 0.0007;
        players.prepare_scores("Écho", SingerPosition::Full);
        assert_eq!(players.score_rows()[0].text, "0007");
        players.players[0].feedback.score = score;
        let results: Vec<_> = players.finish().collect();
        assert_eq!(results.len(), 2);
        assert_eq!(results[1].1, blue);
        assert_eq!(players.wave_order(), [0, 1]);
        players.clear();
        assert!(players.wave_order().is_empty());
        assert!(players.highlights(0).is_empty());
        // Replay the very same chart. The first take must not leak stars.
        let mut next = new_session();
        players.join(&mut next, &parts, 0, red);
        assert!(players.highlights(0)[0].stars.is_empty());
        assert_eq!(players.highlights(0)[0].power, 0.);
        assert!(players.highlights(1).is_empty());
    }

    #[test]
    fn assignment_must_match_mics_and_restart_replaces_the_session() {
        use crate::devices::types::{Mic, Routing};
        use crate::playback::{capture, inputs, output};
        let mut inputs = inputs();
        inputs
            .connect(
                &mut capture(2),
                0,
                48000.,
                &Routing {
                    playback: false,
                    mics: ["blue", "custom"]
                        .into_iter()
                        .enumerate()
                        .map(|(channel, name)| Mic {
                            channel,
                            name: name.into(),
                        })
                        .collect(),
                },
            )
            .unwrap();
        let mut parts = vocal_parts(0);
        parts.insert(vocal_part("A", "Lead"));
        parts.insert(vocal_part("B", "Second"));
        let output = output();
        let mut singers = singers();
        assert!(
            singers
                .start_scoring(&inputs, &parts, &[0], &output)
                .is_err()
        );
        assert!(singers.wave_order().is_empty());
        for selected in [[1, 0], [0, 0]] {
            singers
                .start_scoring(&inputs, &parts, &selected, &output)
                .unwrap();
            assert_eq!(singers.wave_order(), [0, 1]);
            assert_eq!(singers.wave(0).color, mic_color("blue"));
            assert_eq!(singers.wave(1).color, mic_color("custom"));
            assert_eq!(
                singers.wave(0).name,
                if selected[0] == 1 { "Second" } else { "Lead" }
            );
            singers.update_scoring(false);
            singers.update_scoring(true);
            assert!(singers.live.is_none());
            singers.update_scoring(true);
        }
        singers
            .start_scoring(&inputs, &parts, &[1, 0], &output)
            .unwrap();
        singers.clear();
        assert!(singers.live.is_none());
        assert!(singers.wave_order().is_empty());
    }

    #[test]
    fn microphone_palette_has_all_native_names_and_default_color() {
        assert_eq!(
            mic_names(),
            [
                "blue", "red", "green", "yellow", "fuchsia", "orange", "purple", "aqua", "white",
                "gray", "black"
            ]
        );
        for (name, [r, g, b]) in [
            ("blue", [0., 43.75 / 255., 1.]),
            ("red", [1., 0., 0.]),
            ("white", [1.; 3]),
            ("black", [3. / 255.; 3]),
            ("unknown", [0.5; 3]),
        ] {
            assert_eq!(mic_color(name), StarColor { r, g, b, a: 1. });
        }
    }
}
