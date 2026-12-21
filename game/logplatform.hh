#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <ctime>
#if defined(_WIN32) && !defined(__MINGW32__)
#include "performous-core/src/encoding.rs.h"
#include <filesystem>
#endif

namespace logging {
	struct StderrPipe;
#ifdef PERFORMOUS_CORE_ONLY
#ifdef _WIN32
	inline bool has_stderr() noexcept { return false; }
	inline bool install_stderr(StderrPipe const&) noexcept { return false; }
	inline void restore_stderr() noexcept {}
#elif defined(PERFORMOUS_SCRIPTED_FRAMES)
	inline void attach_test_console(int) noexcept {}
	inline void detach_test_console() noexcept {}
#endif
#else
#ifdef _WIN32
	bool has_stderr() noexcept;
	bool install_stderr(StderrPipe const&) noexcept;
	void restore_stderr() noexcept;
#elif defined(PERFORMOUS_SCRIPTED_FRAMES)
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
	// Use the same timezone and daylight saving rules as the desktop.
	inline bool local_fields(std::int64_t seconds, std::array<std::int32_t, 6>& fields,
	                         rust::Slice<std::uint8_t> fallback) noexcept {
		std::time_t when = static_cast<std::time_t>(seconds);
		std::tm local{};
#ifdef _WIN32
		if (localtime_s(&local, &when) != 0) return false;
#else
		if (!localtime_r(&when, &local)) return false;
#endif
		// Outside four-digit years the CRTs disagree on padding and truncation.
		if (local.tm_year < -900 || local.tm_year > 8099) {
			std::strftime(reinterpret_cast<char*>(fallback.data()), fallback.size(), "%Y-%m-%d %H:%M:%S", &local);
			return false;
		}
		fields = {local.tm_year + 1900, local.tm_mon + 1, local.tm_mday, local.tm_hour, local.tm_min, local.tm_sec};
		return true;
	}
}

#ifdef _WIN32
namespace logging {
	void write_console(bool error, std::uint16_t color, rust::Slice<std::uint8_t const> line,
	                   rust::Slice<std::uint8_t const> prefix, rust::Slice<std::uint8_t const> label,
	                   rust::Slice<std::uint8_t const> body) noexcept;
}
#endif
