// Copyright 2016 Google Inc. Licensed under Apache-2.0.
// Rust adaptation for Performous of CompactEncDet 2.2, with no external
// hints, WEB_CORPUS and seven-bit mail encodings ignored.
// Source revision 28f46c18c60b851773b0ff61f3ce416fb09adcf3.
// See docs/license/Apache-2.0-CompactEncDet.txt.
mod data;
mod rescan;
mod scoring;
mod sequences;

use data::*;

// All indices are model ranks, independent of ICU's encoding aliases.
// The browser exposes the corresponding MIME spelling to the converter.
const ASCII: usize = 0;
const LATIN1: usize = 1;
const UTF8: usize = 2;
const GB: usize = 3;
const CP1252: usize = 4;
const KOREAN: usize = 5;
const SHIFT_JIS: usize = 6;
const EUC_JP: usize = 7;
const BIG5: usize = 8;
const LATIN2: usize = 9;
const CP1256: usize = 11;
const CP1250: usize = 12;
const LATIN5: usize = 13;
const THAI: usize = 14;
const LATIN9: usize = 15;
const CP1257: usize = 16;
const JIS: usize = 21;
const CP1254: usize = 22;
const CP874: usize = 28;
const LATIN7: usize = 29;
const LATIN4: usize = 30;
const ARABIC: usize = 34;
const UTF16BE: usize = 37;
const UTF16LE: usize = 39;
const HZ: usize = 40;
const KR: usize = 42;
const LATIN6: usize = 43;
const UTF7: usize = 44;
const CN: usize = 45;
const UTF32BE: usize = 56;
const UTF32LE: usize = 57;
const BINARY: usize = 58;
const DOUBLE: usize = 59;
const UTF8CP1252: usize = 66;

const SEVEN_BIT: u16 = 1;
const TWO_BYTE: u16 = 0x100;
const INDIC: u16 = 0x200;
const HIGH_ALPHA: u16 = 0x400;
const N: usize = MIME.len();
const SLOW: usize = 16 * 1024;
const FAST: usize = 256 * 1024;

// The model stores the best rank for each two-byte key, three unigram
// tables per rank, four table selectors per rank and 22 delta tables.
const MODEL: &[u8; 139788] = include_bytes!("detector/model.bin");

#[derive(Clone, Copy, Default)]
struct Pair {
    a: u8,
    b: u8,
    at: usize,
    shift: u32,
}

impl Pair {
    fn new(text: &[u8], at: usize, shift: u32) -> Self {
        Self {
            a: text[at],
            b: text.get(at + 1).copied().unwrap_or(b' '),
            at,
            shift,
        }
    }
    fn key(self) -> usize {
        usize::from(u16::from_be_bytes([self.a, self.b]))
    }
    fn best(self) -> usize {
        usize::from(MODEL[self.key()])
    }
    fn cross(self) -> u8 {
        self.a & 0xf0 | self.b >> 4
    }
    fn bucket(self) -> u32 {
        1 << ((self.a & 0xe0) >> 3 | self.b >> 6)
    }

    fn probability(self, rank: usize, robust: bool) -> Option<i32> {
        let start = 65536 + 768 * rank;
        let cross = MODEL[start + 512 + usize::from(self.cross())];
        if !robust && cross == 0 {
            return None;
        }
        let first = MODEL[start + usize::from(self.a ^ (self.b & 0x80))];
        let second = MODEL[start + 256 + usize::from(self.b)];
        let delta = if cross & 1 == 0 {
            OFFSET[rank]
        } else {
            const SELECT: usize = 65536 + 768 * N;
            let table = MODEL[SELECT + rank * 4 + usize::from((self.b >> 5) & 3)];
            let row = usize::from(self.a & 31) * 32 + usize::from(self.b & 31);
            i32::from(MODEL[SELECT + 4 * N + usize::from(table) * 1024 + row])
        };
        Some(i32::from(first) + i32::from(second) + i32::from(cross) + delta)
    }
}

#[derive(Default)]
struct Sequences {
    utf8: usize,
    good: usize,
    double: usize,
    odd: usize,
    twice: usize,
    iso: Shift,
    euc_odd: bool,
    quadrants: u8,
    buckets: u32,
}
#[derive(Default, PartialEq, Clone, Copy)]
enum Shift {
    #[default]
    None,
    Error,
    Single,
    Double,
}

struct Scan<'a> {
    text: &'a [u8],
    pairs: Vec<Pair>,
    prior: usize,
    recent: [usize; 4],
    slot: usize,
    mask: u16,
    active: Vec<usize>,
    score: [i32; N],
    top: usize,
    second: usize,
    high: i32,
    next: i32,
    rounds: usize,
    difference: i32,
    reliable: bool,
    done: bool,
    bom: Option<usize>,
    c1: bool,
    trigrams: bool,
    through: usize,
    seq: Sequences,
}

#[derive(PartialEq, Copy, Clone)]
enum Round {
    Sample,
    SlowEnd,
    Final,
}

fn printable(b: u8) -> bool {
    matches!(b, 9 | 10 | 13 | 32..=126)
}
fn interesting(b: u8) -> bool {
    !printable(b) && b != 12
}

fn in_tag(text: &[u8], at: usize, limit: usize) -> bool {
    for i in (at.saturating_sub(192)..at).rev() {
        match text[i] {
            b'<' => return true,
            b'>' => {
                return i >= 6
                    && (text[i - 6..i].eq_ignore_ascii_case(b"<title")
                        || (text[i - 6] == b's' && text[i - 5..i].eq_ignore_ascii_case(b"cript")));
            }
            b'/' if i + 1 < limit && text[i + 1] == b'*' => return true,
            _ => (),
        }
    }
    false
}

impl<'a> Scan<'a> {
    fn new(text: &'a [u8]) -> Self {
        let mut scan = Self {
            text,
            pairs: Vec::with_capacity(48),
            prior: 0,
            recent: [usize::MAX; 4],
            slot: 0,
            mask: u16::MAX,
            active: (0..N).filter(|&i| MASK[i] & INDIC == 0).collect(),
            score: INITIAL,
            top: ASCII,
            second: ASCII,
            high: -1,
            next: -1,
            rounds: 0,
            difference: 1200,
            reliable: false,
            done: false,
            bom: None,
            c1: false,
            trigrams: false,
            through: 0,
            seq: Sequences::default(),
        };
        scan.signature();
        scan
    }

    fn add(&mut self, ranks: &[usize], amount: i32) {
        for &rank in ranks {
            self.score[rank] += amount;
        }
    }

    fn signature(&mut self) {
        let Some(&head) = self.text.first_chunk::<4>() else {
            return;
        };
        let key = u32::from_be_bytes(head);
        self.bom = match key {
            0xefbbbf00..=0xefbbbfff => Some(UTF8),
            0x0000feff => Some(UTF32BE),
            0xfffe0000 => Some(UTF32LE),
            0xfeff0000..=0xfeffffff => Some(UTF16BE),
            0xfffe0001..=0xfffeffff => Some(UTF16LE),
            _ => None,
        };
        if let Some(rank) = self.bom {
            self.score[rank] += if matches!(rank, UTF16BE | UTF16LE) {
                1800
            } else {
                1200
            };
            if rank == UTF8 {
                self.score[DOUBLE] += 1200;
            }
        } else if key >> 8 == 0 && printable(head[3]) {
            self.score[UTF32BE] += 600;
            self.score[UTF32LE] -= 600;
        } else if key << 8 == 0 && printable(head[0]) {
            self.score[UTF32LE] += 600;
            self.score[UTF32BE] -= 600;
        } else if head[0] == 0 && printable(head[1]) {
            self.score[UTF16BE] += 600;
        } else if head[1] == 0 && printable(head[0]) {
            self.score[UTF16LE] += 600;
        } else if key == 0 || key == u32::MAX {
            self.add(&[UTF32LE, UTF32BE, UTF16LE, UTF16BE], -600);
        } else if matches!(key >> 16, 0 | 0xffff) {
            self.add(&[UTF16BE, UTF16LE], -600);
        } else if matches!(key >> 8, 0xffd8ff | 0x1f8b08)
            || key >> 16 == 0x78da
            || matches!(key & 0xffffff1f, 0x66535700 | 0x63535700)
            || matches!(
                key,
                0x89504e47
                    | 0x47494638
                    | 0x504b0304
                    | 0x25504446
                    | 0x7f454c46
                    | 0x4d4d002a
                    | 0x2a004d4d
                    | 0x01666370
                    | 0x43435344
                    | 0x53494d50
                    | 0x38425053
            )
            || self.text.starts_with(b"HWP Document File V")
            || self.text.starts_with(b"PDS_VERSION_ID")
        {
            self.score[BINARY] += 7200;
        } else if matches!(&head, b"HWP " | b"PDS_") {
            self.score[BINARY] += 2400;
        }
        if self.score[UTF16BE] <= 0 && self.score[UTF16LE] <= 0 {
            // The old Unicode alias applies the little endian penalty twice.
            self.add(&[UTF16BE, UTF16LE, UTF16LE], -4800);
        }
        if self.score[UTF32BE] <= 0 && self.score[UTF32LE] <= 0 {
            self.add(&[UTF32BE, UTF32LE], -4800);
        }
        self.add(&[DOUBLE, UTF8CP1252], -4800);
    }

    fn sample(&mut self, at: usize, shift: u32) -> bool {
        if self.pairs.len() > 16 && matches!(self.text[at], 0 | b'+' | b'~') {
            return false;
        }
        if self.pairs.len() == 48 {
            self.done = true;
        } else {
            self.pairs.push(Pair::new(self.text, at, shift));
        }
        if self.done || self.pairs.len().is_multiple_of(8) {
            self.prune(at + 2, Round::Sample);
            return true;
        }
        false
    }

    fn scan(&mut self, force_tags: bool) -> (usize, bool) {
        let mut pos = 0;
        let mut slow = SLOW.min(self.text.len()) - 1;
        // The sampling window is capped. The separate last-byte check
        // still uses the end of the actual chart.
        let full_len = self.text.len();
        let fast = full_len.min(FAST) - 1;
        let mut tags = 0;
        let mut skipped = false;
        let mut last = false;
        loop {
            while pos < slow {
                if !interesting(self.text[pos]) {
                    pos += 1;
                    continue;
                }
                let mut shift = 0;
                if !force_tags && in_tag(self.text, pos, slow) {
                    if tags >= 12 {
                        pos += self.text[pos + 1..=slow]
                            .iter()
                            .position(|&b| matches!(b, b'<' | b'>'))
                            .unwrap_or(0)
                            + 2;
                        skipped = true;
                        continue;
                    }
                    shift = 4;
                    tags += 1;
                }
                let pruned = self.sample(pos, shift);
                pos += 2;
                if pruned && (self.done || self.mask & SEVEN_BIT == 0) {
                    break;
                }
            }
            if pos + 1 == full_len && interesting(self.text[pos]) {
                self.sample(pos, 0);
                last = true;
            }
            self.prune(pos, Round::SlowEnd);
            if self.done || self.mask & SEVEN_BIT == 0 || pos >= fast {
                break;
            }
            slow = (slow + SLOW).min(fast);
        }
        if !self.done {
            while pos < fast {
                // A full four-byte block can consume the last control
                // byte. The original tail test only sees an unpaired byte.
                while pos + 3 <= fast && self.text[pos..pos + 4].is_ascii() {
                    pos += 4;
                }
                while pos < fast && self.text[pos] < 128 {
                    pos += 1;
                }
                if pos >= fast {
                    break;
                }
                let pruned = self.sample(pos, 0);
                pos += 2;
                if pruned && self.done {
                    break;
                }
            }
            if !last && pos + 1 == full_len && interesting(self.text[pos]) {
                self.sample(pos, 0);
            }
        }
        self.prune(pos, Round::Final);
        (pos, skipped)
    }
}

pub(super) fn detect(text: &[u8]) -> (&'static str, bool) {
    let (rank, _, reliable) = classify(text, false, false);
    (MIME[rank], reliable)
}

fn classify(text: &[u8], rescanning: bool, force_tags: bool) -> (usize, usize, bool) {
    if text.is_empty() {
        return (LATIN1, ASCII, true);
    }
    if text.len() <= 500 && text.iter().copied().all(printable) {
        return (ASCII, ASCII, true);
    }
    let mut scan = Scan::new(text);
    let (position, skipped) = scan.scan(force_tags);
    if skipped && scan.top == ASCII {
        return classify(text, false, true);
    }
    scan.finish(text, position, rescanning)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_controls_and_short_titles_match_the_desktop() {
        for (text, name, reliable) in [
            (b"".as_slice(), "ISO-8859-1", true),
            (b"#TITLE:Song\r\n\t", "US-ASCII", true),
            (&[12], "US-ASCII", true),
            (&[11], "GB18030", false),
            (&[128], "windows-1252", false),
            (&[255], "windows-1251", true),
            (&[0], "UTF-16BE", false),
            (b"\xff\xfeA\x00", "UTF-16LE", true),
            (b"\x00\x00\xfe\xff\x00\x00\x00A", "UTF-32BE", true),
        ] {
            assert_eq!(detect(text), (name, reliable), "{text:?}");
        }
    }

    #[test]
    fn short_input_results_match_the_reference_model() {
        // Original CED 2.2 outputs, in length then big-endian byte order.
        // Include the reliability bit after every MIME name.
        let mut digest = 0u64;
        let mut observe = |bytes: &[u8]| {
            let (name, reliable) = detect(bytes);
            for b in name.bytes().chain([u8::from(reliable)]) {
                digest = digest.wrapping_mul(31).wrapping_add(u64::from(b));
            }
        };
        observe(&[]);
        for x in 0..=u8::MAX {
            observe(&[x]);
        }
        for x in 0..=u16::MAX {
            observe(&x.to_be_bytes());
        }
        assert_eq!(digest, 0xb606878c8bd6cc04);
    }

    #[test]
    fn title_and_full_chart_can_have_different_confidence() {
        for (text, charset, short, long) in [
            ("Été 曲".as_bytes(), "UTF-8", true, true),
            (b"\xc2\xf0\xe5\xec\xff", "windows-1251", false, false),
            (
                b"\x88\xea\x8f\x8f\x82\xc9\x89\xcc\x82\xa8\x82\xa4",
                "Shift_JIS",
                true,
                true,
            ),
            (b"P\xf8\xedli\xb9", "windows-1250", true, true),
            (b"\xd2\xbb\xc6\xf0\xb3\xaa\xb8\xe8", "GB2312", false, false),
            (b"Chlo\xe9", "ISO-8859-1", false, true),
            (b"\xb3\xeb\xb7\xa1", "EUC-KR", false, false),
        ] {
            assert_eq!(detect(text), (charset, short));
            let chart = [b"#TITLE:", text, b"\n"].concat().repeat(300);
            assert_eq!(detect(&chart), (charset, long));
        }
    }

    #[test]
    fn every_pair_has_a_valid_model_selector() {
        for &rank in &MODEL[..65536] {
            assert!(usize::from(rank) < N);
        }
        // The two high nibbles select the probability class and
        // determine which optional delta table may be accessed.
        for r in 0..N {
            for cross in 0..=u8::MAX {
                let p = Pair::new(&[cross | 15, (cross << 4) | 15], 0, 0);
                assert!(p.probability(r, true).is_some());
            }
        }
    }

    #[test]
    fn final_unpaired_byte_uses_the_real_chart_end() {
        let mut text: Vec<u8> = (0x81..=0x90).collect();
        text.resize(FAST, b'x');
        text.push(0x81);
        assert_eq!(detect(&text), ("IBM866", true));
        text.push(0);
        assert_eq!(detect(&text), ("IBM866", false));
    }
}
