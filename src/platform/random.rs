//! Audio, lyrics, instruments and song ordering share the desktop CRT sequence.
//! Keep the precision and order of each conversion used by the game.

// SAFETY: These CRT calls take and return only native scalar values.
// The desktop seeds the sequence before starting the game workers.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn rand() -> libc::c_int;
    #[cfg(performous_desktop)]
    safe fn srand(seed: libc::c_uint);
}

#[cfg(performous_desktop)]
pub(crate) fn seed() {
    use std::time::SystemTime;
    let seconds = match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(value) => value.as_secs() as u32,
        Err(error) => {
            let before = error.duration();
            (before.as_secs() as u32)
                .wrapping_neg()
                .wrapping_sub(u32::from(before.subsec_nanos() != 0))
        }
    };
    srand(seconds);
}

pub(crate) struct Sample {
    value: i32,
    maximum: i32,
}

pub(crate) fn draw() -> Sample {
    // The Windows CRT owns one sequence per thread and glibc serializes
    // calls. Other C runtimes can share an unguarded process-wide state.
    #[cfg(not(any(windows, all(target_os = "linux", target_env = "gnu"))))]
    let _guard = {
        static SEQUENCE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        SEQUENCE.lock().unwrap_or_else(|e| e.into_inner())
    };
    Sample {
        value: rand(),
        maximum: libc::RAND_MAX,
    }
}

pub(crate) fn index() -> i32 {
    draw().value
}

impl Sample {
    pub(crate) fn unit(&self) -> f64 {
        f64::from(self.value) / f64::from(self.maximum)
    }

    pub(crate) fn centered(&self) -> f32 {
        self.value as f32 / self.maximum as f32 - 0.5
    }

    pub(crate) fn dither(&self, length: f64) -> f64 {
        length * 0.1 * f64::from(self.value) / f64::from(self.maximum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_uses_the_host_range_and_the_original_precision() {
        for maximum in [32767, i32::MAX] {
            for value in [0, 157, maximum / 2, maximum] {
                let sample = Sample { value, maximum };
                assert_eq!(sample.unit(), f64::from(value) / f64::from(maximum));
                assert_eq!(sample.centered(), value as f32 / maximum as f32 - 0.5);
                let length = 512.0 / 44100.0;
                assert_eq!(
                    sample.dither(length),
                    length * 0.1 * f64::from(value) / f64::from(maximum)
                );
            }
        }
    }
}
