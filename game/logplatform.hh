#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <ctime>
#ifdef _WIN32
#include "performous-core/src/encoding.rs.h"
#include <filesystem>
#endif

namespace logging {
	struct StderrPipe;
	struct NativeStderr {
		virtual ~NativeStderr() = default;
		virtual bool install(StderrPipe const&) noexcept = 0;
	};
#ifdef _WIN32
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
	inline void local_clock(std::int64_t seconds, rust::Slice<std::uint8_t> text) noexcept {
		std::time_t when = static_cast<std::time_t>(seconds);
		std::tm local{};
#ifdef _WIN32
		if (localtime_s(&local, &when) != 0) return;
#else
		if (!localtime_r(&when, &local)) return;
#endif
		if (text.size() >= 20)
			std::strftime(reinterpret_cast<char*>(text.data()), text.size(), "%Y-%m-%d %H:%M:%S", &local);
	}
}

#ifdef _WIN32
namespace logging {
	void windows_console(bool error, std::uint16_t color, rust::Slice<std::uint8_t const> line, std::size_t begin, std::size_t end) noexcept;
}
#endif
