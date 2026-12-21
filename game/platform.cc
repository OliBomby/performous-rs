#include "platform.hh"
#include "application.hh"

#include <clocale>
#include <cstdlib>

#if defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#if defined(__APPLE__)
void cli::set_bundle_value(rust::Slice<std::uint8_t const> key, rust::String value) noexcept {
	if (key.empty() || key[key.size() - 1] != 0) return;
	setenv(reinterpret_cast<char const*>(key.data()), value.c_str(), 1);
}
#elif defined(_WIN32)
void cli::initialize_crt() noexcept {
	_putenv_s("FONTCONFIG_PATH",".\\");
	setlocale(LC_ALL, ".UTF8");
}

extern "C" {
// For DWORD (see end of file)
// Force high-performance graphics on dual-GPU systems
	// http://developer.download.nvidia.com/devzone/devcenter/gamegraphics/files/OptimusRenderingPolicies.pdf
	__declspec(dllexport) DWORD NvOptimusEnablement = 0x00000001;
	// https://community.amd.com/thread/169965
	__declspec(dllexport) int AmdPowerXpressRequestHighPerformance = 1;
}
#endif

#if defined(_WIN32) && !defined(__MINGW32__)
#include "assets.hh"
#include "performous-core/src/browser.rs.h"
#include <algorithm>

void browser::sort_paths(rust::Slice<browser::Key> keys) {
	// Native drive and separator comparisons, with a single UTF-16
	// conversion per row and no cross-language calls during sorting.
	if (keys.size() < 2) return;
	std::vector<fs::path> paths(keys.size());
	for (auto const& key: keys) paths.at(key.index) = assets::path(key.text);
	std::stable_sort(keys.data(), keys.data() + keys.size(), [&](auto const& a, auto const& b) {
		if (!a.number || !b.number) return a.number < b.number;
		return paths[a.index].compare(paths[b.index]) < 0;
	});
}
#endif
