#include "ffmpeg.hh"

#include "log.hh"

#include <array>
#include <climits>
#include <memory>
#include <stdexcept>
#include <cstdlib>
#include <cstddef>

#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
#endif

extern "C" {
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
#include <libavutil/avutil.h>
#include <libavutil/opt.h>
#include <libavutil/mathematics.h>
#include <libavutil/error.h>
#include <libavutil/replaygain.h>
#include <libavutil/channel_layout.h>
#include <libavutil/samplefmt.h>
}

#define AUDIO_CHANNELS 2

void playback::library_versions(LibraryVersions& versions) noexcept {
	versions.built = {LIBAVUTIL_VERSION_INT, LIBAVCODEC_VERSION_INT, LIBAVFORMAT_VERSION_INT,
		LIBSWRESAMPLE_VERSION_INT, LIBSWSCALE_VERSION_INT};
	versions.running = {avutil_version(), avcodec_version(), avformat_version(), swresample_version(), swscale_version()};
#if (LIBAVFORMAT_VERSION_INT) < (AV_VERSION_INT(58,0,0))
	av_register_all();
#endif
}

std::string FFmpeg::Error::msgFmt(const FFmpeg &self, int errorValue, const char *func) {
		char message[AV_ERROR_MAX_STRING_SIZE];
		av_strerror(errorValue, message, AV_ERROR_MAX_STRING_SIZE);
		return fmt::format("Error processing file={}, error={}({}), in function={}.", self.m_filename, errorValue, message, func);
}

playback::StreamInfo FFmpeg::open(AVMediaType mediaType) {
	if (m_formatContext) throw std::logic_error("Decoder already open");
	m_openFunction = __PRETTY_FUNCTION__;

	av_log_set_level(AV_LOG_ERROR);
	{
		AVFormatContext *avfctx = nullptr;
		FFMPEG_CHECKED(avformat_open_input, (&avfctx, m_filename.u8string().c_str(), nullptr, nullptr), __PRETTY_FUNCTION__);
		m_formatContext.reset(avfctx);
	}
	FFMPEG_CHECKED(avformat_find_stream_info, (m_formatContext.get(), nullptr), __PRETTY_FUNCTION__);
	// Find a track and open the codec
#if (LIBAVFORMAT_VERSION_INT) >= (AV_VERSION_INT(59, 0, 100))
	const
#endif
	AVCodec* codec = nullptr;
	m_streamId = av_find_best_stream(m_formatContext.get(), mediaType, -1, -1, &codec, 0);
	if (m_streamId < 0) throw Error(*this, m_streamId, __PRETTY_FUNCTION__);

	m_codecContext.reset(avcodec_alloc_context3(codec));
	if (!m_codecContext) throw std::bad_alloc();
	check(avcodec_parameters_to_context(m_codecContext.get(), m_formatContext->streams[m_streamId]->codecpar),
		"avcodec_parameters_to_context");
	return {m_formatContext->iformat->name, codec->id == AV_CODEC_ID_H264};
}

void FFmpeg::activate(bool generate_pts) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	if (generate_pts) m_formatContext->flags |= AVFMT_FLAG_GENPTS;
	// Use the codec selected by avcodec_alloc_context3. Preserve the
	// original open() diagnostic if the codec rejects this stream.
	FFMPEG_CHECKED(avcodec_open2, (m_codecContext.get(), nullptr, nullptr), m_openFunction);
	m_codecContext->workaround_bugs = FF_BUG_AUTODETECT;
}

playback::GainTags FFmpeg::gain_tags() const {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	auto const& stream = *m_formatContext->streams[m_streamId];
	auto* tag = av_dict_get(stream.metadata, "R128_TRACK_GAIN", nullptr, 0);
	double r128 = tag && tag->value ? std::strtod(tag->value, nullptr) : 0.0;
	// FFmpeg stores track_gain first. Pass the original bytes so even a
	// truncated or unaligned side-data block is safe to inspect.
	static_assert(offsetof(AVReplayGain, track_gain) == 0 && sizeof(AVReplayGain::track_gain) == 4);
	rust::Slice<std::uint8_t const> bytes{};
#if LIBAVFORMAT_VERSION_MAJOR < 61
#if LIBAVFORMAT_VERSION_MAJOR <= 58
	int size = 0;
#else
	std::size_t size = 0;
#endif
	auto* data = av_stream_get_side_data(&stream, AV_PKT_DATA_REPLAYGAIN, &size);
	if (data && size > 0) bytes = {data, static_cast<std::size_t>(size)};
#else
	auto const& params = *stream.codecpar;
	auto* data = av_packet_side_data_get(params.coded_side_data, params.nb_coded_side_data, AV_PKT_DATA_REPLAYGAIN);
	if (data && data->data) bytes = {data->data, data->size};
#endif
	return {r128, bytes};
}

void FFmpeg::openAudio(int rate) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	m_rate = rate;
	m_resampleContext.reset(swr_alloc());
	if (!m_resampleContext) throw std::runtime_error("Cannot create resampling context");

#if (LIBAVUTIL_VERSION_INT) >= (AV_VERSION_INT(57,28,100)) // ffmpeg 5.1
	struct Layout: AVChannelLayout {
		Layout(): AVChannelLayout{} {}
		~Layout() { av_channel_layout_uninit(this); }
	};
	Layout inLayout, outLayout;
	if (m_codecContext->ch_layout.order != AV_CHANNEL_ORDER_UNSPEC) {
		FFMPEG_CHECKED(av_channel_layout_copy, (&inLayout, &m_codecContext->ch_layout), __PRETTY_FUNCTION__);
	}
	else {
		av_channel_layout_default(&inLayout, m_codecContext->ch_layout.nb_channels);
	}
	av_channel_layout_default(&outLayout, AUDIO_CHANNELS);
	FFMPEG_CHECKED(av_opt_set_chlayout, (m_resampleContext.get(), "in_chlayout", &inLayout, 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(av_opt_set_chlayout, (m_resampleContext.get(), "out_chlayout", &outLayout, 0), __PRETTY_FUNCTION__);
#else
	FFMPEG_CHECKED(av_opt_set_int, (m_resampleContext.get(), "in_channel_layout", m_codecContext->channel_layout ? static_cast<std::int64_t>(m_codecContext->channel_layout) : av_get_default_channel_layout(m_codecContext->channels), 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(av_opt_set_int, (m_resampleContext.get(), "out_channel_layout", av_get_default_channel_layout(AUDIO_CHANNELS), 0), __PRETTY_FUNCTION__);
#endif
	FFMPEG_CHECKED(av_opt_set_int, (m_resampleContext.get(), "in_sample_rate", m_codecContext->sample_rate, 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(av_opt_set_int, (m_resampleContext.get(), "out_sample_rate", static_cast<int>(m_rate), 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(av_opt_set_sample_fmt, (m_resampleContext.get(), "in_sample_fmt", m_codecContext->sample_fmt, 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(av_opt_set_sample_fmt, (m_resampleContext.get(), "out_sample_fmt", AV_SAMPLE_FMT_S16, 0), __PRETTY_FUNCTION__);
	FFMPEG_CHECKED(swr_init, (m_resampleContext.get()), __PRETTY_FUNCTION__);
}

double FFmpeg::duration() const noexcept { return m_formatContext ? double(m_formatContext->duration) / double(AV_TIME_BASE) : 0.; }

void FFmpeg::avformat_close_input(AVFormatContext *fctx) {
	if (fctx) ::avformat_close_input(&fctx);
}
void FFmpeg::avcodec_free_context(AVCodecContext *avctx) {
	if (avctx == nullptr) return;
	::avcodec_free_context(&avctx);
}

void FFmpeg::diagnostic(logging::Level level, rust::Slice<std::uint8_t const> message) const {
	logging::record(logging::System::FFMPEG, level, message);
}

playback::EncodedPacket FFmpeg::read_packet() {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	if (!m_packet) m_packet.reset(av_packet_alloc());
	if (!m_packet) throw std::bad_alloc();
	av_packet_unref(m_packet.get());
	auto ret = av_read_frame(m_formatContext.get(), m_packet.get());
	if (ret == AVERROR_EOF) return {playback::Packet::End, 0};
	check(ret, "av_read_frame");
	if (m_packet->stream_index != m_streamId) return {playback::Packet::Other, 0};
	return {m_packet->flags & AV_PKT_FLAG_KEY ? playback::Packet::Keyframe : playback::Packet::Predictive, m_packet->dts};
}

playback::Status FFmpeg::send_packet(bool retry, bool drain) {
	if (!m_packet || (!drain && m_packet->stream_index != m_streamId)) throw std::logic_error("Missing packet");
	auto ret = avcodec_send_packet(m_codecContext.get(), drain ? nullptr : m_packet.get());
	if (!retry && ret == AVERROR_EOF) return playback::Status::End;
	if (!retry && ret == AVERROR(EAGAIN)) return playback::Status::Again;
	check(ret, "avcodec_send_packet");
	return playback::Status::Ready;
}

void FFmpeg::seek(std::int64_t timestamp, bool flush) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	check(av_seek_frame(m_formatContext.get(), -1, timestamp, AVSEEK_FLAG_BACKWARD), "av_seek_frame");
	if (flush) avcodec_flush_buffers(m_codecContext.get());
}

playback::Status FFmpeg::receive(AVMediaType type) {
	if (!m_codecContext || m_codecContext->codec_type != type) throw std::logic_error("Wrong decoder type");
	if (!m_frame) m_frame.reset(av_frame_alloc());
	if (!m_frame) throw std::bad_alloc();
	auto ret = avcodec_receive_frame(m_codecContext.get(), m_frame.get());
	if (ret == AVERROR_EOF) return playback::Status::End;
	if (ret == AVERROR(EAGAIN)) return playback::Status::Again;
	check(ret, "avcodec_receive_frame");
	return playback::Status::Ready;
}

playback::VideoFrame FFmpeg::receive_video() {
	auto status = receive(AVMEDIA_TYPE_VIDEO);
	if (status != playback::Status::Ready) return {status, 0, 0, 0, 0, 0.};
	auto const& stream = *m_formatContext->streams[m_streamId];
	return {status, m_frame->width, m_frame->height, m_frame->pts, stream.start_time, av_q2d(stream.time_base)};
}

void FFmpeg::convert_video(rust::Slice<std::uint8_t> pixels, std::uint32_t stride) {
	auto* frame = m_frame.get();
	if (!frame || frame->width <= 0 || frame->height <= 0 ||
	    stride > INT_MAX || stride / 3 < static_cast<unsigned>(frame->width) ||
	    pixels.size() < std::uint64_t(stride) * static_cast<unsigned>(frame->height) + 64)
		throw std::runtime_error("Invalid RGB frame buffer");
	// A decoder can change format or dimensions mid-stream. The cached
	// converter consumes the previous context, including on failure.
	auto format = static_cast<AVPixelFormat>(frame->format);
	if (!frame->data[0] || !sws_isSupportedInput(format))
		throw std::runtime_error("Invalid video pixel format");
	m_swsContext.reset(sws_getCachedContext(m_swsContext.release(),
		frame->width, frame->height, format, frame->width, frame->height,
		AV_PIX_FMT_RGB24, SWS_POINT, nullptr, nullptr, nullptr));
	if (!m_swsContext) throw std::runtime_error("Cannot initialize video conversion");
	std::array<std::uint8_t*, 4> planes{pixels.data()};
	std::array<int, 4> strides{static_cast<int>(stride)};
	int rows = sws_scale(m_swsContext.get(), frame->data, frame->linesize, 0,
		frame->height, planes.data(), strides.data());
	check(rows, "sws_scale");
	if (rows != frame->height) throw std::runtime_error("Incomplete video frame");
}

playback::AudioFrame FFmpeg::receive_audio() {
	if (!m_resampleContext) throw std::logic_error("Missing resampler");
	auto status = receive(AVMEDIA_TYPE_AUDIO);
	if (status != playback::Status::Ready) return {status, 0, 0, 0, 0., 0};
	auto const& stream = *m_formatContext->streams[m_streamId];
	return {status, m_frame->nb_samples, m_frame->pts, stream.start_time, av_q2d(stream.time_base), m_rate};
}

playback::AudioBlock FFmpeg::convert_audio(bool retry) {
	using playback::Conversion;
	if (!m_resampleContext || !m_frame) throw std::logic_error("Missing audio frame");
	auto* frame = m_frame.get();
	// Channel counts, sample rates and formats can change at packet
	// boundaries. A planar stereo resampler would dereference a missing
	// second plane on the first mono frame. Validate before conversion.
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57,28,100)
	auto channels = frame->ch_layout.nb_channels;
	if (frame->ch_layout.order == AV_CHANNEL_ORDER_UNSPEC)
		av_channel_layout_default(&frame->ch_layout, channels);
#else
	auto channels = frame->channels;
	if (!frame->channel_layout) frame->channel_layout = av_get_default_channel_layout(channels);
#endif
	auto format = static_cast<AVSampleFormat>(frame->format);
	if (channels <= 0 || !av_get_bytes_per_sample(format) || frame->sample_rate <= 0 ||
	    frame->nb_samples < 0 || !frame->extended_data)
		throw std::runtime_error("Invalid decoded audio frame");
	if (frame->nb_samples == 0) return {Conversion::Empty, {}};
	auto planes = av_sample_fmt_is_planar(format) ? channels : 1;
	for (int i = 0; i < planes; ++i)
		if (!frame->extended_data[i]) throw std::runtime_error("Missing decoded audio plane");

	if (!m_converted) m_converted.reset(av_frame_alloc());
	if (!m_converted) throw std::bad_alloc();
	auto* converted = m_converted.get();
	auto* context = m_resampleContext.get();
	if (retry) {
		check(swr_config_frame(context, converted, frame), "swr_config_frame");
		check(swr_init(context), "swr_init");
	}
	int capacity = swr_get_out_samples(context, frame->nb_samples);
	check(capacity, "swr_get_out_samples");
	if (capacity == 0) return {Conversion::Empty, {}};
	if (capacity > m_capacity) {
		av_frame_unref(converted);
		m_capacity = 0;
		converted->format = AV_SAMPLE_FMT_S16;
		converted->sample_rate = m_rate;
		converted->nb_samples = capacity;
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57,28,100)
		av_channel_layout_default(&converted->ch_layout, AUDIO_CHANNELS);
#else
		converted->channel_layout = AV_CH_LAYOUT_STEREO;
		converted->channels = AUDIO_CHANNELS;
#endif
		check(av_frame_get_buffer(converted, 0), "av_frame_get_buffer");
		m_capacity = capacity;
	}
	converted->nb_samples = capacity;
	int result = swr_convert_frame(context, converted, frame);
	if (!retry && result == AVERROR_INPUT_CHANGED) return {Conversion::Changed, {}};
	check(result, "swr_convert_frame");
	auto count = converted->nb_samples;
	if (count < 0 || count > capacity || !converted->data[0] ||
	    std::int64_t(count) * AUDIO_CHANNELS * 2 > converted->linesize[0])
		throw std::runtime_error("Invalid converted audio frame");
	return {Conversion::Ready, {reinterpret_cast<std::int16_t const*>(converted->data[0]),
		static_cast<std::size_t>(count) * AUDIO_CHANNELS}};
}

#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
