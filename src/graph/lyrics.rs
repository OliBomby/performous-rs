//! Karaoke row selection, scrolling and syllable animation. Text stays in
//! the packed track until a visible row changes.
use super::types::{Layout, Line, LyricLayout, Rank, ScoreLayout, SingerPosition};
use crate::animation::Animation;
use crate::charts::types::SungNote as Note;
use std::{collections::VecDeque, ops::Range};

struct Row {
    start: usize,
    end: usize,
    expires: f64,
    long_gap: bool,
    slide_start: Option<f64>,
    fade: Animation,
}

impl Row {
    fn slide_offset(&self, time: f64) -> f64 {
        let Some(start) = self.slide_start else {
            return 0.0;
        };
        // Finish at the top before the preview takes over, even on fast lines.
        // Song time keeps the handoff continuous across frame boundaries.
        let duration = (self.expires - start).min(0.5);
        if duration <= 0.0 || time.is_nan() {
            return 0.0;
        }
        1.0 - ((time - start) / duration).clamp(0.0, 1.0)
    }
}

#[derive(Default)]
pub struct Lyrics {
    next: usize,
    last_expired: Option<f64>,
    pending: VecDeque<usize>,
    rows: VecDeque<Row>,
    display: [Line; 2],
    count: usize,
}

pub fn lyrics() -> Box<Lyrics> {
    Box::default()
}

impl Lyrics {
    pub fn reset(&mut self) {
        self.next = 0;
        self.last_expired = None;
        self.pending.clear();
        self.rows.clear();
        self.count = 0;
    }

    pub(crate) fn next_begin(&self, notes: &[Note]) -> f64 {
        notes.get(self.next).map_or(f64::NAN, |note| note.begin)
    }

    pub fn advance(&mut self, notes: &[Note], time: f64) {
        self.advance_with(notes, time, |_| Vec::new());
    }

    // Measure a phrase only once, including when its first row is previewed
    // before entering the normal four-second lookahead.
    fn plan_phrase(
        &mut self,
        notes: &[Note],
        time: f64,
        wrap: impl FnOnce(Range<usize>) -> Vec<usize>,
    ) {
        if self.pending.is_empty() {
            let start = self.next;
            let end = start + notes[start..].iter().take_while(|n| n.kind != b'-').count();
            if time <= notes[end - 1].end && end > start + 1 {
                self.pending.extend(wrap(start..end));
            }
            self.pending.push_back(end);
        }
    }

    fn advance_with(
        &mut self,
        notes: &[Note],
        time: f64,
        mut wrap: impl FnMut(Range<usize>) -> Vec<usize>,
    ) {
        // A live timing adjustment may bring back a row we already discarded.
        // Keep the current fades and wrapping for smaller corrections.
        if self.last_expired.is_some_and(|end| time <= end) {
            self.reset();
        }
        let preview = self.visible().get(1).map(|line| (line.start, line.alpha));
        self.count = 0;
        loop {
            if let Some(first) = self.rows.front()
                && time > first.expires
            {
                let expires = first.expires;
                self.last_expired = Some(expires);
                self.rows.pop_front();
                if let Some(next) = self.rows.front_mut() {
                    next.slide_start = Some(expires);
                }
                continue;
            }

            let Some(note) = notes.get(self.next) else {
                break;
            };
            if note.kind == b'-' {
                // Consecutive separators have no drawable syllables.
                self.next += 1;
                continue;
            }
            if time.is_nan() || note.begin.is_nan() || note.begin >= time + 4.0 {
                break;
            }
            let start = self.next;
            self.plan_phrase(notes, time, &mut wrap);
            let end = self.pending.pop_front().unwrap();
            self.next = end + usize::from(self.pending.is_empty() && end < notes.len());
            let alpha = preview
                .filter(|(i, _)| *i == start)
                .map_or(0., |(_, a)| f64::from(a));
            let mut fade = Animation::new(alpha, 0.6);
            fade.set_target(1.0);
            // Measure silence from the previous sung note, or song start for an intro.
            let previous_end = notes[..start]
                .iter()
                .rfind(|n| n.kind != b'-')
                .map_or(0., |n| n.end);
            self.rows.push_back(Row {
                start,
                end,
                expires: notes[end - 1].end,
                long_gap: note.begin >= previous_end + 3.,
                slide_start: None,
                fade,
            });
        }
    }

    pub fn lines(&mut self, notes: &[Note], time: f64, spacing: f32, progressive: bool) {
        self.count = 0;
        for row in &self.rows {
            let Some(line) = self.display.get_mut(self.count) else {
                break;
            };
            let Some(words) = notes.get(row.start..row.end) else {
                continue;
            };
            line.start = row.start;
            line.offset = (row.slide_offset(time) * f64::from(spacing)) as f32;
            line.first_lift_px = if self.count == 0 && row.long_gap {
                conductor_lift(words[0].begin - time)
            } else {
                0.
            };
            line.zoom.clear();
            line.zoom
                .extend(words.iter().map(|note| zoom(note, time, progressive)));
            line.alpha = row.fade.get() as f32;
            self.count += 1;
        }
    }

    #[cfg(test)]
    fn prepare_lines(
        &mut self,
        notes: &[Note],
        time: f64,
        position: SingerPosition,
        karaoke: u32,
        progressive: bool,
    ) {
        self.prepare_lines_with(
            notes,
            time,
            layout(position, karaoke),
            karaoke != 0,
            progressive,
            |_| Vec::new(),
        );
    }

    pub(crate) fn prepare_lines_with(
        &mut self,
        notes: &[Note],
        time: f64,
        layout: LyricLayout,
        preview: bool,
        progressive: bool,
        mut wrap: impl FnMut(Range<usize>) -> Vec<usize>,
    ) {
        self.advance_with(notes, time, &mut wrap);
        self.lines(notes, time, layout.spacing, progressive);
        // Keep a second line during long phrases without advancing the skip
        // cursor or leaving lyrics on screen through an instrumental break.
        if preview && self.count == 1 && self.next < notes.len() {
            self.plan_phrase(notes, time, wrap);
            let [current, next] = &mut self.display;
            next.start = self.next;
            next.alpha = current.alpha;
            next.offset = 0.;
            next.first_lift_px = 0.;
            next.zoom.clear();
            next.zoom.resize(self.pending[0] - self.next, 1.);
            self.count = 2;
        }
        let mut y = layout.y;
        for (i, line) in self.display[..self.count].iter_mut().enumerate() {
            y += line.offset;
            line.y = y;
            line.width = layout.width;
            line.current = i == 0;
            line.bottom = layout.bottom;
            y += layout.spacing;
        }
    }

    pub fn visible(&self) -> &[Line] {
        &self.display[..self.count]
    }
}

pub(super) const MAX_ZOOM: f64 = 1.1;

// Rise smoothly, hold for 90 ms, then accelerate into the first syllable.
fn conductor_lift(remaining: f64) -> f32 {
    const LEAD: f64 = 1.5;
    const PEAK: f64 = 0.37;
    const DROP: f64 = 0.28;
    const HEIGHT_PX: f64 = 4.;

    if !(0.0..LEAD).contains(&remaining) {
        return 0.;
    }
    let lift = if remaining > PEAK {
        let t = (LEAD - remaining) / (LEAD - PEAK);
        t * t * (3. - 2. * t)
    } else if remaining > DROP {
        1.
    } else {
        1. - (1. - remaining / DROP).powf(2.25)
    };
    (HEIGHT_PX * lift) as f32
}

fn zoom(note: &Note, time: f64, progressive: bool) -> f32 {
    if time < note.begin || time.is_nan() || note.begin.is_nan() {
        return 1.0;
    }
    let duration = note.end - note.begin;
    let elapsed = time - note.begin;
    if progressive && duration > 0.0 {
        (1.0 + 0.15 * elapsed / duration).min(MAX_ZOOM) as f32
    } else if time < note.end {
        (MAX_ZOOM - (MAX_ZOOM - 1.0) * elapsed / duration) as f32
    } else {
        1.0
    }
}

pub fn layout(position: SingerPosition, karaoke: u32) -> LyricLayout {
    use SingerPosition as P;
    let (y, bottom, spacing) = match position {
        P::Full if karaoke >= 2 => (0.0, false, 0.04),
        P::Top => (-0.06, false, 0.04),
        // Always leave room for the shadow so toggling it keeps both rows in place.
        P::Left | P::Right => (-0.124, true, 0.06),
        _ => (-0.094, true, 0.04),
    };
    LyricLayout {
        width: 1.,
        y,
        bottom,
        spacing,
    }
}

impl Line {
    pub fn position(&self) -> Layout {
        let mut pos = crate::textures::layout(0.);
        if self.bottom {
            pos.screen_bottom(self.y);
        } else {
            pos.center(self.y);
        }
        pos
    }
}

impl ScoreLayout {
    pub fn place_score(&self, icon: &mut Layout, score: &mut Layout) {
        if self.align_right {
            icon.right_at(self.icon_x).fixed_height(self.icon_size);
        } else {
            icon.left_at(self.icon_x).fixed_width(self.icon_size);
        }
        self.vertical(icon, self.icon_y);
        self.text(score, self.score_x, self.y, self.score_size);
    }

    pub fn place_rank(&self, rank: &mut Layout) {
        self.text(rank, self.rank_x, self.rank_y, self.rank_size);
    }

    fn text(&self, target: &mut Layout, x: f32, y: f32, height: f32) {
        if self.align_right {
            target.right_at(x);
        } else {
            target.middle(x);
        }
        target.fixed_height(height);
        self.vertical(target, y);
    }

    fn vertical(&self, target: &mut Layout, y: f32) {
        if self.center_y {
            target.center(y);
        } else {
            target.screen_top(y);
        }
    }
}

pub fn score_layout(
    position: SingerPosition,
    count: usize,
    active: usize,
    previous: f64,
    fade: f64,
) -> ScoreLayout {
    use SingerPosition as P;
    let rank = if fade <= 0.0 || fade.is_nan() {
        Rank::Hidden
    } else if previous > 0.95 {
        Rank::Perfect
    } else if previous > 0.9 {
        Rank::Excellent
    } else if previous > 0.8 {
        Rank::Great
    } else if previous > 0.6 {
        Rank::Good
    } else if previous > 0.5 {
        Rank::Ok
    } else {
        Rank::Hidden
    };
    let j = active as f32;
    let right = matches!(position, P::Top | P::Bottom);
    let (icon_x, icon_size, score_x, score_size, y) = match position {
        P::Full if count < 9 => (
            -0.5 + 0.01 + 0.125 * j,
            0.035,
            -0.425 + 0.01 + 0.125 * j,
            0.035,
            0.055,
        ),
        P::Full => (
            -0.506 + 0.01 + 0.0905 * j,
            0.028,
            -0.519 + 0.08 + 0.0905 * j,
            0.029,
            0.053,
        ),
        P::Top | P::Bottom => (0.35, 0.05, 0.45, 0.05, 0.025 + 0.05 * j),
        _ => (
            -0.5 + 0.01 + 0.25 * j,
            0.075,
            -0.35 + 0.01 + 0.25 * j,
            0.075,
            0.055,
        ),
    };
    let zoom = 3.0 / (2.0 + fade);
    ScoreLayout {
        icon_x,
        icon_y: if position == P::Full { 0.05 } else { y },
        icon_size,
        score_x,
        score_size,
        y,
        rank_x: if right {
            0.30
        } else {
            -0.350 + 0.01 + 0.25 * j
        },
        rank_y: if right { y } else { 0.11 },
        rank_size: ((if right { 0.05 } else { 0.055 }) * zoom) as f32,
        rank_alpha: (fade * 2.0).clamp(0.0, 1.0) as f32,
        rank,
        align_right: right,
        center_y: position == P::Bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    fn syllable(start: f64, end: f64) -> Note {
        Note {
            begin: start,
            end,
            ..Note::default()
        }
    }

    fn rest() -> Note {
        Note {
            kind: b'-',
            ..Note::default()
        }
    }

    #[test]
    fn lift_requires_three_seconds_since_the_last_sung_note_or_song_start() {
        let notes = [
            syllable(3., 6.),
            rest(),
            syllable(8.999, 9.5),
            rest(),
            rest(),
            syllable(12.5, 13.),
        ];
        let mut lyrics = lyrics();
        for (start, expected) in [(3., 4.), (8.999, 0.), (12.5, 4.)] {
            lyrics.prepare_lines(&notes, start - 0.3, SingerPosition::Full, 1, false);
            assert_eq!(
                lyrics.visible()[0].first_lift_px,
                expected,
                "entry at {start}"
            );
        }
        lyrics.reset();
        lyrics.prepare_lines(&[syllable(2.99, 4.)], 2.69, SingerPosition::Full, 1, false);
        assert_eq!(lyrics.visible()[0].first_lift_px, 0.);
    }

    #[test]
    fn conductor_lift_rises_holds_and_accelerates_into_the_highlight() {
        let notes = [syllable(5., 6.), syllable(6., 7.)];
        let mut lyrics = lyrics();
        for (before, expected) in [
            (1.5, 0.),
            (0.935, 2.),
            (0.37, 4.),
            (0.28, 4.),
            (0.14, 3.1591),
            (0.07, 1.9061),
            (0., 0.),
        ] {
            lyrics.prepare_lines(&notes, 5. - before, SingerPosition::Full, 0, false);
            let line = &lyrics.visible()[0];
            assert!(
                (line.first_lift_px - expected).abs() < 0.001,
                "at {before}s before entry"
            );
            assert_eq!(line.zoom, [if before == 0. { 1.1 } else { 1. }, 1.]);
        }
    }

    #[test]
    fn wrapped_rows_keep_note_indices_preview_timing_and_authored_breaks() {
        let notes = [
            rest(),
            syllable(0., 0.5),
            syllable(0.5, 1.),
            syllable(1., 2.),
            syllable(5., 6.),
            rest(),
            syllable(6., 7.),
        ];
        let mut lyrics = lyrics();
        lyrics.advance_with(&notes, 0., |row| {
            assert_eq!(row, 1..5);
            vec![3, 4]
        });
        lyrics.lines(&notes, 0., 0.04, false);
        assert_eq!(lyrics.visible()[0].zoom, [1.1, 1.0]);
        assert_eq!(lyrics.visible()[1].start, 3);
        assert_eq!(lyrics.next_begin(&notes), 5.);
        lyrics.advance_with(&notes, 1.1, |_| panic!("already measured"));
        lyrics.lines(&notes, 1.1, 0.04, false);
        assert_eq!(lyrics.visible()[0].start, 3);
        assert_eq!(lyrics.visible()[1].start, 4);
        assert_eq!(lyrics.next_begin(&notes), 6.);
        lyrics.advance_with(&notes, 2.1, |_| panic!("single note"));
        lyrics.lines(&notes, 2.1, 0.04, false);
        assert_eq!(lyrics.visible()[0].start, 4);
        assert_eq!(lyrics.visible()[1].start, 6);
        lyrics.reset();
        lyrics.advance_with(&notes, 0., |_| vec![3, 4]);
        lyrics.reset();
        lyrics.advance(&notes, 0.);
        lyrics.lines(&notes, 0., 0.04, false);
        assert_eq!(lyrics.visible()[0].zoom.len(), 4);
    }

    #[test]
    fn distant_karaoke_preview_keeps_its_wrap_and_fade_as_it_moves_up() {
        let notes = [
            syllable(0., 6.),
            rest(),
            syllable(6., 8.),
            syllable(8., 10.),
        ];
        let mut lyrics = lyrics();
        let layout = layout(SingerPosition::Full, 2);
        WALL.set(0);
        lyrics.prepare_lines_with(&notes, 0., layout, true, true, |row| {
            assert_eq!(row, 2..4);
            vec![3]
        });
        let cached = |_| panic!("already wrapped");
        WALL.set(2_000_000_000);
        lyrics.prepare_lines_with(&notes, 2., layout, true, true, cached);
        assert_eq!(lyrics.visible()[1].zoom, [1.]);
        assert_eq!(lyrics.visible()[1].alpha, 1.);
        lyrics.prepare_lines_with(&notes, 2.1, layout, true, true, cached);
        assert_eq!(lyrics.visible()[1].alpha, 1.);
        lyrics.prepare_lines_with(&notes, 6.1, layout, true, true, cached);
        assert_eq!(lyrics.visible()[0].start, 2);
        assert_eq!(lyrics.visible()[1].start, 3);
    }

    #[test]
    fn song_gap_rewinds_expired_rows_without_restarting_a_visible_fade() {
        let notes = [syllable(1., 2.), rest(), syllable(3., 4.)];
        let mut lyrics = lyrics();
        WALL.set(0);
        lyrics.prepare_lines(&notes, 1.5, SingerPosition::Full, 1, false);
        WALL.set(500_000_000);
        lyrics.prepare_lines(&notes, 1.4, SingerPosition::Full, 1, false);
        assert_eq!(lyrics.visible()[0].alpha, 0.3);
        lyrics.prepare_lines(&notes, 2.01, SingerPosition::Full, 1, false);
        assert_eq!(lyrics.visible()[0].start, 2);
        lyrics.prepare_lines(&notes, 1.91, SingerPosition::Full, 1, false);
        assert_eq!(lyrics.visible()[0].start, 0);
    }

    #[test]
    fn four_second_lookahead_and_line_expiration_are_strict() {
        let notes = [
            syllable(0.0, 1.0),
            rest(),
            syllable(2.0, 3.0),
            rest(),
            syllable(4.0, 5.0),
        ];
        let mut lyrics = lyrics();
        WALL.set(0);
        lyrics.advance(&notes, 0.0);
        assert_eq!(lyrics.next_begin(&notes), 4.0);
        WALL.set(500_000_000);
        lyrics.advance(&notes, 1.0);
        lyrics.lines(&notes, 1.0, 0.04, false);
        assert!(lyrics.next_begin(&notes).is_nan());
        assert_eq!(lyrics.visible().len(), 2);
        assert_eq!(lyrics.visible()[0].alpha, 0.3);
        assert_eq!(lyrics.visible()[0].start, 0);
        let handoff = 1.0_f64.next_up();
        lyrics.advance(&notes, handoff);
        lyrics.lines(&notes, handoff, 0.04, false);
        assert_eq!(lyrics.visible()[0].start, 2);
        assert_eq!(lyrics.visible()[0].offset, 0.04);
        assert_eq!(lyrics.visible()[1].start, 4);
        WALL.set(750_000_000);
        lyrics.lines(&notes, 1.25, 0.04, false);
        assert_eq!(lyrics.visible()[0].offset, 0.02);
        lyrics.advance(&notes, 6.0);
        assert!(lyrics.visible().is_empty());
        lyrics.reset();
        assert_eq!(lyrics.next_begin(&notes), 0.0);
    }

    #[test]
    fn bottom_rows_reserve_space_for_the_optional_shadow() {
        use SingerPosition as P;
        let notes = [syllable(0., 1.), rest(), syllable(1., 2.)];
        for (position, current, preview) in [
            (P::Full, 0.094, 0.054),
            (P::Bottom, 0.094, 0.054),
            (P::Left, 0.124, 0.064),
            (P::Right, 0.124, 0.064),
        ] {
            let mut lyrics = lyrics();
            lyrics.prepare_lines(&notes, 0., position, 1, false);
            let rows = lyrics.visible();
            assert_eq!(rows.len(), 2);
            for (row, margin) in rows.iter().zip([current, preview]) {
                let bottom_gap = 0.375 - row.position().top(0.75);
                assert!((bottom_gap - margin).abs() < 1e-6, "gap {bottom_gap}");
            }
        }
    }

    #[test]
    fn quick_lines_slide_continuously_within_one_row() {
        let notes = [
            syllable(0.0, 1.0),
            rest(),
            syllable(1.0, 1.25),
            rest(),
            syllable(1.25, 1.375),
            rest(),
            syllable(1.375, 1.75),
            rest(),
            syllable(1.75, 3.0),
        ];
        let mut lyrics = lyrics();
        let position = SingerPosition::Full;
        let spacing = layout(position, 2).spacing;
        let mut frame = |time: f64| {
            WALL.set((time * 1e9) as i64);
            lyrics.prepare_lines(&notes, time, position, 2, false);
            let rows = lyrics.visible();
            assert!((0.0..=spacing).contains(&rows[0].y), "time {time}");
            (rows[0].start, rows[0].y, rows.get(1).map(|row| row.y))
        };
        frame(0.0);
        for (start, end, index) in [(1.0, 1.25, 2), (1.25, 1.375, 4), (1.375, 1.75, 6)] {
            let (_, y, preview) = frame(start);
            assert_eq!(y, 0.0);
            let (current, y, _) = frame(start.next_up());
            assert_eq!(current, index);
            assert_eq!(Some(y), preview, "jump at {start}");
            let (_, y, preview) = frame((start + end) / 2.0);
            assert_eq!(y, spacing / 2.0, "midway through line {index}");
            assert_eq!(preview, Some(y + spacing));
        }
        // A longer line returns to the normal half-second slide.
        assert_eq!(frame(2.0), (8, spacing / 2.0, None));
        assert_eq!(frame(2.25), (8, 0.0, None));
    }

    #[test]
    fn blank_lines_and_end_of_song_are_safe() {
        let mut state = lyrics();
        assert!(state.next_begin(&[]).is_nan());
        let notes = [rest(), rest(), syllable(1.0, 2.0), rest(), rest()];
        state.advance(&notes, 1.5);
        state.lines(&notes, 1.5, 0.04, false);
        assert_eq!(state.visible().len(), 1);
        assert_eq!(state.visible()[0].start, 2);
        assert!(state.next_begin(&notes).is_nan());
        state.advance(&notes, 5.0);
        assert!(state.visible().is_empty());
    }

    #[test]
    fn zoom_modes_preserve_syllable_boundaries() {
        let note = syllable(1.0, 2.0);
        assert_eq!(zoom(&note, 0.99, false), 1.0);
        assert_eq!(zoom(&note, 1.0, false), 1.1);
        assert_eq!(zoom(&note, 1.5, false), 1.05);
        assert_eq!(zoom(&note, 2.0, false), 1.0);
        assert_eq!(zoom(&note, 1.0, true), 1.0);
        assert_eq!(zoom(&note, 1.5, true), 1.075);
        assert_eq!(zoom(&note, 2.0, true), 1.1);
        assert_eq!(zoom(&syllable(1.0, 1.0), 1.0, true), 1.0);
    }

    #[test]
    fn player_count_alignment_and_rank_thresholds() {
        use SingerPosition as P;
        let eight = score_layout(P::Full, 8, 2, 0.5, 1.0);
        let nine = score_layout(P::Full, 9, 2, 0.95, 0.25);
        assert_eq!(
            (eight.icon_size, eight.score_size, eight.rank),
            (0.035, 0.035, Rank::Hidden)
        );
        assert_eq!(
            (nine.icon_size, nine.score_size, nine.rank),
            (0.028, 0.029, Rank::Excellent)
        );
        assert_eq!((nine.icon_y, nine.y, nine.rank_alpha), (0.05, 0.053, 0.5));
        assert!(layout(P::Full, 1).bottom);
        assert!(!layout(P::Full, 2).bottom);
        assert_eq!(layout(P::Left, 0).spacing, 0.06);
        for (score, rank) in [
            (0.51, Rank::Ok),
            (0.6, Rank::Ok),
            (0.8, Rank::Good),
            (0.9, Rank::Great),
            (1.0, Rank::Perfect),
        ] {
            let result = score_layout(P::Bottom, 4, 1, score, 1.0);
            assert!(result.align_right && result.center_y);
            assert_eq!(result.rank, rank);
            assert_eq!(result.rank_y, result.y);
        }
    }
}
