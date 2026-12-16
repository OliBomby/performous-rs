#pragma once

#include <cstdint>
#include <memory>

namespace textures {
	struct Captured;
	struct Recording;
	struct FrameSource {
		virtual ~FrameSource() = default;
		virtual double width() const = 0;
		virtual double height() const = 0;
		virtual void set_size(std::int32_t width, std::int32_t height) = 0;
		virtual bool recording_rate(double&) const { return false; }
		virtual bool start_recording(Recording const&) { return false; }
		// Each read replaces the previous image. Its data remains
		// borrowed only until the renderer's mailbox has copied it.
		virtual Captured read_image(bool record) = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<FrameSource> open_device(std::int32_t) { return {}; }
#else
	std::unique_ptr<FrameSource> open_device(std::int32_t id);
#endif
}
