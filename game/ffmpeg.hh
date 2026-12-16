#pragma once

#include "performous-core/src/playback.rs.h"
#include "texture.hh"

#include <cstdint>
#include <memory>
#include <stdexcept>

// ffmpeg forward declarations
extern "C" {
  #include <libavutil/avutil.h> // For AVMediaType

  struct AVChannelLayout;
  struct AVCodecContext;
  struct AVFormatContext;
  struct AVFrame;
  struct AVPacket;
  void av_packet_free(AVPacket **);
  struct AVStream;
  void av_frame_free(AVFrame **);
  struct SwrContext;
  void swr_free(struct SwrContext **);
  void swr_close(struct SwrContext *);
  struct SwsContext;
  void sws_freeContext(struct SwsContext *);
}

/// Native FFmpeg handles used exclusively by the owning decoder.
class FFmpeg final: public playback::Codec {
  public:
	// Exceptions thrown by class
	class Error : public std::runtime_error {
	  public:
		Error(const FFmpeg &self, int errorValue, const char *func): std::runtime_error(msgFmt(self, errorValue, func)) {}
		friend struct fmt::formatter<FFmpeg::Error>;
	  private:
		static std::string msgFmt(const FFmpeg &self, int errorValue, const char *func);
	};
	friend Error;

	void inline check(int errorCode, const char* func = "") {
		if (errorCode < 0) throw Error(*this, errorCode, func);
	};
	explicit FFmpeg(fs::path const& filename): m_filename(filename) {}
	explicit FFmpeg(rust::Slice<std::uint8_t const> filename):
		FFmpeg(fs::u8path(std::string(reinterpret_cast<char const*>(filename.data()), filename.size()))) {}

  private:
	playback::StreamInfo probe(bool video) override {
		return open(video ? AVMEDIA_TYPE_VIDEO : AVMEDIA_TYPE_AUDIO);
	}
	playback::StreamInfo open(AVMediaType mediaType);
	playback::GainTags gain_tags() const override;
	void activate(bool generate_pts) override;
	void openAudio(int rate) override;
	double duration() const noexcept override;
	void seek(std::int64_t timestamp, bool flush) override;
	playback::EncodedPacket read_packet() override;
	playback::Status send_packet(bool retry, bool drain) override;
	playback::Status receive(AVMediaType type);
	playback::AudioFrame receive_audio() override;
	playback::AudioBlock convert_audio(bool retry) override;
	playback::VideoFrame receive_video() override;
	void convert_video(rust::Slice<std::uint8_t> pixels, std::uint32_t stride) override;
	void diagnostic(logging::Level level, rust::Slice<std::uint8_t const> message) const override;

	static void avformat_close_input(AVFormatContext *fctx);
	static void avcodec_free_context(AVCodecContext *avctx);

	fs::path m_filename;
	char const* m_openFunction = nullptr;
	// libav-specific variables
	int m_streamId = -1;
	std::unique_ptr<AVFormatContext, decltype(&avformat_close_input)> m_formatContext{nullptr, avformat_close_input};
	std::unique_ptr<AVCodecContext, decltype(&avcodec_free_context)> m_codecContext{nullptr, avcodec_free_context};
	std::unique_ptr<AVPacket, void(*)(AVPacket*)> m_packet{nullptr, [](auto p) { av_packet_free(&p); }};
	std::unique_ptr<AVFrame, void(*)(AVFrame*)> m_frame{nullptr, [](auto p) { av_frame_free(&p); }};
	decltype(m_frame) m_converted{nullptr, m_frame.get_deleter()};
	int m_capacity = 0;
	std::unique_ptr<SwrContext, void(*)(SwrContext*)> m_resampleContext{nullptr, [](auto p) { swr_close(p); swr_free(&p); }};
	std::unique_ptr<SwsContext, void(*)(SwsContext*)> m_swsContext{nullptr, sws_freeContext};
	int m_rate = 0;
};

#if !defined(__PRETTY_FUNCTION__) && defined(_MSC_VER)
#define __PRETTY_FUNCTION__ __FUNCSIG__
#endif

#define FFMPEG_CHECKED(func, args, caller) FFmpeg::check(func args, caller)
