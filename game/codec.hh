#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <stdexcept>

#ifdef PERFORMOUS_SCRIPTED_FRAMES
namespace logging { enum class Level: std::uint8_t; }
#endif
struct SwsContext;
struct SwrContext;
struct AVFrame;

namespace playback {
	// Opaque to the reader. A scaler never borrows a decoded picture.
	struct VideoScaler {
		std::unique_ptr<SwsContext, void(*)(SwsContext*)> context{nullptr, nullptr};
		int width = 0, height = 0, format = 0;
	};

	// The output descriptor carries format information only. Sample storage
	// belongs to the reader and is lent to convert_audio for a single call.
	struct Resampler {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual ~Resampler() = default;
#endif
		std::unique_ptr<AVFrame, void(*)(AVFrame*)> output{nullptr, nullptr};
		std::unique_ptr<SwrContext, void(*)(SwrContext*)> context{nullptr, nullptr};
	};

	enum class AudioOption: std::uint8_t;
	struct DecoderStop;
	struct CameraMode;
	struct ErrorDetails;
	struct StreamInfo;
	struct EncodedPacket;
	struct DecodedFrame;
	struct GainTags;
	struct LibraryVersions;

	// Constructed, used and destroyed on one thread. Rust keeps the
	// NUL-terminated filename alive until the codec has been destroyed.
	struct Codec {
		virtual ~Codec() = default;
		virtual void camera_mode(CameraMode&) const {}
		virtual std::int32_t open_input() = 0;
		virtual std::int32_t discover_streams() = 0;
		virtual StreamInfo probe(bool video) = 0;
		virtual std::int32_t copy_parameters() = 0;
		virtual GainTags gain_tags() const = 0;
		virtual std::int32_t activate(bool generate_pts) = 0;
		virtual std::int64_t duration_micros() const noexcept = 0;
		virtual std::unique_ptr<Resampler> resampler(int rate) = 0;
		virtual std::int32_t set_audio_option(Resampler&, AudioOption) = 0;
		virtual std::int32_t seek_backward(std::int64_t timestamp) = 0;
		virtual void flush() = 0;
		virtual EncodedPacket read_packet() = 0;
		virtual ErrorDetails error_details(std::int32_t) const noexcept = 0;
		virtual std::int32_t send_packet(bool drain) = 0;
		virtual DecodedFrame receive_audio(Resampler&) = 0;
		virtual DecodedFrame receive_video() = 0;
		// Counts are stereo frames or a negative FFmpeg error. Conversion
		// borrows the interleaved destination only for the duration of the call.
		virtual std::int32_t audio_capacity(Resampler&) = 0;
		virtual std::int32_t convert_audio(Resampler&, rust::Slice<std::int16_t> stereo) = 0;
		virtual std::int32_t configure_audio(Resampler&) = 0;
		virtual std::int32_t init_audio(Resampler&) = 0;
		virtual std::unique_ptr<VideoScaler> video_scaler() const = 0;
		virtual std::int32_t convert_video(VideoScaler& scaler, rust::Slice<std::uint8_t> pixels, std::uint32_t stride) = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		// Scripted decoders collect failures on their own worker thread.
		virtual bool capture_diagnostic(logging::Level, rust::Slice<std::uint8_t const>) const { return false; }
#endif
	};
#ifdef PERFORMOUS_CORE_ONLY
	// Standalone Cargo tests link the queue and timeline without FFmpeg.
	// MinGW also resolves unused CXX entry points in this translation unit.
	inline rust::String camera_name(std::int32_t) { return {}; }
	inline std::unique_ptr<Codec> camera_codec(DecoderStop const&, rust::Str, rust::Str, rust::Str) { return {}; }
	inline void library_versions(LibraryVersions&) noexcept {}
	inline std::unique_ptr<Codec> make_codec(rust::Slice<std::uint8_t const>, DecoderStop const&) {
		throw std::runtime_error("Opening media requires the Performous desktop build");
	}
#else
	rust::String camera_name(std::int32_t id);
	std::unique_ptr<Codec> camera_codec(DecoderStop const&, rust::Str, rust::Str, rust::Str);
	void library_versions(LibraryVersions& versions) noexcept;
	std::unique_ptr<Codec> make_codec(rust::Slice<std::uint8_t const> filename, DecoderStop const& stop);
#endif
}
