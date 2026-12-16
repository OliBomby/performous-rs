#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <memory>

namespace notegraph { struct Painter; }

namespace desktop_sdl {
	struct Drivers;
	Drivers drivers();
	std::uint32_t ticks() noexcept;
	bool read_rgb(std::int32_t width, std::int32_t height, rust::Slice<std::uint8_t> pixels) noexcept;
}
namespace display {
	struct Rect;
	struct Extent;
	struct Extensions;
	struct LyricColors;
	struct Matrices;
	struct StereoParams;
	struct Attachment;

	// An SDL window and GL context on the calling thread.
	struct Surface {
		virtual ~Surface() = default;
		virtual void sync_gpu() const noexcept = 0;
		virtual void blank() const noexcept = 0;
		virtual void setup(std::size_t offset, StereoParams const& params) const noexcept = 0;
		virtual void activate_main_texture() const noexcept = 0;
		virtual void clear_color(std::array<float, 4> const&) const noexcept = 0;
		virtual void disable_culling() const noexcept = 0;
		virtual void enable_srgb() const noexcept = 0;
		virtual void viewport(Rect const&) const noexcept = 0;
		virtual void eye_viewports(std::array<float, 8> const&) const noexcept = 0;
		virtual std::uint32_t create_buffer() const noexcept = 0;
		virtual void delete_buffer(std::uint32_t id) const noexcept = 0;
		virtual void bind_framebuffer(std::uint32_t id) const noexcept = 0;
		virtual void allocate_attachment(std::uint32_t texture, Attachment part, Extent size) const noexcept = 0;
		virtual void attach(std::uint32_t texture, std::uint32_t target) const noexcept = 0;
		virtual void enable_blend(bool enabled) const noexcept = 0;
		virtual bool set_attribute(std::uint32_t id, std::int32_t value) const noexcept = 0;
		virtual bool get_attribute(std::uint32_t id, std::int32_t& value) const noexcept = 0;
		virtual Extensions extensions() const noexcept = 0;
		virtual std::int32_t gl_version() const noexcept = 0;
		virtual rust::Slice<std::uint8_t const> gl_info(std::uint32_t field) const noexcept = 0;
	};
}
