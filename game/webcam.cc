#include "ffmpeg.hh"
#include "performous-core/src/textures.rs.h"

#include <mutex>
#include <stdexcept>

extern "C" {
#ifdef USE_AVDEVICE
#if __has_include(<libavdevice/avdevice.h>)
#include <libavdevice/avdevice.h>
#else
// Unix backends need only this stable registration entry point.
void avdevice_register_all(void);
#endif
#endif
#ifdef SAVE_WEBCAM_VIDEO
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libswscale/swscale.h>
#endif
}

#ifdef USE_AVDEVICE
namespace {
	void register_devices() {
		static std::once_flag once;
		std::call_once(once, avdevice_register_all);
	}
}
#endif

rust::String playback::camera_name(std::int32_t id) {
#if defined(USE_AVDEVICE) && defined(_WIN32)
	register_devices();
	if (id < 0) return {};
	auto* driver = av_find_input_format("dshow");
	if (!driver) return {};
	AVDeviceInfoList* devices = nullptr;
	auto release = [](AVDeviceInfoList* p) { avdevice_free_list_devices(&p); };
	auto count = avdevice_list_input_sources(driver, nullptr, nullptr, &devices);
	std::unique_ptr<AVDeviceInfoList, decltype(release)> owner(devices, release);
	for (int i = 0; i < count; ++i) {
		auto* device = devices->devices[i];
		for (int j = 0; j < device->nb_media_types; ++j) {
			if (device->media_types[j] != AVMEDIA_TYPE_VIDEO) continue;
			if (id-- == 0) return device->device_name;
			break;
		}
	}
#else
	(void)id;
#endif
	return {};
}

std::unique_ptr<playback::Codec> playback::camera_codec(DecoderStop const& stop, rust::Str driver, rust::Str path, rust::Str size) {
#ifdef USE_AVDEVICE
	register_devices();
	return std::make_unique<FFmpeg>(stop, driver, path, size);
#else
	(void)stop; (void)driver; (void)path; (void)size;
	return {};
#endif
}

#ifdef SAVE_WEBCAM_VIDEO
namespace {
	struct MpegWriter final: textures::Recorder {
		AVFormatContext* output = nullptr;
		AVCodecContext* encoder = nullptr;
		AVFrame* frame = nullptr;
		AVPacket* packet = nullptr;
		SwsContext* scaler = nullptr;
		AVStream* stream = nullptr;
		bool started = false;

		bool open(textures::Recording const& options) {
			std::string file(options.file.begin(), options.file.end());
			auto* codec = avcodec_find_encoder(AV_CODEC_ID_MPEG1VIDEO);
			if (!codec || options.width <= 0 || options.width > 16384 || options.height <= 0 || options.height > 16384 ||
				avformat_alloc_output_context2(&output, nullptr, "mpeg", file.c_str()) < 0) return false;
			stream = avformat_new_stream(output, nullptr);
			encoder = avcodec_alloc_context3(codec);
			frame = av_frame_alloc();
			packet = av_packet_alloc();
			if (!stream || !encoder || !frame || !packet) return false;
			frame->width = encoder->width = options.width;
			frame->height = encoder->height = options.height;
			frame->format = encoder->pix_fmt = AV_PIX_FMT_YUV420P;
			encoder->time_base = {options.rate[1], options.rate[0]};
			encoder->gop_size = 12;
			if (avcodec_open2(encoder, codec, nullptr) < 0 || av_frame_get_buffer(frame, 32) < 0 ||
				avcodec_parameters_from_context(stream->codecpar, encoder) < 0) return false;
			stream->time_base = encoder->time_base;
			scaler = sws_getContext(frame->width, frame->height, AV_PIX_FMT_BGR24,
				frame->width, frame->height, encoder->pix_fmt, SWS_BICUBIC, nullptr, nullptr, nullptr);
			if (!scaler || avio_open(&output->pb, file.c_str(), AVIO_FLAG_WRITE) < 0) return false;
			started = avformat_write_header(output, nullptr) >= 0;
			return started;
		}

		bool encode(AVFrame* image) {
			if (avcodec_send_frame(encoder, image) < 0) return false;
			int code;
			while ((code = avcodec_receive_packet(encoder, packet)) >= 0) {
				av_packet_rescale_ts(packet, encoder->time_base, stream->time_base);
				packet->stream_index = stream->index;
				if (av_interleaved_write_frame(output, packet) < 0) return false;
			}
			return code == AVERROR(EAGAIN) || code == AVERROR_EOF;
		}

		void write_image(textures::Captured const& image, std::int64_t pts) override {
			if (image.width != static_cast<unsigned>(frame->width) || image.height != static_cast<unsigned>(frame->height) ||
				image.stride != image.width * 3u || image.pixels.size() < image.stride * image.height ||
				av_frame_make_writable(frame) < 0) throw std::runtime_error("Invalid BGR webcam frame");
			std::uint8_t const* data[4] = {image.pixels.data()};
			int strides[4] = {static_cast<int>(image.stride)};
			frame->pts = pts;
			if (sws_scale(scaler, data, strides, 0, frame->height, frame->data, frame->linesize) != frame->height ||
				!encode(frame)) throw std::runtime_error("Could not write webcam frame");
		}

		~MpegWriter() override {
			if (started) {
				encode(nullptr);
				av_write_trailer(output);
			}
			if (output && output->pb) avio_closep(&output->pb);
			avformat_free_context(output);
			av_packet_free(&packet);
			av_frame_free(&frame);
			avcodec_free_context(&encoder);
			sws_freeContext(scaler);
		}
	};
}
#endif

std::unique_ptr<textures::Recorder> textures::recorder(Recording const& options) {
#ifdef SAVE_WEBCAM_VIDEO
	auto writer = std::make_unique<MpegWriter>();
	if (writer->open(options)) return writer;
#else
	(void)options;
#endif
	return {};
}
