#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <exception>
#include <memory>
#include <stdexcept>

namespace textures {
	struct Raster;
	enum class JpegStatus : std::uint8_t;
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
	// The driver owns the GL name. Placement and mip state live on the Rust side.
	struct DeviceTexture {
		virtual ~DeviceTexture() = default;
		virtual std::array<std::uint32_t, 4> upload(Raster const&, Transfer const&, std::uint8_t levels) const noexcept = 0;
		virtual std::array<std::uint32_t, 2> ensure_levels(std::uint8_t levels) const noexcept = 0;
		virtual void bind_texture() const noexcept = 0;
		virtual WrapErrors wrap(Wrap, bool changed) const noexcept = 0;
		virtual WrapErrors draw_glyph(std::int32_t first, Wrap, bool changed) const noexcept = 0;
	};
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
	using Bytes = rust::Slice<std::uint8_t const>;
#ifdef PERFORMOUS_CORE_ONLY
	inline bool decode_other(Bytes, Raster&) { return false; }
	inline std::unique_ptr<Svg> open_svg(Bytes, SvgBounds&) { throw std::runtime_error("Missing SVG renderer"); }
	inline JpegStatus decode_jpeg(Bytes, Raster&) { throw std::runtime_error("Missing JPEG decoder"); }
	inline bool webp_info(Bytes, int&, int&) { return false; }
	inline bool webp_rgba(Bytes, rust::Slice<std::uint8_t>, int) { return false; }
#else
	bool decode_other(Bytes, Raster&);
	std::unique_ptr<Svg> open_svg(Bytes path, SvgBounds& bounds);
	JpegStatus decode_jpeg(Bytes data, Raster& frame);
	bool webp_info(Bytes data, int& width, int& height);
	bool webp_rgba(Bytes data, rust::Slice<std::uint8_t> pixels, int stride);
#endif
}
