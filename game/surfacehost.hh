#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

class Window;
namespace textures { struct Quad; }
namespace notegraph { struct Painter; }
namespace desktop { struct Banners; struct BannerArt; struct Desktop; }

namespace images { struct Screenshot; }
namespace settings { struct Item; struct Registry; }
namespace desktop { enum class Layer: std::uint8_t; }
namespace desktop_sdl { struct System; }
namespace shaders { struct Binding; }
namespace display {
	struct Rect;
	struct Extent;
	struct Extensions;
	struct DrawView;
	struct LyricColors;
	struct Transforms;
	struct Overlay;
	struct StereoParams;
	struct Attachment;
	struct Framebuffer {
		virtual ~Framebuffer() = default;
		virtual void bind() const noexcept = 0;
		virtual void unbind() const noexcept = 0;
		virtual void allocate(Attachment part, Extent size) = 0;
		virtual void attach(Attachment part) const noexcept = 0;
		virtual void bind_color() const noexcept = 0;
		virtual void draw_color(textures::Quad const&) const = 0;
	};

	// The Rust draw scope owns the program change across both eyes.
	struct RenderTarget {
		virtual ~RenderTarget() = default;
		virtual void clear() noexcept = 0;
		virtual desktop_sdl::System& system() noexcept = 0;
		virtual Transforms& layers() noexcept = 0;
		virtual void sync_layers(bool colorOnly) noexcept = 0;
		virtual shaders::Binding& shader_state() noexcept = 0;
		virtual void activate_program(std::uint32_t program) noexcept = 0;
		virtual void restore_program(std::uint32_t program) noexcept = 0;
		virtual desktop::Desktop const& desktop() const noexcept = 0;
		virtual Overlay overlay() noexcept = 0;
		virtual std::uint32_t gl_error() const noexcept = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual void setup(StereoParams const& params) = 0;
		virtual void view(DrawView const&) = 0;
		virtual std::unique_ptr<Framebuffer> make_buffer() = 0;
		virtual void composite(DrawView const&, StereoParams const& params) = 0;
		virtual void additive() noexcept = 0;
	};

	// An SDL window and GL context on the calling thread.
	struct Surface {
		virtual ~Surface() = default;
		virtual bool set_attribute(std::uint32_t id, std::int32_t value) const noexcept = 0;
		virtual bool get_attribute(std::uint32_t id, std::int32_t& value) const noexcept = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual Extensions extensions() const noexcept = 0;
		virtual std::int32_t gl_version() const noexcept = 0;
		virtual void initialize_view(DrawView const&, std::size_t lyrics_offset, LyricColors const&) const = 0;
		virtual rust::Vec<std::uint8_t> gl_info(std::uint32_t field) const = 0;
		virtual void read_rgb(images::Screenshot& frame) const noexcept = 0;
	};
}
