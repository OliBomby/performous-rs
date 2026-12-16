// Copyright 2016 Google Inc. Licensed under Apache-2.0.
// Rust adaptation of the CompactEncDet 2.2 unhinted second pass.
use super::*;

fn compatible(a: usize, b: usize) -> bool {
    a == ASCII
        || b == ASCII
        || FAMILY[a] == FAMILY[b]
        || (FAMILY[a] == FAMILY[DOUBLE] && (b == UTF8 || FAMILY[b] == FAMILY[LATIN1]))
        || (FAMILY[b] == FAMILY[DOUBLE] && (a == UTF8 || FAMILY[a] == FAMILY[LATIN1]))
}

fn superset(a: usize, b: usize) -> usize {
    if LEVEL[a] >= LEVEL[b] { a } else { b }
}

// Compare the candidates from the two samples over the longer prefix,
// retaining their insertion order for ties.
fn robust(text: &[u8], ranks: impl Iterator<Item = usize>) -> usize {
    let mut list = Vec::new();
    for rank in ranks {
        let rank = if rank == UTF8CP1252 { DOUBLE } else { rank };
        if !list.contains(&rank) {
            list.push(rank);
        }
    }
    let mut scores = [0; N];
    let mut at = 0;
    let mut count = 0;
    while at + 1 < text.len().min(FAST) {
        if text[at] < 128 {
            at += 1;
            continue;
        }
        let p = Pair::new(text, at, 0);
        for &rank in &list {
            scores[rank] += p.probability(rank, true).unwrap();
        }
        at += 2;
        count += 1;
        if count > 1000 && at >= 64 * 1024 {
            break;
        }
    }
    let mut best = list[0];
    for r in list {
        if scores[r] > scores[best] {
            best = r;
        }
    }
    best
}

impl Scan<'_> {
    fn rescore(&mut self, text: &[u8]) {
        let mut changed = false;
        for p in &self.pairs {
            let at = p.at;
            let high = |i: usize| text.get(i).is_some_and(|&b| b >= 128);
            let weight = match (
                at != 0 && high(at - 1),
                // CED shifts the first byte by one, so the 0xaa
                // rescore mask sees bit 6 here and bit 7 elsewhere.
                text[at] & 0x40 != 0,
                high(at + 1),
                high(at + 2),
            ) {
                (false, true, false, false) => 60,
                (true, true, true, true) => -60,
                _ => continue,
            };
            for &r in &self.active {
                if MASK[r] & 0x800 != 0 {
                    self.score[r] += weight;
                    changed = true;
                }
            }
        }
        if changed {
            self.rank();
            self.active.retain(|&r| self.score[r] >= self.high - 300);
            self.confidence();
        }
    }

    fn middle(&mut self, text: &[u8], at: usize) -> usize {
        if text.len().saturating_sub(at) <= 800 {
            return self.top;
        }
        let mut middle = (at + (text.len() - at) / 2) & !1;
        let low = at.max(middle.saturating_sub(192));
        if let Some(i) = (low..middle).rev().find(|&i| text[i] < 128) {
            middle = (i + 1) & !1;
        }
        let (mid, second, reliable) = classify(&text[middle..], true, true);
        let both = self.reliable && reliable;
        self.reliable = reliable;
        let same = compatible(self.top, mid);
        if mid != ASCII && both && same {
            return superset(self.top, mid);
        }
        if !reliable || mid == ASCII || !same || self.bom.is_some_and(|b| !compatible(b, mid)) {
            return robust(
                text,
                [self.top, self.second, mid, second]
                    .into_iter()
                    .chain(self.bom),
            );
        }
        self.bom.map_or(mid, |b| superset(b, mid))
    }

    pub(super) fn finish(
        mut self,
        text: &[u8],
        at: usize,
        rescanning: bool,
    ) -> (usize, usize, bool) {
        let mut fits = compatible(self.bom.unwrap_or(LATIN1), self.top);
        if self.trigrams
            && [LATIN1, LATIN2, CP1250, LATIN7]
                .iter()
                .any(|&r| compatible(self.top, r))
        {
            fits = true;
            self.reliable = true;
        }
        if !fits && self.reliable && rescanning && self.pairs.len() >= 6 {
            fits = compatible(UTF8, self.top)
                || [EUC_JP, SHIFT_JIS, BIG5, GB, KOREAN]
                    .iter()
                    .any(|&r| FAMILY[r] == FAMILY[self.top]);
        }
        if !fits || !self.reliable {
            self.rescore(text);
        }
        let result = if (!fits || !self.reliable) && !rescanning && MASK[self.top] & SEVEN_BIT == 0
        {
            self.middle(text, at)
        } else {
            if !fits {
                self.reliable = false;
            }
            self.top
        };
        (result, self.second, self.reliable)
    }
}
