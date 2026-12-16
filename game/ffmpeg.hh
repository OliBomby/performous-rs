#pragma once

#include "performous-core/src/playback.rs.h"

#include <cstdint>
#include <memory>
#include <string>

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
	explicit FFmpeg(rust::Slice<std::uint8_t const> filename);

  private:
	void check(int code, char const* function) const;
	playback::StreamInfo probe(bool video) override {
		return open(video ? AVMEDIA_TYPE_VIDEO : AVMEDIA_TYPE_AUDIO);
	}
	playback::StreamInfo open(AVMediaType mediaType);
	playback::GainTags gain_tags() const override;
	void activate(bool generate_pts) override;
	void openAudio(int rate) override;
	std::int64_t duration_micros() const noexcept override;
	std::int32_t seek_backward(std::int64_t timestamp) override;
	void flush() override;
	playback::EncodedPacket read_packet() override;
	playback::CodecCodes codes() const noexcept override;
	rust::Vec<std::uint8_t> error_bytes(std::int32_t code, rust::Str operation) const override;
	std::int32_t send_packet(bool drain) override;
	playback::DecodedFrame receive_frame(bool video) override;
	std::int32_t audio_capacity() override;
	std::int32_t convert_audio(rust::Slice<std::int16_t> stereo) override;
	std::int32_t configure_audio() override;
	std::int32_t init_audio() override;
	std::int32_t convert_video(rust::Slice<std::uint8_t> pixels, std::uint32_t stride) override;
	void diagnostic(logging::Level level, rust::Slice<std::uint8_t const> message) const override;

	static void avformat_close_input(AVFormatContext *fctx);
	static void avcodec_free_context(AVCodecContext *avctx);

	rust::Slice<std::uint8_t const> m_filename;
	char const* m_openFunction = nullptr;
	// libav-specific variables
	int m_streamId = -1;
	std::unique_ptr<AVFormatContext, decltype(&avformat_close_input)> m_formatContext{nullptr, avformat_close_input};
	std::unique_ptr<AVCodecContext, decltype(&avcodec_free_context)> m_codecContext{nullptr, avcodec_free_context};
	std::unique_ptr<AVPacket, void(*)(AVPacket*)> m_packet{nullptr, [](auto p) { av_packet_free(&p); }};
	std::unique_ptr<AVFrame, void(*)(AVFrame*)> m_frame{nullptr, [](auto p) { av_frame_free(&p); }};
	decltype(m_frame) m_converted{nullptr, m_frame.get_deleter()};
	std::unique_ptr<SwrContext, void(*)(SwrContext*)> m_resampleContext{nullptr, [](auto p) { swr_close(p); swr_free(&p); }};
	std::unique_ptr<SwsContext, void(*)(SwsContext*)> m_swsContext{nullptr, sws_freeContext};
};

#if !defined(__PRETTY_FUNCTION__) && defined(_MSC_VER)
#define __PRETTY_FUNCTION__ __FUNCSIG__
#endif
