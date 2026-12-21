#include "platform.hh"
#include "application.hh"

#include <cstdio>
#include <clocale>
#include <cstdlib>
#include <memory>
#include <stdexcept>
#include <type_traits>
#include <iostream>
#include <string>

#if defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#elif defined(__APPLE__)
#include <CoreFoundation/CoreFoundation.h>

namespace {
	template <typename Ref> auto owned(Ref value) {
		return std::unique_ptr<std::remove_pointer_t<Ref>, decltype(&CFRelease)>(value, &CFRelease);
	}

	std::string utf8(CFStringRef text) {
		if (!text) return {};
		auto capacity = CFStringGetMaximumSizeForEncoding(CFStringGetLength(text), kCFStringEncodingUTF8);
		if (capacity <= 0) return {};
		std::string bytes(static_cast<std::size_t>(capacity) + 1, '\0');
		if (!CFStringGetCString(text, bytes.data(), capacity + 1, kCFStringEncodingUTF8)) return {};
		bytes.resize(std::char_traits<char>::length(bytes.c_str()));
		return bytes;
	}

	std::string resources() {
		auto bundle = CFBundleGetMainBundle();
		if (!bundle) return {};
		auto folder = owned(CFBundleCopyResourcesDirectoryURL(bundle));
		if (!folder) return {};
		auto absolute = owned(CFURLCopyAbsoluteURL(folder.get()));
		if (!absolute) return {};
		auto path = owned(CFURLCopyPath(absolute.get()));
		return utf8(path.get());
	}

	std::string preferredLanguage() {
		auto value = owned(CFPreferencesCopyAppValue(CFSTR("AppleLanguages"), kCFPreferencesCurrentApplication));
		if (!value || CFGetTypeID(value.get()) != CFArrayGetTypeID()) return {};
		auto languages = static_cast<CFArrayRef>(value.get());
		if (!CFArrayGetCount(languages)) return {};
		auto first = CFArrayGetValueAtIndex(languages, 0);
		if (!first || CFGetTypeID(first) != CFStringGetTypeID()) return {};
		return utf8(static_cast<CFStringRef>(first));
	}
}
#endif

#if defined(__APPLE__)
rust::String cli::bundle_resources() noexcept { return resources(); }
rust::String cli::preferred_language() noexcept { return preferredLanguage(); }

void cli::set_bundle_value(rust::Slice<std::uint8_t const> key, rust::String value) noexcept {
	if (key.empty() || key[key.size() - 1] != 0) return;
	setenv(reinterpret_cast<char const*>(key.data()), value.c_str(), 1);
}
#elif defined(_WIN32)
void cli::initialize_crt() noexcept {
	_putenv_s("FONTCONFIG_PATH",".\\");
	setlocale(LC_ALL, ".UTF8");
}

void cli::console_write(bool error, rust::Slice<std::uint8_t const> bytes) noexcept {
	auto& out = error ? std::cerr : std::cout;
	out.write(reinterpret_cast<char const*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
	out.flush();
}

int Platform::stderr_fd = 2;

void cli::connect_console(bool attached) noexcept {
	// Preserve inherited pipes and redirected files. A GUI launch can have
	// no standard handles, and its parent may not have a console either.
	auto ensureOutput = [attached](FILE* file) {
		if (fileno(file) >= 0) return;
		FILE* opened = nullptr;
		if (!attached || freopen_s(&opened, "CONOUT$", "w", file) != 0)
			freopen_s(&opened, "NUL", "w", file);
	};
	ensureOutput(stdout);
	ensureOutput(stderr);
	Platform::stderr_fd = fileno(stderr);
	std::cout.clear();
	std::wcout.clear();
	std::cerr.clear();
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
