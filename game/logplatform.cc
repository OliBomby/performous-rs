#if defined(_WIN32) && !defined(_CRT_RAND_S)
#define _CRT_RAND_S
#endif
#include "logplatform.hh"

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include "random.hh"
#include <stdexcept>

std::uint32_t platform::shuffle_seed() {
	unsigned value;
	if (rand_s(&value) != 0) throw std::runtime_error("Cannot initialize shuffle");
	return value;
}

namespace logging {
	void write_console(bool error, std::uint16_t color, rust::Slice<std::uint8_t const> line,
	                   rust::Slice<std::uint8_t const> prefix, rust::Slice<std::uint8_t const> label,
	                   rust::Slice<std::uint8_t const> body) noexcept {
		HANDLE output = GetStdHandle(error ? STD_ERROR_HANDLE : STD_OUTPUT_HANDLE);
		if (!output || output == INVALID_HANDLE_VALUE) return;
		DWORD written = 0;
		CONSOLE_SCREEN_BUFFER_INFO info{};
		if (!GetConsoleScreenBufferInfo(output, &info)) {
			WriteFile(output, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
			return;
		}
		auto print = [&](rust::Slice<std::uint8_t const> bytes) {
			if (!bytes.empty()) WriteConsoleA(output, bytes.data(), static_cast<DWORD>(bytes.size()), &written, nullptr);
		};
		print(prefix);
		SetConsoleTextAttribute(output, (info.wAttributes & 0xfff0) | color);
		print(label);
		SetConsoleTextAttribute(output, info.wAttributes);
		print(body);
	}
}
#endif

#include "performous-core/src/catalog.rs.h"
#include <chrono>

// Preserve the host clock range, local timezone and daylight saving rules.
// Score date patterns and all rendering live in Rust.
catalog::Calendar catalog::calendar(std::int64_t timestamp, bool utc, bool zone) {
	using Clock = std::chrono::system_clock;
	auto time = Clock::to_time_t(Clock::time_point(std::chrono::seconds(timestamp)));
	std::tm fields{};
#ifdef _WIN32
	if ((utc ? gmtime_s(&fields, &time) : localtime_s(&fields, &time)) != 0) return {};
#else
	if (!(utc ? gmtime_r(&time, &fields) : localtime_r(&time, &fields))) return {};
#endif
	catalog::Calendar result{true, fields.tm_year + 1900, fields.tm_mon + 1, fields.tm_mday,
		fields.tm_hour, fields.tm_min, fields.tm_sec, fields.tm_wday, fields.tm_yday, 0, {}};
	if (zone) {
#ifdef _WIN32
		long west = 0, bias = 0;
		_get_timezone(&west);
		if (fields.tm_isdst) _get_dstbias(&bias);
		result.offset = -west - bias;
		char name[256]{};
		if (auto n = std::strftime(name, sizeof(name), "%Z", &fields))
			result.zone = rust::String::lossy(name, n);
#else
		result.offset = static_cast<std::int32_t>(fields.tm_gmtoff);
		if (fields.tm_zone) result.zone = rust::String::lossy(fields.tm_zone);
#endif
	}
	return result;
}
