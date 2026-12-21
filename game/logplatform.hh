#pragma once

#include "rust/cxx.h"
#include <cstdint>
#if defined(_WIN32) && !defined(__MINGW32__)
#include "performous-core/src/encoding.rs.h"
#include <filesystem>
#endif

namespace logging {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#ifdef PERFORMOUS_CORE_ONLY
	inline void attach_test_console(int) noexcept {}
	inline void detach_test_console() noexcept {}
#else
	void attach_test_console(int saved) noexcept;
	void detach_test_console() noexcept;
#endif
#endif
#if defined(_WIN32) && !defined(__MINGW32__)
	// Configuration and database strings use the desktop narrow encoding.
	inline rust::Vec<std::uint8_t> native_path(rust::Slice<std::uint8_t const> name) {
		auto text = std::filesystem::path(std::string(name.begin(), name.end())).u8string();
		return encoding::owned_bytes(text);
	}
	// Keep drive and UNC root boundaries as interpreted by the active
	// Windows filesystem library, including drive-relative paths.
	inline rust::Vec<std::uint8_t> parent_path(rust::Slice<std::uint8_t const> path) {
		auto bytes = reinterpret_cast<char const*>(path.data());
		auto text = std::filesystem::u8path(bytes, bytes + path.size()).parent_path().u8string();
		return encoding::owned_bytes(text);
	}
	// Desktop path messages use the filesystem's narrow string conversion.
	inline rust::Vec<std::uint8_t> narrow_path(rust::Slice<std::uint8_t const> path) {
		auto bytes = reinterpret_cast<char const*>(path.data());
		auto text = std::filesystem::u8path(bytes, bytes + path.size()).string();
		return encoding::owned_bytes(text);
	}
#endif

}
