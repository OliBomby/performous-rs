//! Only playback changes a singer's history. A forecast spends the current
//! song's remainder and each scheduled song on a temporary copy.
use super::Entry;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

#[derive(Default, Clone, Copy)]
struct Account {
    // Seconds sung minus the equal share earned during participation.
    balance: f64,
    sang: bool,
}

#[derive(Default)]
struct Playing {
    // Host songs and random autoplay add to the wait without a requester.
    singer: Option<String>,
    remaining: f64,
    position: f64,
    elapsed: f64,
}

#[derive(Default)]
pub(super) struct Fair {
    history: HashMap<String, Account>,
    playing: Option<Playing>,
    pub confirmed: usize,
}

impl Fair {
    pub fn start(&mut self, entry: &Entry) {
        self.playing = Some(Playing {
            singer: entry.singer.clone(),
            remaining: entry.duration,
            ..Playing::default()
        });
    }

    pub fn progress(&mut self, position: f64, seek: f64, length: f64) {
        if !position.is_finite() {
            return;
        }
        let song = self.playing.get_or_insert_default();
        let duration = if length.is_finite() && length > 0. {
            length
        } else {
            song.position + song.remaining
        };
        let position = position.clamp(0., duration);
        song.elapsed += (position - song.position.max(seek)).max(0.);
        song.position = position;
        song.remaining = duration - position;
    }

    // Membership is constant between edits. Settle the interval once before
    // changing it, so a late arrival cannot earn a share of earlier songs.
    pub fn settle(&mut self, entries: &[Entry]) {
        let Some(song) = &mut self.playing else {
            return;
        };
        let Some(current) = &song.singer else { return };
        let elapsed = std::mem::take(&mut song.elapsed);
        if elapsed == 0. {
            return;
        }
        let mut active: HashSet<_> = entries.iter().filter_map(|e| e.singer.as_ref()).collect();
        active.insert(current);
        let share = elapsed / active.len() as f64;
        for singer in active {
            let account = self.history.entry(singer.clone()).or_default();
            account.balance -= share;
            if singer == current {
                account.sang = true;
                account.balance += elapsed;
            }
        }
    }

    pub fn finish(&mut self) -> bool {
        self.playing.take().is_some()
    }

    pub fn first_start(&self, gap: f64) -> f64 {
        self.playing
            .as_ref()
            .map_or(0., |song| song.remaining + gap)
    }

    pub fn confirm(&mut self, entries: &[Entry], horizon: f64, gap: f64) {
        if horizon == 0. || self.confirmed == entries.len() {
            return;
        }
        let mut start = self.first_start(gap);
        for (index, entry) in entries.iter().enumerate() {
            if start > horizon {
                break;
            }
            self.confirmed = self.confirmed.max(index + 1);
            start += entry.duration + gap;
        }
    }

    pub fn replan(&self, entries: &mut Vec<Entry>) {
        // Each person has just one candidate in the heap, even if they
        // submitted their entire evening at once.
        let mut lines = HashMap::<String, Line>::new();
        let mut hosts = Vec::new();
        let flexible = entries.len() - self.confirmed;
        for (slot, entry) in entries.drain(self.confirmed..).enumerate() {
            if let Some(name) = &entry.singer {
                lines
                    .entry(name.clone())
                    .or_default()
                    .songs
                    .push_back(entry);
            } else {
                hosts.push((slot, entry));
            }
        }
        for (name, line) in &mut lines {
            line.account = self.history.get(name).copied().unwrap_or_default();
        }
        if let Some(song) = &self.playing
            && let Some(singer) = &song.singer
            && let Some(line) = lines.get_mut(singer)
        {
            line.charge(song.remaining);
        }
        for entry in entries.iter() {
            if let Some(name) = &entry.singer
                && let Some(line) = lines.get_mut(name)
            {
                line.charge(entry.duration);
            }
        }
        let mut lines: Vec<_> = lines.into_values().collect();
        let mut choices: BinaryHeap<_> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| Reverse((line.rank(), i)))
            .collect();
        // Keep host songs in their current slots, including after a manual move.
        let mut hosts = hosts.into_iter().peekable();
        for slot in 0..flexible {
            if let Some((_, entry)) = hosts.next_if(|(index, _)| *index == slot) {
                entries.push(entry);
                continue;
            }
            let Reverse((_, i)) = choices.pop().expect("guest slot has a request");
            let line = &mut lines[i];
            let entry = line.songs.pop_front().unwrap();
            line.charge(entry.duration);
            entries.push(entry);
            if !line.songs.is_empty() {
                choices.push(Reverse((line.rank(), i)));
            }
        }
    }
}

#[derive(Default)]
struct Line {
    account: Account,
    songs: VecDeque<Entry>,
}

impl Line {
    fn charge(&mut self, seconds: f64) {
        self.account.sang = true;
        self.account.balance += seconds;
    }

    fn rank(&self) -> (bool, i64, u64) {
        let next = &self.songs[0];
        let score = self.account.balance + next.duration / 4.;
        // Round away floating point noise before breaking ties by submission.
        (self.account.sang, (score * 1000.).round() as i64, next.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Song, empty_chart};

    fn song(name: Option<&str>) -> Entry {
        Entry {
            id: 0,
            singer: name.map(str::to_owned),
            requested_by: name.map(str::to_owned),
            duration: 720.,
            song: Song::new(empty_chart(0)),
        }
    }

    #[test]
    fn host_songs_count_toward_waits_but_do_not_earn_or_spend_airtime() {
        let mut fair = Fair::default();
        fair.start(&song(Some("A")));
        fair.progress(60., 0., 720.);
        fair.settle(&[song(None), song(Some("B"))]);
        assert_eq!(fair.history.len(), 2);
        assert_eq!(fair.history["A"].balance, 30.);
        assert_eq!(fair.history["B"].balance, -30.);

        fair.start(&song(None));
        fair.progress(300., 0., 720.);
        fair.settle(&[song(Some("B"))]);
        assert_eq!(fair.first_start(15.), 435.);
        assert_eq!(fair.history.len(), 2);
        assert_eq!(fair.history["B"].balance, -30.);
    }

    #[test]
    fn only_overlapping_playback_earns_a_share() {
        let guest = |name: &str| song(Some(name));
        let mut fair = Fair::default();
        fair.start(&guest("A"));
        fair.progress(60., 0., 720.);
        fair.settle(&[]);
        // B joins after one minute. Two pending songs still earn one share.
        fair.progress(120., 0., 720.);
        fair.settle(&[guest("B"), guest("B"), guest("A")]);
        fair.progress(240., 240., 720.); // seek
        fair.progress(240., 240., 720.); // pause
        fair.settle(&[guest("B")]);
        fair.progress(300., 240., 720.); // B has left
        fair.settle(&[]);
        assert_eq!(fair.history["A"].balance, 30.);
        assert_eq!(fair.history["B"].balance, -30.);
        assert!(!fair.history["B"].sang);
    }
}
