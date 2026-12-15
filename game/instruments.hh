#pragma once

#include "rust/cxx.h"
#include <algorithm>
#include <cstdint>
#include <memory>
#include <stdexcept>

class Window;
class Texture;
namespace textures { struct Layout; struct Vertex; }

namespace instrument {
	struct Primitives {
		using Vertices = rust::Slice<textures::Vertex const>;
		virtual ~Primitives() = default;
		virtual void check_draw(bool) = 0;
		virtual void bind(Window&, Texture const&) = 0;
		virtual void solid(Window&) = 0;
		virtual void release() noexcept = 0;
		virtual void depth(bool) = 0;
		virtual void strip(Vertices, bool) const = 0;
		virtual void triangles(Vertices) const = 0;
		virtual void object(Window&, Vertices) const = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<Primitives> primitives() {
		throw std::runtime_error("Drawing instruments requires the Performous desktop build");
	}
#else
	std::unique_ptr<Primitives> primitives();
#endif
}

namespace dance {
	// Equal end times must retain the permutation produced by the platform.
	template<class Step> void sort_steps(rust::Slice<Step> steps) {
		std::sort(steps.begin(), steps.end(), [](auto const& a, auto const& b) { return a.end < b.end; });
	}
}
