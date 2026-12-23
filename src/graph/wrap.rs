//! Choose display rows without modifying the chart or its timed syllables.
use super::types::VocalLine;
use std::ops::Range;

const MIN_SECONDS: f64 = 0.5;

/// Return note indices, never byte offsets. A space can belong to either
/// syllable. Keep empty continuation notes with the preceding word.
fn boundaries(track: &VocalLine, row: Range<usize>) -> Vec<usize> {
    let notes = &track.notes;
    let mut points = Vec::new();
    let mut have_word = false;
    let mut space = false;
    for i in row.clone() {
        let text = track.syllable(i);
        if !text.trim().is_empty() {
            if have_word
                && (space || text.starts_with(char::is_whitespace))
                && notes[i - 1].end >= notes[row.start].begin + MIN_SECONDS
                && notes[row.end - 1].end >= notes[i].begin + MIN_SECONDS
            {
                points.push(i);
            }
            have_word = true;
            space = false;
        }
        space |= text.ends_with(char::is_whitespace);
    }
    points
}

/// Optimize the entire phrase so a good first break cannot strand a short
/// final word. Width is a fraction of the available space at normal size.
pub(super) fn breaks(
    track: &VocalLine,
    row: Range<usize>,
    width: impl Fn(Range<usize>) -> f64,
) -> Vec<usize> {
    if width(row.clone()) <= 1. {
        return Vec::new();
    }
    let mut points = boundaries(track, row.clone());
    if points.is_empty() {
        return points;
    }
    points.insert(0, row.start);
    points.push(row.end);
    let last = points.len() - 1;
    let mut next = vec![last; points.len()];
    let mut cost = vec![(0., 0, 0.); points.len()];
    let notes = &track.notes;
    for i in (0..last).rev() {
        let start = points[i];
        cost[i] = (f64::INFINITY, 0, 0.);
        for j in i + 1..=last {
            let end = points[j];
            let tail = &notes[end - 1];
            if tail.end < notes[start].begin + MIN_SECONDS {
                continue;
            }
            let used = width(start..end);
            let overflow = (used - 1.).max(0.).powi(2);
            if overflow > cost[i].0 {
                // Adding more words cannot reduce this row's width.
                break;
            }
            let bonus = if j == last {
                0.
            } else {
                let gap = (notes[end].begin - tail.end).clamp(0., 0.5);
                let hold = (tail.end - tail.begin).clamp(0., 1.);
                0.6 * gap + 0.2 * hold
            };
            // Prefer no scaling, then fewer rows. Squared slack favors
            // balanced widths, with bounded rewards for natural pauses.
            let (shrink, count, slack) = cost[j];
            let candidate = (
                shrink + overflow,
                count + 1,
                slack + (1. - used).powi(2) - bonus,
            );
            if candidate < cost[i] {
                cost[i] = candidate;
                next[i] = j;
            }
        }
    }
    let mut result = Vec::new();
    let mut i = next[0];
    while i != last {
        result.push(points[i]);
        i = next[i];
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::types::Syllable;

    fn track(words: &[&str], duration: f64) -> VocalLine {
        let mut track = VocalLine::default();
        for (i, word) in words.iter().enumerate() {
            track.append(Syllable {
                text: (*word).into(),
                begin: i as f64 * duration,
                end: (i + 1) as f64 * duration,
                ..Default::default()
            });
        }
        track
    }

    fn wrap(track: &VocalLine, capacity: f64) -> Vec<usize> {
        breaks(track, 0..track.notes.len(), |row| {
            row.len() as f64 / capacity
        })
    }

    #[test]
    fn same_length_lyrics_wrap_only_when_the_rendered_width_requires_it() {
        use crate::graph::{text::LabelStyle, text_theme, types::Align};
        let mut theme = text_theme(include_str!(
            "../../data/themes/default/sing_lyricscurrent.svg"
        ))
        .unwrap();
        theme.font_family = "Sans".into();
        let style = LabelStyle::new(theme, 1.).unwrap();
        let phrase = style.phrase(None).unwrap();
        for (word, expected) in [(" iiiiiiiiii", vec![]), (" WWWWWWWWWW", vec![3])] {
            let line = track(&[word; 5], 0.25);
            let row = 1..5;
            let metrics = phrase
                .lyric_metrics(&line, row.clone(), Align::Center)
                .unwrap();
            assert_eq!(
                breaks(&line, row, |span| metrics.width(span)),
                expected,
                "{word}"
            );
        }
    }

    #[test]
    fn balances_overflow_and_favors_breaths_and_holds() {
        let mut line = track(&[" la"; 10], 0.25);
        assert!(wrap(&line, 10.).is_empty());
        assert_eq!(wrap(&line, 6.), [5]);
        line.notes[3].end -= 0.2;
        assert_eq!(wrap(&line, 6.), [4]);
        line.notes[3].end += 0.2;
        for note in &mut line.notes[6..] {
            note.begin += 0.75;
            note.end += 0.75;
        }
        line.notes[5].end += 0.75;
        assert_eq!(wrap(&line, 6.), [6]);
        // A hold must not displace a split that avoids shrinking both rows.
        assert_eq!(wrap(&line, 5.), [5]);
    }

    #[test]
    fn checks_both_sides_and_every_interior_row() {
        let mut line = track(&[" wow"; 6], 0.25);
        assert_eq!(wrap(&line, 2.), [2, 4]);
        line.notes[1].end -= 0.001;
        line.notes[4].begin += 0.001;
        assert_eq!(wrap(&line, 2.), [3]);
        // The middle two notes are too short even though both outer rows fit.
        let line = track(&[" la"; 8], 0.2);
        assert_eq!(wrap(&line, 3.), [4]);
    }

    #[test]
    fn requires_a_word_boundary_with_timing_on_each_side() {
        for words in [["un", "break", "a", "ble"], ["a", "", "", "b"]] {
            assert!(wrap(&track(&words, 1.), 2.).is_empty());
        }
        for words in [["dé", "jà ", "vu", "e"], ["dé", "jà", " vu", "e"]] {
            assert_eq!(wrap(&track(&words, 0.25), 2.), [2]);
        }
        let mut line = track(&["long", " pause"], 0.5);
        assert_eq!(wrap(&line, 1.), [1]);
        line.notes[0].end = 0.499;
        line.notes[1].begin = 10.;
        line.notes[1].end = 11.;
        assert!(wrap(&line, 1.).is_empty());
    }
}
