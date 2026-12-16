//! Decoder startup and the one-time FFmpeg library report.
use super::{
    DecoderStop, TimestampMode,
    decoder::track_gain,
    ffi::{self, Codec, Track},
    timestamp_mode,
};
use crate::logging::{
    ffi::{Level, System},
    record,
};
use std::fmt::Write;
use std::io::{self, Error};
use std::pin::Pin;
use std::sync::{Mutex, Once};

pub(super) fn initialize() {
    static INITIALIZE: Once = Once::new();
    INITIALIZE.call_once(|| {
        let mut versions = ffi::LibraryVersions::default();
        ffi::library_versions(&mut versions);
        let message = library_report(versions.built, versions.running);
        record(System::FFMPEG, Level::Info, message.as_bytes());
    });
}

pub(super) struct AudioInfo {
    pub track: Track,
    pub resampler: cxx::UniquePtr<ffi::Resampler>,
    pub duration: f64,
    pub gain: f32,
}

// These names are part of the original decoder diagnostics. GCC
// expands the filesystem namespace while Clang preserves the alias.
const OPERATIONS: (&str, &str) = if cfg!(target_env = "msvc") {
    (
        "public: __cdecl FFmpeg::FFmpeg(class std::filesystem::path const &,int)",
        "public: __cdecl AudioFFmpeg::AudioFFmpeg(class std::filesystem::path const &,int,class std::function<void __cdecl(short const *,__int64,__int64)>)",
    )
} else if cfg!(performous_clang) {
    (
        "FFmpeg::FFmpeg(const fs::path &, int)",
        "AudioFFmpeg::AudioFFmpeg(const fs::path &, int, AudioCb)",
    )
} else {
    (
        "FFmpeg::FFmpeg(const std::filesystem::__cxx11::path&, int)",
        "AudioFFmpeg::AudioFFmpeg(const std::filesystem::__cxx11::path&, int, AudioCb)",
    )
};

const OPEN_INPUT: &str = OPERATIONS.0;
const OPEN_AUDIO: &str = OPERATIONS.1;

impl Codec<'_> {
    fn check_open(&self, code: i32) -> io::Result<()> {
        if code < 0 {
            return Err(self.codec_failure(code, OPEN_INPUT));
        }
        Ok(())
    }

    fn start_decoder(
        mut self: Pin<&mut Self>,
        video: Option<&DecoderStop>,
    ) -> io::Result<(Track, TimestampMode, f32)> {
        // Buffered probes can succeed even after an interrupt. Stop before
        // starting another blocking operation or opening a displaced codec.
        let check_active = || -> io::Result<()> {
            if video.is_some_and(DecoderStop::stopped) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        };
        let result = self.as_mut().open_input().map_err(Error::other)?;
        self.check_open(result)?;
        check_active()?;
        let result = self.as_mut().discover_streams().map_err(Error::other)?;
        self.check_open(result)?;
        check_active()?;
        let stream = self.as_mut().probe(video.is_some()).map_err(Error::other)?;
        let track = stream.track;
        let mode = timestamp_mode(stream.format, video.is_some(), stream.h264);
        self.check_open(track.index)?;
        let result = self.as_mut().copy_parameters().map_err(Error::other)?;
        if result < 0 {
            return Err(self.codec_failure(result, "avcodec_parameters_to_context"));
        }
        check_active()?;
        let gain = if crate::settings::normalize_songs() {
            let tags = self.gain_tags().map_err(Error::other)?;
            track_gain(super::gain_tag::r128(tags.r128), tags.replay)
        } else {
            1.0
        };

        // Older FFmpeg requires serialization of avcodec_open2 alone. Keep
        // file I/O, stream discovery and resampler setup outside this lock.
        static OPEN: Mutex<()> = Mutex::new(());
        let result = {
            let _guard = OPEN.lock().unwrap_or_else(|e| e.into_inner());
            check_active()?;
            // Generated timestamps would put reordered AVI pictures in decode order.
            self.as_mut().activate(mode != TimestampMode::AviH264)
        }
        .map_err(Error::other)?;
        self.check_open(result)?;
        Ok((track, mode, gain))
    }

    pub(super) fn open_video(
        self: Pin<&mut Self>,
        quit: &DecoderStop,
    ) -> io::Result<(Track, TimestampMode)> {
        self.start_decoder(Some(quit))
            .map(|(track, mode, _)| (track, mode))
    }

    fn duration(&self) -> f64 {
        self.duration_micros() as f64 / super::decoder::MICROS_PER_SECOND
    }

    pub(super) fn probe_duration(mut self: Pin<&mut Self>) -> io::Result<f64> {
        self.as_mut().start_decoder(None)?;
        Ok(self.duration())
    }

    pub(super) fn open_audio(mut self: Pin<&mut Self>, rate: i32) -> io::Result<AudioInfo> {
        let (track, _, gain) = self.as_mut().start_decoder(None)?;
        let mut resampler = self.as_mut().resampler(rate).map_err(Error::other)?;
        if resampler.is_null() {
            return Err(Error::other("Cannot create resampling context"));
        }
        // A rejected input layout must stop setup before configuring
        // the stereo output, rates or formats.
        use ffi::AudioOption;
        for option in [
            AudioOption::InputLayout,
            AudioOption::OutputLayout,
            AudioOption::InputRate,
            AudioOption::OutputRate,
            AudioOption::InputFormat,
            AudioOption::OutputFormat,
        ] {
            let code = self
                .as_mut()
                .set_audio_option(resampler.pin_mut(), option)
                .map_err(Error::other)?;
            if code < 0 {
                return Err(self.codec_failure(code, OPEN_AUDIO));
            }
        }
        let result = self
            .as_mut()
            .init_audio(resampler.pin_mut())
            .map_err(Error::other)?;
        if result < 0 {
            return Err(self.codec_failure(result, OPEN_AUDIO));
        }
        Ok(AudioInfo {
            track,
            resampler,
            duration: self.duration(),
            gain,
        })
    }
}

fn library_report(built: [u32; 5], running: [u32; 5]) -> String {
    const NAMES: [&str; 5] = [
        "libavutil",
        "libavcodec",
        "libavformat",
        "libswresample",
        "libswscale",
    ];
    // The original version comparison excludes libswresample, but when
    // another library differs all five runtime versions are printed.
    let mismatched = [0, 1, 2, 4].into_iter().any(|i| built[i] != running[i]);
    let mut report = String::new();
    for (i, name) in NAMES.into_iter().enumerate() {
        let version = |v: u32| format!("{}.{}.{}", v >> 16, (v >> 8) & 255, v & 255);
        write!(report, "\n             └---{name}: {}", version(built[i])).unwrap();
        if mismatched {
            write!(report, "/{}", version(running[i])).unwrap();
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_shows_all_runtime_versions_only_for_a_compared_library_mismatch() {
        let built = [0x390264, 0x3b0a65, 0x3b0100, 0x040300, 0x060201];
        let mut running = built;
        running[3] += 1;
        assert_eq!(
            library_report(built, running),
            concat!(
                "\n             └---libavutil: 57.2.100",
                "\n             └---libavcodec: 59.10.101",
                "\n             └---libavformat: 59.1.0",
                "\n             └---libswresample: 4.3.0",
                "\n             └---libswscale: 6.2.1",
            )
        );
        running[4] += 1;
        let message = library_report(built, running);
        assert_eq!(message.matches('/').count(), 5);
        assert!(message.contains("libswresample: 4.3.0/4.3.1"));
        assert!(message.ends_with("libswscale: 6.2.1/6.2.2"));
    }
}
