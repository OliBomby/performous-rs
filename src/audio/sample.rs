//! Signed PCM samples use the positive peak as the divisor. The extra
//! negative value therefore lies just below -1 for 16- and 24-bit PCM.
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pcm {
    S16,
    S24,
    S32,
}

impl Pcm {
    const fn peak(self) -> i32 {
        match self {
            Self::S16 => i16::MAX as i32,
            Self::S24 => (1 << 23) - 1,
            Self::S32 => i32::MAX,
        }
    }

    pub fn decode(self, value: i32) -> f32 {
        value as f32 / self.peak() as f32
    }

    pub fn encode(self, sample: f32) -> i32 {
        let peak = self.peak();
        let value = (sample * peak as f32).round() as i32;
        value.clamp(-peak - 1, peak)
    }

    pub fn truncate(self, sample: f32) -> i32 {
        (sample * self.peak() as f32) as i32
    }
}

fn sinc(x: f64) -> f64 {
    let v = PI * x;
    if v.abs() < 1e-10 { 1.0 } else { v.sin() / v }
}

/// Skip the sample altogether outside the kernel support.
pub(super) fn lanczos<const A: usize>(x: f64) -> Option<f64> {
    (x.abs() < A as f64).then(|| sinc(x) * sinc(x / A as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_sixteen_bit_values_round_trip_without_clipping() {
        for value in i16::MIN..=i16::MAX {
            let value = i32::from(value);
            let float = Pcm::S16.decode(value);
            assert_eq!(float.to_bits(), (value as f32 / 32767.).to_bits());
            assert_eq!(Pcm::S16.encode(float), value);
            assert_eq!(Pcm::S16.truncate(float), value);
        }
    }

    #[test]
    fn clipping_rounding_and_negative_full_scale_follow_the_source_format() {
        for pcm in [Pcm::S16, Pcm::S24, Pcm::S32] {
            let peak = pcm.peak();
            assert_eq!(pcm.encode(1.), peak);
            assert_eq!(pcm.encode(1.25), peak);
            assert_eq!(pcm.encode(-1.25), -peak - 1);
            let half = 0.5 / peak as f32;
            assert_eq!(pcm.encode(half), 1);
            assert_eq!(pcm.encode(-half), -1);
            assert_eq!(pcm.truncate(-half), 0);
        }
        assert_eq!(Pcm::S16.encode(-1.), -32767);
        assert!(Pcm::S24.decode(-8388608) < -1.);
    }

    #[test]
    fn monitor_kernel_excludes_both_edges() {
        assert_eq!(lanczos::<2>(0.), Some(1.));
        assert_eq!(lanczos::<2>(-2.), None);
        assert_eq!(lanczos::<2>(2.), None);
        assert_eq!(lanczos::<2>(0.25), lanczos::<2>(-0.25));
    }
}
