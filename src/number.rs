//! Locale-independent numbers in song files, controller input and diagnostics.
pub(crate) fn numeric_prefix(value: &str, decimal: bool) -> Option<&str> {
    let value = value.trim_ascii_start();
    let mut tail = value.strip_prefix(['+', '-']).unwrap_or(value);
    let digits = |s: &str| {
        s.as_bytes()
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let before = digits(tail);
    tail = &tail[before..];
    if decimal && tail.starts_with('.') {
        tail = &tail[1..];
        let after = digits(tail);
        if after == 0 && before == 0 {
            return None;
        }
        tail = &tail[after..];
    } else if before == 0 {
        return None;
    }
    if decimal && tail.starts_with(['e', 'E']) {
        tail = &tail[1..];
        tail = tail.strip_prefix(['+', '-']).unwrap_or(tail);
        let exponent = digits(tail);
        if exponent == 0 {
            return None;
        }
        tail = &tail[exponent..];
    }
    Some(&value[..value.len() - tail.len()])
}

pub(crate) fn integer(value: &str) -> Result<i32, String> {
    numeric_prefix(value, false)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("\"{value}\" is not valid integer value"))
}

pub(crate) fn number<T: std::str::FromStr + Into<f64> + Copy>(value: &str) -> Result<T, String> {
    let replaced;
    let input = if value.contains(',') {
        replaced = value.replace(',', ".");
        &replaced
    } else {
        value
    };
    numeric_prefix(input, true)
        .and_then(|s| s.parse::<T>().ok())
        .filter(|&n| n.into().is_finite())
        .ok_or_else(|| format!("\"{value}\" is not valid floating point value"))
}

/// MIDI notes, lyric markers and joystick axes use four ULPs at one as
/// the relative tolerance, plus the caller's absolute tolerance near zero.
pub(crate) const TOLERANCE: f64 = 4.0 * f64::EPSILON;

pub(crate) fn nearly_equal(lhs: f64, rhs: f64, absolute: f64) -> bool {
    within_tolerance(lhs, rhs, absolute, TOLERANCE)
}

fn within_tolerance(lhs: f64, rhs: f64, absolute: f64, relative: f64) -> bool {
    if lhs == rhs {
        return true;
    }
    if !lhs.is_finite() || !rhs.is_finite() || absolute.is_nan() || absolute < 0. {
        return false;
    }
    let largest = lhs.abs().max(rhs.abs());
    let bound = absolute.max(relative * largest);
    // Opposite signs can overflow the subtraction even for finite operands.
    if (lhs < 0.) != (rhs < 0.) && largest > bound {
        return false;
    }
    (lhs - rhs).abs() <= bound
}

/// Shortest round-trip digits at the original precision, with the game's
/// fixed/scientific cutoffs and signed, two-digit minimum exponents.
pub(crate) struct Decimal<T>(pub T);

impl<T: zmij::Float + Into<f64> + Copy> std::fmt::Display for Decimal<T> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = self.0.into();
        if value.is_sign_negative() {
            out.write_str("-")?;
        }
        if !value.is_finite() {
            return out.write_str(if value.is_nan() { "nan" } else { "inf" });
        }
        let mut buffer = zmij::Buffer::new();
        let text = buffer.format_finite(self.0).trim_start_matches('-');
        if let Some((mantissa, power)) = text.split_once('e') {
            let exponent: i32 = power.parse().map_err(|_| std::fmt::Error)?;
            // Short f32 numbers can switch to exponential notation earlier
            // than the desktop. Expand those digits without widening to f64.
            if (0..16).contains(&exponent) {
                let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
                let padding = exponent as usize - fraction.len();
                return write!(out, "{whole}{fraction}{:0<padding$}", "");
            }
            return write!(out, "{mantissa}e{exponent:+03}");
        }
        // The shortest-digit formatter keeps some small fractions fixed.
        if let Some(fraction) = text.strip_prefix("0.0000") {
            let significant = fraction.trim_start_matches('0');
            let exponent = 5 + fraction.len() - significant.len();
            let (first, rest) = significant.split_at(1);
            out.write_str(first)?;
            if !rest.is_empty() {
                write!(out, ".{rest}")?;
            }
            return write!(out, "e-{exponent:02}");
        }
        out.write_str(text.strip_suffix(".0").unwrap_or(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_preserves_precision_and_the_desktop_exponent_cutoffs() {
        for (value, expected) in [
            (-0., "-0"),
            (1e-4, "0.0001"),
            (1.234e-5, "1.234e-05"),
            (1e15, "1000000000000000"),
            (-1e16, "-1e+16"),
            (f64::from_bits(1), "5e-324"),
            (f64::INFINITY, "inf"),
            (-f64::NAN, "-nan"),
        ] {
            assert_eq!(Decimal(value).to_string(), expected);
        }
        assert_eq!(Decimal(1.23e-6_f32).to_string(), "1.23e-06");
        assert_eq!(Decimal(1.23e14_f32).to_string(), "123000000000000");
        assert_eq!(Decimal(1.2_f32).to_string(), "1.2");
        assert_eq!(
            Decimal(f64::from(1.2_f32)).to_string(),
            "1.2000000476837158"
        );
    }

    #[test]
    fn decimal_separators_are_independent_of_the_process_locale() {
        for (text, expected) in [
            ("0.1", 0.1),
            ("1.500000", 1.5),
            ("1,500000", 1.5),
            ("120,5", 120.5),
            ("-2.25", -2.25),
            ("1.5", 1.5),
        ] {
            assert_eq!(number::<f64>(text).unwrap(), expected);
            assert_eq!(number::<f32>(text).unwrap(), expected as f32);
        }
        for text in ["", "abc", "nan"] {
            assert!(number::<f32>(text).is_err());
            assert!(number::<f64>(text).is_err());
        }
    }

    #[test]
    fn note_time_rounding_and_accumulated_frame_durations() {
        let near = |x, y| nearly_equal(x, y, TOLERANCE);
        assert!(near(1., 1.));
        assert!(near(1., 1. + f64::EPSILON));
        assert!(!near(1., 1. + 5. * f64::EPSILON));
        assert!(nearly_equal(1., 1.05, 0.1));
        assert!(!nearly_equal(1., 1.2, 0.1));
        assert!(near(1.1 + 0.1 + 0.1 + 0.1, 1.4));
        assert!(near(10. * (1.1 - 1.), 1.));
        assert!(near((0..12).fold(0., |t, _| t + 1. / 60.), 0.2));
        assert!(near((0..11).fold(3600., |t, _| t + 1. / 11.), 3601.));
        assert!(!near(3600., 3600. + 1e-9));
    }

    #[test]
    fn single_precision_binades_and_canvas_rounding() {
        let near = |x: f32, y: f32| {
            let tol = f64::from(4. * f32::EPSILON);
            within_tolerance(x.into(), y.into(), tol, tol)
        };
        let up = |x: f32, n| f32::from_bits(x.to_bits() + n);
        assert!(near(1., up(1., 1)));
        assert!(near(1., up(1., 4)));
        assert!(!near(1., up(1., 5)));
        assert!(near(2., f32::from_bits(2_f32.to_bits() - 8)));
        assert!(!near(2., f32::from_bits(2_f32.to_bits() - 9)));
        assert!(near(1.1 + 0.1 + 0.1 + 0.1 + 0.1 + 0.2 - 0.1 + 0.1, 1.7));
        assert!(near((0..11).fold(0., |x, _| x + 3840. / 11.), 3840.));
        assert!(near(1920., up(1920., 3)));
        assert!(near(5120., up(5120., 3)));
        assert!(!near(5120., 5120.01));
        assert!(!nearly_equal(1680., 840., 1.));
        assert!(nearly_equal(3840., 3840.75, 1.));
        assert!(!nearly_equal(3840., 3841.25, 1.));
    }

    #[test]
    fn controller_dead_zone_and_nonfinite_comparisons() {
        let d = 4. * f64::from(f32::EPSILON);
        assert!(nearly_equal(-0., 0., d));
        assert!(!nearly_equal(d, -d, d));
        assert!(nearly_equal(0.45 * d, -0.45 * d, d));
        assert!(!nearly_equal(0.55 * d, -0.55 * d, d));
        assert!(nearly_equal(-0.012, 0.011, 0.025));
        assert!(!nearly_equal(-0.015, 0.015, 0.025));
        assert!(!nearly_equal(f64::MAX, -f64::MAX, d));
        assert!(!nearly_equal(f64::NAN, f64::NAN, d));
        assert!(!nearly_equal(f64::INFINITY, f64::NEG_INFINITY, d));
        assert!(!nearly_equal(f64::INFINITY, f64::MAX, d));
        assert!(!nearly_equal(1., 1. + f64::EPSILON, -0.01));
        assert!(!nearly_equal(1., 1. + f64::EPSILON, f64::NAN));
    }
}
