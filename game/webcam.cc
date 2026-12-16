#include "assets.hh"
#include "performous-core/src/textures.rs.h"

#include <cstdint>
#include <stdexcept>

#ifdef USE_OPENCV
#include <opencv2/videoio.hpp>

namespace {
	class OpenCvSource final : public textures::FrameSource {
		cv::VideoCapture capture;
		cv::Mat image;
#ifdef SAVE_WEBCAM_VIDEO
		cv::VideoWriter writer;
#endif
		void check_image() const {
			if (image.empty() || image.type() != CV_8UC3)
				throw std::runtime_error("Invalid BGR webcam frame");
		}
	public:
		explicit OpenCvSource(std::int32_t id): capture(id) {}
		bool opened() const { return capture.isOpened(); }
		double width() const override { return capture.get(cv::CAP_PROP_FRAME_WIDTH); }
		double height() const override { return capture.get(cv::CAP_PROP_FRAME_HEIGHT); }
		void set_size(std::int32_t w, std::int32_t h) override {
			capture.set(cv::CAP_PROP_FRAME_WIDTH, w);
			capture.set(cv::CAP_PROP_FRAME_HEIGHT, h);
		}
#ifdef SAVE_WEBCAM_VIDEO
		bool recording_rate(double& fps) const override {
			fps = capture.get(cv::CAP_PROP_FPS);
			return true;
		}
		bool start_recording(textures::Recording const& options) override {
			auto const& code = options.codec;
			auto codec = cv::VideoWriter::fourcc(code[0], code[1], code[2], code[3]);
			auto file = assets::path({options.file.data(), options.file.size()});
			return writer.open(file.string(), codec, options.fps, cv::Size(options.width, options.height));
		}
#endif
		void capture_image() override {
			capture >> image;
			check_image();
		}
#ifdef SAVE_WEBCAM_VIDEO
		void record_image() override { writer << image; }
#endif
		textures::Captured image_pixels() override {
			check_image();
			// Do not expose uninitialized padding from a strided camera image.
			if (!image.isContinuous()) image = image.clone();
			return {static_cast<unsigned>(image.cols), static_cast<unsigned>(image.rows),
				static_cast<std::size_t>(image.cols) * 3, {image.data, image.total() * 3}};
		}
	};
}
#endif

std::unique_ptr<textures::FrameSource> textures::open_device(std::int32_t id) {
#ifdef USE_OPENCV
	auto source = std::make_unique<OpenCvSource>(id);
	if (source->opened()) return source;
#else
	(void)id;
#endif
	return {};
}
