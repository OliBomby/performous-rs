#include "ffmpeg.hh"

#include <array>
#include <cerrno>
#include <climits>
#include <memory>
#include <stdexcept>
#include <cstring>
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

FFmpeg::FFmpeg(rust::Slice<std::uint8_t const> filename, playback::DecoderStop const& stop):
	m_filename(filename), m_stop(stop) {
	if (filename.empty() || filename[filename.size() - 1] != 0)
		throw std::invalid_argument("Expected a terminated media path");
}

std::unique_ptr<playback::Codec> playback::camera_codec(DecoderStop const& stop, rust::Str driver, rust::Str path, rust::Str size) {
	return std::make_unique<FFmpeg>(stop, driver, path, size);
}

FFmpeg::FFmpeg(playback::DecoderStop const& stop, rust::Str driver, rust::Str path, rust::Str size):
	m_driver(driver), m_device(path), m_size(size),
	m_filename(reinterpret_cast<std::uint8_t const*>(m_device.c_str()), m_device.size() + 1), m_stop(stop) {}

void FFmpeg::camera_mode(playback::CameraMode& mode) const {
	if (!m_stream || !m_codecContext) throw std::logic_error("Camera is closed");
	mode.width = m_codecContext->width;
	mode.height = m_codecContext->height;
	auto fps = av_guess_frame_rate(m_formatContext.get(), m_formatContext->streams[m_stream->index], nullptr);
	mode.fps = fps.den ? av_q2d(fps) : 0.;
#ifdef SAVE_WEBCAM_VIDEO
	mode.record = true;
#endif
}

playback::ErrorDetails FFmpeg::error_details(std::int32_t code) const noexcept {
	playback::ErrorDetails details{{m_filename.data(), m_filename.size() - 1}, {}};
	static_assert(AV_ERROR_MAX_STRING_SIZE == std::tuple_size_v<decltype(details.message)>);
	av_strerror(code, reinterpret_cast<char*>(details.message.data()), details.message.size());
	return details;
}

std::int32_t FFmpeg::open_input() {
	if (m_formatContext) throw std::logic_error("Decoder already open");
	av_log_set_level(AV_LOG_ERROR);
	auto* context = avformat_alloc_context();
	if (!context) return AVERROR(ENOMEM);
	context->interrupt_callback.opaque = this;
	context->interrupt_callback.callback = [](void* owner) -> int {
		return static_cast<FFmpeg const*>(owner)->m_stop.stopped();
	};
	auto* driver = m_driver.empty() ? nullptr : av_find_input_format(m_driver.c_str());
	if (!m_driver.empty() && !driver) {
		avformat_free_context(context);
		return AVERROR_DEMUXER_NOT_FOUND;
	}
	AVDictionary* options = nullptr;
	if (!m_size.empty()) av_dict_set(&options, "video_size", m_size.c_str(), 0);
	auto code = avformat_open_input(&context, reinterpret_cast<char const*>(m_filename.data()), driver, &options);
	av_dict_free(&options);
	m_formatContext.reset(context);
	return code;
}

std::int32_t FFmpeg::discover_streams() {
	if (!m_formatContext) throw std::logic_error("Decoder is closed");
	return avformat_find_stream_info(m_formatContext.get(), nullptr);
}

playback::StreamInfo FFmpeg::probe(bool video) {
	if (!m_formatContext) throw std::logic_error("Decoder is closed");
	auto const mediaType = video ? AVMEDIA_TYPE_VIDEO : AVMEDIA_TYPE_AUDIO;
#if (LIBAVFORMAT_VERSION_INT) >= (AV_VERSION_INT(59, 0, 100))
	const
#endif
	AVCodec* codec = nullptr;
	auto const index = av_find_best_stream(m_formatContext.get(), mediaType, -1, -1, &codec, 0);
	if (index < 0) return {"", false, {index, 0, 0, 0}};
	m_stream = m_formatContext->streams[index];

	m_codecContext.reset(avcodec_alloc_context3(codec));
	if (!m_codecContext) throw std::bad_alloc();
	return {m_formatContext->iformat->name, codec->id == AV_CODEC_ID_H264,
	        {index, AVERROR_EOF, AVERROR(EAGAIN), AVERROR_INPUT_CHANGED}};
}

std::int32_t FFmpeg::copy_parameters() {
	if (!m_codecContext || !m_stream) throw std::logic_error("Decoder is closed");
	return avcodec_parameters_to_context(m_codecContext.get(), m_stream->codecpar);
}

std::int32_t FFmpeg::activate(bool generate_pts) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	if (generate_pts) m_formatContext->flags |= AVFMT_FLAG_GENPTS;
	auto code = avcodec_open2(m_codecContext.get(), nullptr, nullptr);
	if (code >= 0) m_codecContext->workaround_bugs = FF_BUG_AUTODETECT;
	return code;
}

playback::GainTags FFmpeg::gain_tags() const {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	auto const& stream = *m_stream;
	auto* tag = av_dict_get(stream.metadata, "R128_TRACK_GAIN", nullptr, 0);
	rust::Slice<std::uint8_t const> r128{};
	if (tag && tag->value)
		r128 = {reinterpret_cast<std::uint8_t const*>(tag->value), std::strlen(tag->value)};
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

std::unique_ptr<playback::Resampler> FFmpeg::resampler(int rate) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	auto converter = std::make_unique<playback::Resampler>();
	auto& audio = *converter;
	audio.context = {swr_alloc(), [](auto p) { swr_close(p); swr_free(&p); }};
	if (!audio.context) return {};
	// Keep the output descriptor across input format changes. PCM storage
	// is borrowed from the Rust reader only while converting a frame.
	audio.output = {av_frame_alloc(), m_frame.get_deleter()};
	if (!audio.output) throw std::bad_alloc();
	audio.output->format = AV_SAMPLE_FMT_S16;
	audio.output->sample_rate = rate;
	return converter;
}

std::int32_t FFmpeg::set_audio_option(playback::Resampler& audio, playback::AudioOption option) {
	if (!m_codecContext || !audio.context || !audio.output) throw std::logic_error("Missing resampler");
	using playback::AudioOption;
	switch (option) {
		case AudioOption::InputRate:
			return av_opt_set_int(audio.context.get(), "in_sample_rate", m_codecContext->sample_rate, 0);
		case AudioOption::OutputRate:
			return av_opt_set_int(audio.context.get(), "out_sample_rate", audio.output->sample_rate, 0);
		case AudioOption::InputFormat:
			return av_opt_set_sample_fmt(audio.context.get(), "in_sample_fmt", m_codecContext->sample_fmt, 0);
		case AudioOption::OutputFormat:
			return av_opt_set_sample_fmt(audio.context.get(), "out_sample_fmt", AV_SAMPLE_FMT_S16, 0);
		case AudioOption::InputLayout: {
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57,28,100)
			// av_opt_set_chlayout copies the descriptor. Only synthesize a
			// temporary layout when the decoder reports a channel count alone.
			auto const& input = m_codecContext->ch_layout;
			if (input.order != AV_CHANNEL_ORDER_UNSPEC)
				return av_opt_set_chlayout(audio.context.get(), "in_chlayout", &input, 0);
			AVChannelLayout fallback{};
			av_channel_layout_default(&fallback, input.nb_channels);
			auto code = av_opt_set_chlayout(audio.context.get(), "in_chlayout", &fallback, 0);
			av_channel_layout_uninit(&fallback);
			return code;
#else
			auto layout = m_codecContext->channel_layout ? static_cast<std::int64_t>(m_codecContext->channel_layout)
			    : av_get_default_channel_layout(m_codecContext->channels);
			return av_opt_set_int(audio.context.get(), "in_channel_layout", layout, 0);
#endif
		}
		case AudioOption::OutputLayout:
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57,28,100)
			av_channel_layout_default(&audio.output->ch_layout, AUDIO_CHANNELS);
			return av_opt_set_chlayout(audio.context.get(), "out_chlayout", &audio.output->ch_layout, 0);
#else
			audio.output->channel_layout = AV_CH_LAYOUT_STEREO;
			audio.output->channels = AUDIO_CHANNELS;
			return av_opt_set_int(audio.context.get(), "out_channel_layout", AV_CH_LAYOUT_STEREO, 0);
#endif
	}
	return AVERROR(EINVAL);
}

std::int64_t FFmpeg::duration_micros() const noexcept {
	static_assert(AV_TIME_BASE == 1000000);
	return m_formatContext ? m_formatContext->duration : 0;
}

void FFmpeg::avformat_close_input(AVFormatContext *fctx) {
	if (fctx) ::avformat_close_input(&fctx);
}
void FFmpeg::avcodec_free_context(AVCodecContext *avctx) {
	if (avctx == nullptr) return;
	::avcodec_free_context(&avctx);
}

playback::EncodedPacket FFmpeg::read_packet() {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	if (!m_packet) m_packet.reset(av_packet_alloc());
	if (!m_packet) throw std::bad_alloc();
	av_packet_unref(m_packet.get());
	auto ret = av_read_frame(m_formatContext.get(), m_packet.get());
	if (ret < 0) return {0, ret, false};
	return {m_packet->dts, m_packet->stream_index, (m_packet->flags & AV_PKT_FLAG_KEY) != 0};
}

std::int32_t FFmpeg::send_packet(bool drain) {
	if (!m_packet || (!drain && m_packet->stream_index != m_stream->index)) throw std::logic_error("Missing packet");
	return avcodec_send_packet(m_codecContext.get(), drain ? nullptr : m_packet.get());
}

std::int32_t FFmpeg::seek_backward(std::int64_t timestamp) {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	return av_seek_frame(m_formatContext.get(), -1, timestamp, AVSEEK_FLAG_BACKWARD);
}

void FFmpeg::flush() {
	if (!m_codecContext) throw std::logic_error("Decoder is closed");
	avcodec_flush_buffers(m_codecContext.get());
}

playback::DecodedFrame FFmpeg::receive_frame(playback::Resampler* audio) {
	bool video = !audio;
	if (audio && !audio->context) throw std::logic_error("Missing resampler");
	auto type = video ? AVMEDIA_TYPE_VIDEO : AVMEDIA_TYPE_AUDIO;
	if (!m_codecContext || m_codecContext->codec_type != type) throw std::logic_error("Wrong decoder type");
	if (!m_frame) m_frame.reset(av_frame_alloc());
	if (!m_frame) throw std::bad_alloc();
	auto ret = avcodec_receive_frame(m_codecContext.get(), m_frame.get());
	if (ret < 0) return {0, 0, 0, 0, 0, 0, 0, ret, 0, playback::AudioStatus::Ready, 0};
	auto const& stream = *m_stream;
	playback::DecodedFrame result{m_frame->pts, stream.start_time, stream.time_base.num, stream.time_base.den,
	                              m_frame->width, m_frame->height, m_frame->nb_samples, ret, 0, playback::AudioStatus::Ready, 0};
	if (video) result.pixel_format = m_frame->format;
	else describe_audio(result, *audio);
	return result;
}

std::unique_ptr<playback::VideoScaler> FFmpeg::video_scaler() const {
	auto* frame = m_frame.get();
	if (!frame || frame->width <= 0 || frame->height <= 0)
		throw std::runtime_error("Invalid RGB frame buffer");
	auto format = static_cast<AVPixelFormat>(frame->format);
	if (!frame->data[0] || !sws_isSupportedInput(format))
		throw std::runtime_error("Invalid video pixel format");
	auto scaler = std::make_unique<playback::VideoScaler>();
	scaler->width = frame->width;
	scaler->height = frame->height;
	scaler->format = frame->format;
	scaler->context = {sws_getContext(frame->width, frame->height, format, frame->width, frame->height,
		m_driver.empty() ? AV_PIX_FMT_RGB24 : AV_PIX_FMT_BGR24, SWS_POINT, nullptr, nullptr, nullptr), sws_freeContext};
	if (!scaler->context) throw std::runtime_error("Cannot initialize video conversion");
	return scaler;
}

std::int32_t FFmpeg::convert_video(playback::VideoScaler& scaler, rust::Slice<std::uint8_t> pixels, std::uint32_t stride) {
	auto* frame = m_frame.get();
	if (!frame || !scaler.context || scaler.width != frame->width || scaler.height != frame->height ||
	    stride > INT_MAX || stride / 3 < static_cast<unsigned>(frame->width) ||
	    pixels.size() < std::uint64_t(stride) * static_cast<unsigned>(frame->height) + 64)
		throw std::runtime_error("Invalid RGB frame buffer");
	if (!frame->data[0] || scaler.format != frame->format)
		throw std::runtime_error("Invalid video pixel format");
	std::array<std::uint8_t*, 4> planes{pixels.data()};
	std::array<int, 4> strides{static_cast<int>(stride)};
	return sws_scale(scaler.context.get(), frame->data, frame->linesize, 0,
		frame->height, planes.data(), strides.data());
}

std::int32_t FFmpeg::configure_audio(playback::Resampler& audio) {
	if (!audio.context || !m_frame || !audio.output) throw std::logic_error("Missing audio frame");
	return swr_config_frame(audio.context.get(), audio.output.get(), m_frame.get());
}

std::int32_t FFmpeg::init_audio(playback::Resampler& audio) {
	if (!audio.context) throw std::logic_error("Missing audio context");
	return swr_init(audio.context.get());
}

void FFmpeg::describe_audio(playback::DecodedFrame& result, playback::Resampler& audio) {
	using playback::AudioStatus;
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
	    frame->nb_samples < 0 || !frame->extended_data) {
		result.audio = AudioStatus::Invalid;
		return;
	}
	if (!frame->nb_samples) return;
	auto planes = av_sample_fmt_is_planar(format) ? channels : 1;
	for (int i = 0; i < planes; ++i) {
		if (!frame->extended_data[i]) {
			result.audio = AudioStatus::MissingPlane;
			return;
		}
	}
	result.capacity = audio_capacity(audio);
}

std::int32_t FFmpeg::audio_capacity(playback::Resampler& audio) {
	if (!audio.context || !m_frame) throw std::logic_error("Missing audio frame");
	return swr_get_out_samples(audio.context.get(), m_frame->nb_samples);
}

std::int32_t FFmpeg::convert_audio(playback::Resampler& audio, rust::Slice<std::int16_t> stereo) {
	if (!audio.context || !m_frame || !audio.output) throw std::logic_error("Missing audio frame");
	if (stereo.empty() || stereo.size() % AUDIO_CHANNELS || stereo.size() > INT_MAX / sizeof(std::int16_t))
		throw std::runtime_error("Invalid converted audio frame");
	// av_frame_alloc aliases extended_data to data for packed audio.
	// Keep only the format descriptor between calls to swr_convert_frame.
	auto& out = *audio.output;
	out.nb_samples = static_cast<int>(stereo.size() / AUDIO_CHANNELS);
	out.linesize[0] = static_cast<int>(stereo.size() * sizeof(std::int16_t));
	out.data[0] = reinterpret_cast<std::uint8_t*>(stereo.data());
	auto result = swr_convert_frame(audio.context.get(), &out, m_frame.get());
	out.data[0] = nullptr;
	out.linesize[0] = 0;
	return result < 0 ? result : out.nb_samples;
}

#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
