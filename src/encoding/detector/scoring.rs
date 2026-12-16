// Copyright 2016 Google Inc. Licensed under Apache-2.0.
// Rust adaptation of the unhinted CompactEncDet 2.2 probability updates.
use super::*;

fn trigram(text: &[u8]) -> u8 {
    let a = usize::from(FIVE[usize::from(text[0])]);
    let b = usize::from(FIVE[usize::from(text[1])]);
    let c = FIVE[usize::from(text[2])];
    ((TRIGRAM[a * 32 + b] >> (c * 2)) & 3) as u8
}

impl Scan<'_> {
    fn latin(&mut self, pos: usize, first: bool) {
        let start = pos & !31;
        if self.through > start {
            return;
        }
        if !self.trigrams
            && !first
            && pos > 0
            && pos + 2 <= self.text.len().min(FAST)
            && trigram(&self.text[pos - 1..]) <= 1
        {
            return;
        }
        let mut excess = 0;
        for text in self.text[start..self.text.len().min(FAST)]
            .windows(3)
            .take(32)
        {
            let group: &[usize] = match trigram(text) {
                1 => {
                    excess -= 1;
                    &[LATIN1, CP1252, LATIN9]
                }
                2 => {
                    excess += 1;
                    &[LATIN2, CP1250]
                }
                3 => {
                    excess += 1;
                    &[LATIN7, CP1257, LATIN4, LATIN6]
                }
                _ => continue,
            };
            self.add(group, 60);
        }
        self.trigrams |= excess > 0;
        self.through = start + 32;
    }

    fn repeated(&mut self, p: Pair) -> bool {
        let key = if p.a < 32 { p.key() & 0xfff0 } else { p.key() };
        if self.recent.contains(&key) {
            return true;
        }
        self.recent[self.slot] = key;
        self.slot = (self.slot + 1) % 4;
        false
    }

    pub(super) fn consecutive(&self, i: usize) -> bool {
        i > 0 && self.pairs[i - 1].at + 2 == self.pairs[i].at
    }

    fn bigrams(&mut self) -> i32 {
        let mut last_bad = 0x2020;
        let mut or = 0;
        let mut counted = 0;
        let mut prev = 0;
        for i in self.prior..self.pairs.len() {
            let p = self.pairs[i];
            let high = self.consecutive(i) && (p.cross() & 0xcc == 0xcc || prev & 0xcc == 0xcc);
            prev = p.cross();
            or |= p.a;
            self.c1 |= p.a >> 5 == 4;
            if self.repeated(p) {
                continue;
            }
            counted += 1;
            self.add(&[CP1252, ASCII], 15 >> p.shift);
            let mut bad = false;
            for &rank in &self.active {
                let mut shift = p.shift;
                if rank == BINARY {
                    if self.seq.buckets & p.bucket() != 0 {
                        shift += 2;
                    }
                    self.seq.buckets |= p.bucket();
                }
                if let Some(n) = p.probability(rank, false) {
                    self.score[rank] += n >> shift;
                } else if last_bad != p.key() {
                    self.score[rank] -= 600 >> p.shift;
                    bad = true;
                }
                if high && MASK[rank] & HIGH_ALPHA != 0 {
                    self.score[rank] += 15 >> p.shift;
                }
            }
            if bad {
                last_bad = p.key();
            }
            if i < 16 {
                self.score[p.best()] += 15 >> p.shift;
            }
            self.latin(p.at, i == self.prior);
        }
        if or < 128 {
            for &rank in &self.active {
                if MASK[rank] & TWO_BYTE != 0 {
                    self.score[rank] -= 60 * counted;
                }
            }
        }
        counted
    }

    pub(super) fn rank(&mut self) {
        self.high = -1;
        self.next = -1;
        for &rank in &self.active {
            let other = FAMILY[rank] != FAMILY[self.top];
            if self.score[rank] > self.high {
                if other {
                    self.second = self.top;
                    self.next = self.high;
                }
                self.high = self.score[rank];
                self.top = rank;
            } else if other && self.score[rank] > self.next {
                self.second = rank;
                self.next = self.score[rank];
            }
        }
    }

    pub(super) fn confidence(&mut self) {
        let left = self.active.len();
        if left == 1
            || (matches!(left, 2 | 3)
                && self.rounds >= 3
                && self
                    .active
                    .iter()
                    .all(|&r| FAMILY[r] == FAMILY[self.active[0]]))
        {
            self.reliable = true;
            self.done = true;
        } else {
            self.reliable = self.pairs.is_empty()
                || self.high - self.next >= 300
                || (self.pairs.len() == 1 && self.pairs[0].best() == self.top);
        }
    }

    fn adjust_final(&mut self) {
        if self.pairs.is_empty() && !matches!(self.top, BINARY | UTF7 | CN | KR | JIS | HZ) {
            self.top = ASCII;
            self.score[ASCII] += 1200;
        }
        // Bytes from 0x80 through 0x9f distinguish the Windows variants.
        let rank = match (self.c1, self.top) {
            (true, LATIN1) => CP1252,
            (true, ARABIC) => CP1256,
            (true, LATIN5) => CP1254,
            (true, THAI) => CP874,
            (false, CP1252) => LATIN1,
            (false, CP1254) => LATIN5,
            (false, CP874) => THAI,
            _ => return,
        };
        self.top = rank;
        self.score[rank] += 1200;
    }

    pub(super) fn prune(&mut self, pos: usize, round: Round) {
        self.rounds += 1;
        let count = self.pairs.len();
        if round == Round::Final {
            if count < 12 {
                let weight = 3.max(count as i32 + 1);
                for (score, hint) in self.score.iter_mut().zip(INITIAL) {
                    *score += hint * weight / 12 - hint;
                }
            }
        } else if self.active.len() <= 1 {
            self.done = true;
            return;
        } else if self.prior == count {
            return;
        }
        let counted = self.bigrams();
        if count > self.prior {
            self.sequences(pos);
        }
        self.prior = count;
        if round == Round::Final {
            self.finish_sequences();
        }
        self.rank();
        let min = self.high - self.difference * if self.top == BINARY { 2 } else { 1 };
        if self.difference > 300 {
            self.difference -= if counted == 0 { 150 } else { 300 };
        }
        self.mask = 0;
        self.active.retain(|&rank| {
            if self.score[rank] < min
                || (round == Round::SlowEnd
                    && MASK[rank] & SEVEN_BIT != 0
                    && self.score[rank] <= 0
                    && self.top != rank)
            {
                return false;
            }
            self.mask |= MASK[rank];
            true
        });
        if round == Round::Final {
            self.adjust_final();
        }
        self.confidence();
    }
}
