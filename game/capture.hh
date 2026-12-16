#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace textures {
	struct Captured;
	struct Recording;
	struct Recorder {
		virtual ~Recorder() = default;
		virtual void write_image(Captured const&, std::int64_t pts) = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<Recorder> recorder(Recording const&) { return {}; }
#else
	std::unique_ptr<Recorder> recorder(Recording const&);
#endif
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct FrameSource {
		virtual ~FrameSource() = default;
		virtual double width() const = 0;
		virtual double height() const = 0;
		virtual void set_size(std::int32_t width, std::int32_t height) = 0;
		virtual bool recording_rate(double&) const { return false; }
		virtual bool start_recording(Recording const&) { return false; }
		virtual void capture_image() = 0;
		virtual void record_image() {}
		// Lend the current frame only until the next mutable operation.
		virtual Captured image_pixels() = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline bool scripted_camera() { return false; }
	inline std::unique_ptr<FrameSource> open_device(std::int32_t) { return {}; }
#else
	bool scripted_camera();
	std::unique_ptr<FrameSource> open_device(std::int32_t id);
#endif
#endif
}
