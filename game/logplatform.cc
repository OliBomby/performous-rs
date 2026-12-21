#include "logplatform.hh"

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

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
