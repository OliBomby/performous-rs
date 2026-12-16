#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace textures { struct WrapErrors; enum class Wrap : std::int32_t; }
namespace notegraph { struct Painter; }

namespace desktop_sdl {
#ifdef PERFORMOUS_CORE_ONLY
	inline bool read_rgb(std::int32_t, std::int32_t, rust::Slice<std::uint8_t>) noexcept { return false; }
#else
	bool read_rgb(std::int32_t width, std::int32_t height, rust::Slice<std::uint8_t> pixels) noexcept;
#endif
}
namespace desktop { enum class Layer: std::uint8_t; }
namespace desktop_sdl { struct System; }
namespace display {
	struct Rect;
	struct Extent;
	struct Extensions;
	struct DrawView;
	struct ViewErrors;
	struct LyricColors;
	struct Matrices;
	struct StereoParams;
	struct Attachment;
	struct BufferNames;

	// An SDL window and GL context on the calling thread.
	struct Surface {
		virtual ~Surface() = default;
		virtual void blank() const noexcept = 0;
		virtual void setup(std::size_t offset, StereoParams const& params) const noexcept = 0;
		virtual ViewErrors view(DrawView const&) const noexcept = 0;
		virtual BufferNames create_buffer() const noexcept = 0;
		virtual void delete_buffer(BufferNames) const noexcept = 0;
		virtual void bind_framebuffer(std::uint32_t id) const noexcept = 0;
		virtual void bind_attachment(std::uint32_t texture) const noexcept = 0;
		virtual textures::WrapErrors wrap_attachment(textures::Wrap, bool changed) const noexcept = 0;
		virtual void allocate_attachment(std::uint32_t texture, Attachment part, Extent size) const noexcept = 0;
		virtual void attach(std::uint32_t texture, std::uint32_t target) const noexcept = 0;
		virtual void enable_blend(bool enabled) const noexcept = 0;
		virtual bool set_attribute(std::uint32_t id, std::int32_t value) const noexcept = 0;
		virtual bool get_attribute(std::uint32_t id, std::int32_t& value) const noexcept = 0;
		virtual Extensions extensions() const noexcept = 0;
		virtual std::int32_t gl_version() const noexcept = 0;
		virtual ViewErrors initialize_view(DrawView const&, Matrices const&, std::size_t lyrics_offset, LyricColors const&) const noexcept = 0;
		virtual rust::Slice<std::uint8_t const> gl_info(std::uint32_t field) const noexcept = 0;
	};
}
