#include "common.hh"
#include "performous-core/src/textures.rs.h"

#include <chrono>
#include <memory>
#include <stdexcept>
#include <thread>
#include <vector>

namespace {
	struct CaptureTrace {
		std::vector<int> attempts;
		std::thread::id opened, captured, closed;
		int width = 639;
		int height = 720;
		bool recording = false;
		bool writerOpened = false;
		bool failFirstWrite = false;
		unsigned recorded = 0;
		unsigned published = 0;
		double fps = 0.;
		float recordedRate = 0.;
		int recordedWidth = 0, recordedHeight = 0;
		std::string file;
		unsigned images = 0;
	};

	// Only the desktop test executable supplies this factory. Set the trace
	// before starting the worker and read it only after the join.
	std::shared_ptr<CaptureTrace> trace;

	class TestSource final : public textures::FrameSource {
		std::uint8_t pixel[3] = {23, 45, 67};
	public:
		~TestSource() override { trace->closed = std::this_thread::get_id(); }
		double width() const override { return trace->width; }
		double height() const override { return trace->height; }
		void set_size(std::int32_t width, std::int32_t height) override {
			trace->width = width;
			trace->height = height;
		}
		bool recording_rate(double& fps) const override {
			fps = trace->fps;
			return true;
		}
		bool start_recording(textures::Recording const& options) override {
			trace->file.assign(options.file.begin(), options.file.end());
			trace->recordedWidth = options.width;
			trace->recordedHeight = options.height;
			trace->recordedRate = options.fps;
			trace->recording = true;
			return trace->writerOpened;
		}
		void capture_image() override {
			trace->captured = std::this_thread::get_id();
			if (++trace->images == 1) throw std::runtime_error("bad camera image");
		}
		void record_image() override {
			if (++trace->recorded == 1 && trace->failFirstWrite) throw std::runtime_error("bad recording");
		}
		textures::Captured image_pixels() override {
			++trace->published;
			return {1, 1, 3, {pixel, 3}};
		}
	};
}

std::unique_ptr<textures::FrameSource> textures::open_device(std::int32_t id) {
	if (!trace) throw std::logic_error("Missing test source");
	trace->attempts.push_back(id);
	trace->opened = std::this_thread::get_id();
	if (id) return {};
	return std::make_unique<TestSource>();
}

TEST(CameraCapture, retriesDefaultDeviceAndRecoversAfterAnInvalidImage) {
	trace = std::make_shared<CaptureTrace>();
	{
		auto capture = textures::open_camera(5, true);
		auto const& frames = capture->frames();
		EXPECT_TRUE(frames.running());
		auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
		auto image = frames.take();
		while (!image.width && std::chrono::steady_clock::now() < deadline) {
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
			image = frames.take();
		}
		ASSERT_EQ(image.pixels.size(), 4u);
		EXPECT_EQ(image.format, pix::Format::BGR);
		EXPECT_EQ(image.pixels[0], 23);
		EXPECT_EQ(image.pixels[2], 67);
		frames.pause(true);
		EXPECT_FALSE(frames.running());
		EXPECT_EQ(frames.take().width, 0u);
	}
	EXPECT_EQ(trace->attempts, (std::vector<int>{5, 0}));
	EXPECT_TRUE(trace->recording);
	EXPECT_FLOAT_EQ(trace->recordedRate, 30.f);
	EXPECT_EQ(trace->recordedWidth, 640);
	EXPECT_EQ(trace->recordedHeight, 480);
	EXPECT_THAT(trace->file, ::testing::EndsWith("performous-webcam_out.mpg"));
	EXPECT_GE(trace->images, 2u);
	EXPECT_EQ(trace->recorded, 0u);
	EXPECT_EQ(trace->width, 640);
	EXPECT_EQ(trace->height, 480);
	EXPECT_NE(trace->opened, std::this_thread::get_id());
	EXPECT_EQ(trace->opened, trace->captured);
	EXPECT_EQ(trace->captured, trace->closed);
	trace.reset();
}

TEST(CameraCapture, leavesLargerFramesAtTheirNativeResolution) {
	trace = std::make_shared<CaptureTrace>();
	trace->width = 1280;
	trace->fps = 30000. / 1001.;
	{ auto capture = textures::open_camera(0, true); }
	EXPECT_EQ(trace->attempts, (std::vector<int>{0}));
	EXPECT_EQ(trace->width, 1280);
	EXPECT_EQ(trace->height, 720);
	EXPECT_FLOAT_EQ(trace->recordedRate, static_cast<float>(trace->fps));
	EXPECT_EQ(trace->recordedWidth, 1280);
	EXPECT_EQ(trace->recordedHeight, 720);
	EXPECT_EQ(trace->opened, trace->closed);
	trace.reset();
}

TEST(CameraCapture, writesValidFramesAfterSuccessfulRecorderStartup) {
	trace = std::make_shared<CaptureTrace>();
	trace->writerOpened = true;
	{
		auto capture = textures::open_camera(0, true);
		auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
		while (!capture->frames().take().width && std::chrono::steady_clock::now() < deadline)
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
	}
	ASSERT_GE(trace->images, 2u);
	EXPECT_EQ(trace->recorded, trace->images - 1);
	trace.reset();
}

TEST(CameraCapture, skipsFailedWritesAndPublishesTheNextFrame) {
	trace = std::make_shared<CaptureTrace>();
	trace->writerOpened = true;
	trace->failFirstWrite = true;
	{
		auto capture = textures::open_camera(0, true);
		auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
		while (!capture->frames().take().width && std::chrono::steady_clock::now() < deadline)
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
	}
	ASSERT_GE(trace->published, 1u);
	EXPECT_EQ(trace->published + 1, trace->recorded);
	EXPECT_EQ(trace->recorded + 1, trace->images);
	trace.reset();
}
