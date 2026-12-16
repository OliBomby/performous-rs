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
	void openAudio(int rate);
	std::unique_ptr<playback::Resampler> resampler(int rate) override;
	std::int64_t duration_micros() const noexcept override;
	std::int32_t seek_backward(std::int64_t timestamp) override;
	void flush() override;
	playback::EncodedPacket read_packet() override;
	playback::CodecCodes codes() const noexcept override;
	rust::Vec<std::uint8_t> error_bytes(std::int32_t code, rust::Str operation) const override;
	std::int32_t send_packet(bool drain) override;
	playback::DecodedFrame receive_frame(playback::Resampler* audio);
	playback::DecodedFrame receive_audio(playback::Resampler& audio) override { return receive_frame(&audio); }
	playback::DecodedFrame receive_video() override { return receive_frame(nullptr); }
	void describe_audio(playback::DecodedFrame&, playback::Resampler&);
	std::int32_t audio_capacity(playback::Resampler&) override;
	std::int32_t convert_audio(playback::Resampler&, rust::Slice<std::int16_t> stereo) override;
	std::int32_t configure_audio(playback::Resampler&) override;
	std::int32_t init_audio(playback::Resampler&) override;
	std::unique_ptr<playback::VideoScaler> video_scaler() const override;
	std::int32_t convert_video(playback::VideoScaler& scaler, rust::Slice<std::uint8_t> pixels, std::uint32_t stride) override;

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
	// Only populated while openAudio runs. Keep its original signature
	// for platform-specific FFmpeg failure messages.
	std::unique_ptr<playback::Resampler> m_opening;
};

#if !defined(__PRETTY_FUNCTION__) && defined(_MSC_VER)
#define __PRETTY_FUNCTION__ __FUNCSIG__
#endif
