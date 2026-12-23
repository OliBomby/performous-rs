//! Fretboard geometry, in the same precision as the shader inputs.
use super::{
    FUTURE, Guitar, PAST, WINDOW,
    types::{Head, NeckBeat, Span},
};

const SCALE: f32 = 25.0;
const HALF: f32 = 0.5;
const TEXTURE_STEP: f32 = -0.5;

pub struct Fret {
    pub chord: usize,
    pub fret: u32,
    pub begin: f32,
    pub end: f32,
    pub release: f64,
    pub tap: bool,
}

impl Guitar {
    pub(super) fn visible_fill(&self, time: f64) -> Option<Span> {
        self.fill_span()
            .filter(|s| s.begin - time <= f64::from(FUTURE))
    }

    pub fn visible(&self, time: f64, out: &mut Vec<Fret>) {
        out.clear();
        self.visit_visible(time, |note| out.push(note));
    }

    pub(super) fn visit_visible(&self, time: f64, mut emit: impl FnMut(Fret)) {
        if !time.is_finite() {
            return;
        }
        let fill = self.visible_fill(time);
        for (index, c) in self
            .chart
            .chords
            .iter()
            .enumerate()
            .skip(self.first_visible)
        {
            let begin = (c.begin - time) as f32;
            if begin > FUTURE {
                break;
            }
            let end = if self.mode.drums {
                begin
            } else {
                (c.end - time) as f32
            };
            let rewind = f64::from(begin) > WINDOW;
            if end < PAST
                || c.passed
                || (rewind && c.status > 0)
                || fill.is_some_and(|s| c.begin >= s.begin - WINDOW && c.begin <= s.end + WINDOW)
            {
                continue;
            }
            for (fret, &active) in c.fret.iter().enumerate() {
                let released = c.releases[fret] > 0.0;
                if !active || (rewind && released) {
                    continue;
                }
                emit(Fret {
                    chord: index,
                    fret: fret as u32,
                    begin,
                    end: end.min(FUTURE),
                    tap: if self.mode.drums {
                        c.cymbal[fret]
                    } else {
                        c.tappable
                    },
                    release: if released {
                        c.releases[fret] - time
                    } else {
                        f64::NAN
                    },
                });
            }
        }
    }
}

pub fn fret_y(time: f32) -> f32 {
    -SCALE * (time - PAST) / (FUTURE - PAST)
}

pub(crate) fn fret_alpha(time: f32) -> f32 {
    let a = (1.0 - f64::from(time / FUTURE)).clamp(0.0, 1.0) as f32;
    a.powf(0.8)
}

pub fn neck_beats(time: f64, beats: &[f64], out: &mut Vec<NeckBeat>) {
    out.clear();
    visit_beats(time, beats, 0, |beat| out.push(beat));
}

pub(super) fn visit_beats(time: f64, beats: &[f64], first: usize, mut emit: impl FnMut(NeckBeat)) {
    // Solo tint uses the start of the segment, including the first one
    // left after clipping. Preserve the subtraction's rounding to f32.
    let mut begin = if first == 0 {
        0.0
    } else {
        (beats[first - 1] - time) as f32
    };
    let mut texture = crate::instrument::beat_texture(first, TEXTURE_STEP);
    for beat in &beats[first..] {
        let mut end = (*beat - time) as f32;
        if end > FUTURE {
            texture -= TEXTURE_STEP * (end - FUTURE) / (end - begin);
            end = FUTURE;
        }
        emit(NeckBeat {
            time: time + f64::from(begin),
            y: fret_y(end),
            texture,
            alpha: fret_alpha(end),
        });
        if end.is_nan() || end >= FUTURE {
            break;
        }
        begin = end;
        texture += TEXTURE_STEP;
    }
}

pub fn head(begin: f64, end: f64, hit: bool, animation: f64, release: f64) -> Head {
    let y = fret_y(begin as f32);
    let mut y = if hit || animation > 0.0 {
        fret_y(0.0).min(y)
    } else {
        y
    };
    let mut last = fret_y(end as f32);
    let sustain = y - 2.0 * HALF >= last;
    let mut alpha = (fret_alpha(begin as f32) * 2.0).clamp(0.0, 1.0);
    let mut scale = 1.0;
    if sustain {
        if end - release > 0.1 {
            y = fret_y(release as f32);
        }
        last = last.min(y - 3.0 * HALF);
    } else if animation > 0.0 && end <= WINDOW {
        scale = (1.0 - animation) as f32;
        alpha = scale;
    }
    Head {
        y: if sustain { (y + HALF) - HALF } else { y },
        cap: y,
        end: last,
        alpha,
        scale,
        sustain,
    }
}

pub struct TailRow {
    pub y: f32,
    pub alpha: f32,
    pub texture: f32,
    pub shake: bool,
    pub noise: [f32; 2],
}

pub(crate) fn shake(rows: &mut [TailRow], mut sample: impl FnMut() -> f32) {
    for row in rows.iter_mut().filter(|row| row.shake) {
        row.noise = [sample(), sample()];
    }
}

fn row(y: f32, texture: f32, shake: bool) -> TailRow {
    TailRow {
        y,
        texture,
        alpha: fret_alpha(PAST - y / SCALE * (FUTURE - PAST)),
        shake,
        noise: [0.; 2],
    }
}

// Even a malformed time range must terminate if the next subtraction rounds
// back to the same float. Ordinary holds span at most a few dozen rows.
const MAX_ROWS: usize = 65536;

pub fn tail(head: &Head, glow: bool, time: f64, whammy: f32, out: &mut Vec<TailRow>) {
    out.clear();
    if !head.sustain {
        return;
    }
    let texture = |y: f32| (f64::from((f64::from(y) + time * 10.0) as f32) * 0.1) as f32;
    let mut y = head.y - HALF;
    out.push(row(y, if glow { texture(y) } else { 1.0 }, false));
    let shake = whammy > 0.1;
    y -= HALF;
    while y > head.end + HALF && out.len() < MAX_ROWS {
        out.push(row(y, if glow || shake { texture(y) } else { 0.5 }, shake));
        y -= HALF;
    }
    for (y, coord) in [(head.end + HALF, 0.2), (head.end, 0.0)] {
        out.push(row(y, if glow { texture(y) } else { coord }, false));
    }
}

pub fn fill_strip(begin: f64, end: f64, out: &mut Vec<TailRow>) {
    out.clear();
    let first = fret_y(begin as f32);
    let cropped = end > f64::from(FUTURE);
    let last = fret_y(if cropped { FUTURE } else { end as f32 });
    out.push(row(first, 1.0, false));
    if (last - first).abs() > 4.0 * HALF {
        let mut y = first - 2.0 * HALF;
        out.push(row(y, 0.75, false));
        y -= 10.0 * HALF;
        while y > last + 2.0 * HALF && out.len() < MAX_ROWS {
            out.push(row(y, 0.5, false));
            y -= 10.0 * HALF;
        }
        out.push(row(last + 2.0 * HALF, 0.25, false));
    }
    out.push(row(last, if cropped { 0.25 } else { 0.0 }, false));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whammy_samples_both_edges_of_each_inner_row_in_order() {
        let held = head(-0.25, 1., true, 0., f64::NAN);
        let mut rows = Vec::new();
        tail(&held, false, 0., 0.1, &mut rows);
        shake(&mut rows, || panic!("idle sustain"));
        tail(&held, true, 12.5, 0.5, &mut rows);
        let mut next = 0;
        shake(&mut rows, || {
            next += 1;
            next as f32
        });
        assert!(rows.len() > 3);
        assert_eq!(rows[0].noise, [0.; 2]);
        for (i, row) in rows[1..rows.len() - 2].iter().enumerate() {
            assert_eq!(row.noise, [(2 * i + 1) as f32, (2 * i + 2) as f32]);
        }
        assert_eq!(next, 2 * (rows.len() - 3));
        assert!(rows[rows.len() - 2..].iter().all(|r| r.noise == [0.; 2]));
    }
}
