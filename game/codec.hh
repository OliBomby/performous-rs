#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <stdexcept>

namespace logging { enum class Level: std::uint8_t; }
namespace playback {
	struct CodecCodes;
	struct StreamInfo;
	struct EncodedPacket;
	struct DecodedFrame;
	struct AudioBlock;
	struct GainTags;
	struct LibraryVersions;

	// Constructed, used and destroyed on one thread. No implementation
	// retains references to the queues or to the filename slice.
	struct Codec {
		virtual ~Codec() = default;
		virtual StreamInfo probe(bool video) = 0;
		virtual GainTags gain_tags() const = 0;
		virtual void activate(bool generate_pts) = 0;
		virtual std::int64_t duration_micros() const noexcept = 0;
		virtual void openAudio(int rate) = 0;
		virtual std::int32_t seek_backward(std::int64_t timestamp) = 0;
		virtual void flush() = 0;
		virtual EncodedPacket read_packet() = 0;
		virtual CodecCodes codes() const noexcept = 0;
		virtual rust::Vec<std::uint8_t> error_bytes(std::int32_t, rust::Str) const = 0;
		virtual std::int32_t send_packet(bool drain) = 0;
		virtual DecodedFrame receive_frame(bool video) = 0;
		// The output slice borrows the codec until its next mutable call.
		virtual AudioBlock convert_audio() = 0;
		virtual std::int32_t configure_audio() = 0;
		virtual std::int32_t init_audio() = 0;
		virtual std::int32_t convert_video(rust::Slice<std::uint8_t> pixels, std::uint32_t stride) = 0;
		virtual void diagnostic(logging::Level level, rust::Slice<std::uint8_t const> message) const = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	// Standalone Cargo tests link the queue and timeline without FFmpeg.
	// MinGW also resolves unused CXX entry points in this translation unit.
	inline void library_versions(LibraryVersions&) noexcept {}
	inline std::unique_ptr<Codec> make_codec(rust::Slice<std::uint8_t const>) {
		throw std::runtime_error("Opening media requires the Performous desktop build");
	}
#else
	void library_versions(LibraryVersions& versions) noexcept;
	std::unique_ptr<Codec> make_codec(rust::Slice<std::uint8_t const> filename);
#endif
}
