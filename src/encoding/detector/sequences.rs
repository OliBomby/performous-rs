// Copyright 2016 Google Inc. Licensed under Apache-2.0.
// Rust adaptation of the CompactEncDet 2.2 sequence state machines.
use super::*;

// Special checks stay active until the last candidate carrying the
// corresponding model flag has been pruned.
const CHECK_HZ: u16 = 4;
const CHECK_ISO: u16 = 8;
const CHECK_UTF8: u16 = 16;
const CHECK_DOUBLE: u16 = 32;
const CHECK_WIDE: u16 = 64;
const CHECK_BINARY: u16 = 128;
const CHECK_EUC: u16 = 4096;
const CHECK_PAIRS: u16 =
    CHECK_ISO | CHECK_UTF8 | CHECK_DOUBLE | CHECK_WIDE | CHECK_BINARY | CHECK_EUC;

const WIDE: &[usize] = &[BINARY, UTF16BE, UTF16LE, UTF32BE, UTF32LE];
const ISO: &[usize] = &[JIS, CN, KR];

fn double_class(a: u8, b: u8) -> usize {
    let high = match a {
        0xc3 => 12,
        0xc2 | 0xc5 | 0xc6 | 0xcb => 8,
        0xe2 => 4,
        _ => 0,
    };
    high + usize::from((b >> 4) & 3)
}

impl Scan<'_> {
    fn utf8(&mut self, shift: u32) {
        let mut counts = [0; 6];
        let mut state = self.seq.utf8;
        let mut demote = 0;
        for i in self.prior..self.pairs.len() {
            let p = self.pairs[i];
            if matches!(p.key(), 0xc9ae | 0xdf92 | 0xdf93 | 0xdfab) {
                demote += 1;
            }
            let mut step = |b: u8| {
                let sub = usize::from(b >> 4);
                counts[usize::from(UTF8_COUNT[state][sub])] += 1;
                state = usize::from(UTF8_STATE[state][sub]);
            };
            if !self.consecutive(i) {
                step(b' ');
            }
            step(p.a);
            step(p.b);
        }
        self.add(&[LATIN1, CP1252], 120 * demote);
        let good = (2 * counts[2] + 3 * counts[3] + 4 * counts[4] - 3 * demote) * 120;
        let bad = counts[1] * 120;
        self.add(&[UTF8, DOUBLE], (good >> shift) - (bad >> shift));
        self.seq.good += (counts[2] + counts[3] + counts[4]) as usize;
        self.seq.utf8 = state;
    }

    fn double_utf8(&mut self, shift: u32) {
        let mut counts = [0; 6];
        for i in self.prior..self.pairs.len() {
            let mut next = self.seq.double;
            if !self.consecutive(i) {
                self.seq.odd = 0;
                let sub = double_class(b' ', b' ');
                counts[usize::from(DOUBLE_COUNT[next][sub])] += 1;
                next = usize::from(DOUBLE_STATE[next][sub]);
            }
            let p = self.pairs[i];
            let sub = if self.seq.odd == 0 {
                double_class(p.a, p.b)
            } else {
                let Some(next) = self.pairs.get(i + 1) else {
                    continue;
                };
                double_class(p.b, next.a)
            };
            self.seq.odd ^= usize::from(DOUBLE_ODD[next][sub]);
            counts[usize::from(DOUBLE_COUNT[next][sub])] += 1;
            self.seq.double = usize::from(DOUBLE_STATE[next][sub]);
        }
        let good = counts[2] + counts[3] + counts[4];
        self.score[DOUBLE] += (240 * good) >> shift;
        self.seq.twice += good as usize;
    }

    fn iso2022(&mut self) {
        for i in self.prior..self.pairs.len() {
            let p = self.pairs[i];
            let adjustment = match self.seq.iso {
                Shift::Single => -60,
                Shift::Double => 60,
                _ => 0,
            };
            match (p.a, p.b) {
                (27, b'$') => self.seq.iso = Shift::Double,
                (27, b'(') => {
                    self.score[JIS] += adjustment;
                    self.seq.iso = Shift::Single;
                }
                (27, _) => {
                    self.add(ISO, -600);
                    self.seq.iso = Shift::Error;
                }
                (14 | 15, _) => {
                    self.score[JIS] -= 600;
                    if self.seq.iso == Shift::None {
                        self.add(&[CN, KR], -2400);
                        self.seq.iso = Shift::Error;
                    } else if p.a == 14 {
                        self.seq.iso = Shift::Double;
                    } else {
                        self.add(&[CN, KR], adjustment);
                        self.seq.iso = Shift::Single;
                    }
                }
                _ if p.a as std::ffi::c_char <= 31 && interesting(p.a) => self.add(ISO, -600),
                _ => (),
            }
        }
        if self.seq.iso == Shift::None {
            for &r in ISO {
                self.score[r] = self.score[r].min(0);
            }
        }
    }

    fn wide_pair(&mut self, p: Pair) {
        self.add(&[UTF16BE, UTF16LE], -600);
        if p.a == 255 {
            self.add(&[UTF32BE, UTF32LE], -600);
        } else {
            match p.at & 3 {
                0 => {
                    self.score[UTF32LE] -= 600;
                    self.score[UTF32BE] += 60;
                }
                1 | 2 => {
                    self.score[UTF32BE] -= 600;
                    self.score[UTF32LE] += 60;
                }
                _ => (),
            }
        }
    }

    fn density(&mut self, pos: usize) {
        let first = self.pairs[0].at;
        let count = self.pairs.len();
        let span = pos.saturating_sub(first);
        if first >= 6144 || pos >= 8192 || count * 32 < span {
            self.add(WIDE, -2400);
        } else if count >= 8 && count * 8 >= span && self.seq.quadrants.count_ones() >= 2 {
            self.add(WIDE, 60);
        }
    }

    pub(super) fn sequences(&mut self, pos: usize) {
        if self.mask & CHECK_PAIRS == 0 {
            return;
        }
        let mut shift = 0;
        for i in self.prior..self.pairs.len() {
            let p = self.pairs[i];
            shift = shift.max(p.shift);
            if matches!(p.key(), 0 | 65535) {
                self.wide_pair(p);
            } else if p.a == 0 && printable(p.b) {
                self.pairs[i].at &= !1;
            }
            if self.mask & CHECK_BINARY != 0 {
                let bit = 1 << ((p.a & 128) >> 6 | p.b >> 7);
                if self.seq.quadrants & bit == 0 {
                    self.seq.quadrants |= bit;
                    if self.seq.quadrants.count_ones() == 4 {
                        self.score[BINARY] += 1200;
                    }
                }
                if self.seq.buckets & p.bucket() == 0 {
                    self.seq.buckets |= p.bucket();
                    if self.seq.buckets.count_ones() >= 11 {
                        self.score[BINARY] += 2400;
                    }
                }
            }
        }
        if self.mask & CHECK_UTF8 != 0 {
            self.utf8(shift);
        }
        if self.mask & CHECK_DOUBLE != 0 {
            self.double_utf8(shift);
        }
        if self.mask & CHECK_ISO != 0 {
            self.iso2022();
        }
        if self.mask & CHECK_HZ != 0 {
            self.score[HZ] = self.score[HZ].min(0);
        }
        if self.mask & CHECK_EUC != 0 {
            for p in &self.pairs[self.prior..] {
                if self.seq.euc_odd {
                    self.score[EUC_JP] += 120;
                }
                for b in [p.a, p.b] {
                    if b < 128 {
                        self.seq.euc_odd = false;
                    } else if b == 0x8f {
                        self.seq.euc_odd = !self.seq.euc_odd;
                    }
                }
            }
        }
        if self.mask & (CHECK_WIDE | CHECK_BINARY) != 0 {
            self.density(pos);
        }
    }

    pub(super) fn finish_sequences(&mut self) {
        if self.seq.utf8 != 0 {
            self.score[UTF8] -= 120;
        }
        if self.seq.double != 0 {
            self.score[DOUBLE] -= 120;
        }
        if self.seq.good == 0 {
            self.add(&[UTF8, DOUBLE], -4800);
        }
        if self.seq.twice == 0 {
            self.score[DOUBLE] -= 4800;
        }
        self.score[BINARY] -= match self.seq.quadrants.count_ones() {
            4 => 0,
            3 => 1200,
            _ => 2400,
        };
        if let Some(first) = self.pairs.first()
            && self.mask & CHECK_ISO != 0
            && first.key() == 0x1b24
        {
            let best = match &self.text[first.at..self.text.len().min(FAST)] {
                [_, _, b')', b'C', ..] => KR,
                [_, _, b')', b'A' | b'G', ..] => CN,
                [_, _, b'@' | b'B', _, ..] => JIS,
                [_, _, _, _, ..] => return,
                _ => {
                    self.add(ISO, -600);
                    return;
                }
            };
            self.add(ISO, -600);
            self.score[best] += 1200;
        }
    }
}
