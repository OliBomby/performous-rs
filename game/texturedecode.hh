#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <exception>
#include <memory>
#include <stdexcept>

namespace textures {
	struct Raster;
	struct JpegHeader;
	struct Jpeg {
		virtual ~Jpeg() = default;
		virtual bool start_rgb(bool expand_gray) noexcept = 0;
		virtual std::size_t read_rows(std::size_t stride, rust::Slice<std::uint8_t> pixels) noexcept = 0;
	};
	struct SvgBounds;
	struct Svg {
		virtual ~Svg() = default;
		virtual bool view_box(double& width, double& height) const noexcept = 0;
		virtual void rasterize(SvgBounds const&, float factor, Raster&) const = 0;
	};
	struct Storage;
	struct Transfer;
	struct WrapErrors;
	enum class Wrap : std::int32_t;
	// Stateless entry points for the current GL context. Rust owns each
	// texture name until its final display-thread reference goes away.
	struct TextureDriver {
		virtual ~TextureDriver() = default;
		virtual std::uint32_t create_texture() const noexcept = 0;
		virtual void delete_texture(std::uint32_t id) const noexcept = 0;
		virtual std::uint32_t texture_error() const noexcept = 0;
		virtual void filters(std::int32_t minification, std::int32_t magnification) const noexcept = 0;
		virtual void max_level(std::uint8_t level) const noexcept = 0;
		virtual void anisotropy(std::uint8_t value) const noexcept = 0;
		virtual void unpack_swap(bool swap) const noexcept = 0;
		virtual void define_empty(std::int32_t width, std::int32_t height, std::uint32_t format, std::uint32_t element) const noexcept = 0;
		virtual void define_image(Raster const&, Transfer const&) const noexcept = 0;
		virtual void update_image(Raster const&, Transfer const&) const noexcept = 0;
		virtual void generate_mipmaps() const noexcept = 0;
		virtual void bind_texture(std::uint32_t id) const noexcept = 0;
		virtual WrapErrors wrap(Wrap, bool changed) const noexcept = 0;
		virtual WrapErrors draw_glyph(std::uint32_t id, std::int32_t first, Wrap, bool changed) const noexcept = 0;
	};
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct ImageTarget {
		virtual ~ImageTarget() = default;
		virtual Storage snapshot() const noexcept = 0;
		// The driver updates private GL state on the display thread. No
		// caller can borrow that state across an upload.
		virtual void upload(Raster const&, Storage const&, Transfer const&) const = 0;
		void submit(Raster const& frame, Storage const& storage, Transfer const& transfer) const {
			try { upload(frame, storage, transfer); }
			catch (std::runtime_error const&) { throw; }
			catch (...) { std::terminate(); }
		}
	};
#endif
	using Bytes = rust::Slice<std::uint8_t const>;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#ifdef PERFORMOUS_CORE_ONLY
	inline bool decode_other(Bytes, Raster&) { return false; }
#else
	bool decode_other(Bytes, Raster&);
#endif
#endif
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<Svg> open_svg(Bytes, SvgBounds&) { throw std::runtime_error("Missing SVG renderer"); }
	inline std::unique_ptr<Jpeg> open_jpeg(Bytes, JpegHeader&) { throw std::runtime_error("Missing JPEG decoder"); }
	inline bool webp_info(Bytes, int&, int&) { return false; }
	inline bool webp_rgba(Bytes, rust::Slice<std::uint8_t>, int) { return false; }
#else
	std::unique_ptr<Svg> open_svg(Bytes path, SvgBounds& bounds);
	std::unique_ptr<Jpeg> open_jpeg(Bytes data, JpegHeader& header);
	bool webp_info(Bytes data, int& width, int& height);
	bool webp_rgba(Bytes data, rust::Slice<std::uint8_t> pixels, int stride);
#endif
}
