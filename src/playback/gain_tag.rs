//! FFmpeg publishes R128_TRACK_GAIN as text, normally a signed Q7.8
//! integer. Older files also rely on the numeric prefix accepted by strtod.
use crate::number::numeric_prefix;

pub(super) fn r128(bytes: &[u8]) -> f64 {
    if bytes.is_empty() {
        return 0.;
    }
    let ascii = bytes
        .split(|byte| !byte.is_ascii())
        .next()
        .unwrap_or_default();
    let text = std::str::from_utf8(ascii)
        .unwrap_or_default()
        .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\u{b}');
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        let value = hexadecimal(hex);
        return if text.starts_with('-') { -value } else { value };
    }
    // A dangling exponent leaves the preceding number valid. Non-numeric
    // and non-finite tags use the same ReplayGain fallback as an absent tag.
    numeric_prefix(text, true)
        .or_else(|| numeric_prefix(text.split_once(['e', 'E'])?.0, true))
        .and_then(|digits| digits.parse().ok())
        .unwrap_or_default()
}

fn hexadecimal(text: &str) -> f64 {
    let mut significand = 0u64;
    let mut power = 0i64;
    let mut fraction = false;
    for (i, c) in text.char_indices() {
        if c == '.' && !fraction {
            fraction = true;
            continue;
        }
        let Some(digit) = c.to_digit(16) else {
            if matches!(c, 'p' | 'P') {
                let exponent = &text[i + 1..];
                if !exponent.starts_with(char::is_whitespace)
                    && let Some(prefix) = numeric_prefix(exponent, false)
                {
                    let Ok(exp) = prefix.parse::<i32>() else {
                        return 0.;
                    };
                    power += i64::from(exp);
                }
            }
            break;
        };
        if fraction {
            power -= 4;
        }
        if significand <= u64::MAX >> 4 {
            significand = significand * 16 + u64::from(digit);
        } else {
            // Retain a sticky bit for nearest-even rounding to 53 bits.
            significand |= u64::from(digit != 0);
            power += 4;
        }
    }
    if significand == 0 {
        return 0.;
    }
    // Only normal values override ReplayGain. Just below the smallest
    // normal, round directly at the midpoint to avoid double rounding.
    let zeros = significand.leading_zeros();
    let exponent = power + 63 - i64::from(zeros);
    if exponent < -1022 {
        return if exponent == -1023 && (significand << zeros) >= u64::MAX << 11 {
            f64::MIN_POSITIVE
        } else {
            0.
        };
    }
    let bits = (significand as f64).to_bits();
    let biased = (bits >> 52) as i64 + power;
    if biased >= 2047 {
        return 0.;
    }
    f64::from_bits(((biased as u64) << 52) | (bits & ((1 << 52) - 1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{GainSource, gain};

    #[test]
    fn read_tag_prefix_before_selecting_the_gain_source() {
        for (text, value) in [
            (&b"-256"[..], -256.),
            (b"\x0b +256 dB", 256.),
            (b"2.56e+2", 256.),
            (b"24\xff", 24.),
            (b"256e+", 256.),
            (b"-0x1p+8", -256.),
            (b"0x0.fffffffffffff8p-1022", f64::MIN_POSITIVE),
        ] {
            assert_eq!(r128(text), value);
        }
        let replay = (-325_000_i32).to_ne_bytes();
        let normalized = gain(r128(b"-256"), &replay);
        assert_eq!(normalized.source, GainSource::R128);
        assert_eq!(normalized.db, 4.);
        for tag in [
            &b""[..],
            b"0",
            b"no tag",
            b"inf",
            b"-NaN",
            b"1e-320",
            b"0x1p-1023",
        ] {
            assert_eq!(gain(r128(tag), &replay).source, GainSource::Replay);
        }
    }
}
