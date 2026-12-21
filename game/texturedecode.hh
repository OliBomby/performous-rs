#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <exception>
#include <memory>
#include <stdexcept>

namespace textures {
	struct Raster;
	struct Storage;
	struct Transfer;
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
}
