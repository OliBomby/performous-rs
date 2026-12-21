#pragma once
#include "texturedecode.hh"

namespace textures {
	struct Svg {
		virtual ~Svg() = default;
		virtual void rasterize(float factor, Raster&) const = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<Svg> open_svg(Bytes, std::int32_t&, std::int32_t&) { throw std::runtime_error("Missing SVG renderer"); }
#else
	std::unique_ptr<Svg> open_svg(Bytes path, std::int32_t& width, std::int32_t& height);
#endif
}
