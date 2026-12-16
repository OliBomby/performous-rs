#define SDL_MAIN_HANDLED
#include "platform.hh"
#include "application.hh"

#include <SDL_main.h>
#include <ctime>

#include <clocale>
#include <cstdlib>
#include <memory>
#include <stdexcept>
#include <type_traits>
#include <iostream>
#include <string>

#if (BOOST_OS_WINDOWS)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>  // Before the other Windows headers, which need its types
#include <errhandlingapi.h>
#include <filesystem>
#include <shlobj.h>
#include <fcntl.h>
#include <intsafe.h>
#include <processenv.h>
#include <wincon.h>

#elif (BOOST_OS_MACOS)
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

void cli::main_ready() noexcept { SDL_SetMainReady(); }
void cli::seed_random() noexcept { std::srand(static_cast<unsigned>(std::time(nullptr))); }

static_assert(KMOD_CTRL == 0xc0 && KMOD_GUI == 0xc00);

#if BOOST_OS_MACOS
rust::String cli::bundle_resources() noexcept { return resources(); }
rust::String cli::preferred_language() noexcept { return preferredLanguage(); }

void cli::apply_bundle(platform::Bundle& env) noexcept {
	setenv("LANG", env.language.c_str(), 1);
	setenv("FONTCONFIG_PATH", env.fonts.c_str(), 1);
	setenv("PANGO_LIBDIR", env.library.c_str(), 1);
	setenv("PANGO_SYSCONFDIR", env.config.c_str(), 1);
	setenv("GDK_PIXBUF_MODULE_FILE", "", 1);
}
#elif BOOST_OS_WINDOWS
std::unique_ptr<cli::Console> cli::open_console() noexcept { return std::make_unique<Console>(); }

cli::Console::Console() {
	_putenv_s("FONTCONFIG_PATH",".\\");
	setlocale(LC_ALL, ".UTF8");
	Platform::initWindowsConsole();
}

rust::String cli::roaming_folder() {
	PWSTR folder = nullptr;
	auto result = SHGetKnownFolderPath(FOLDERID_RoamingAppData, KF_FLAG_CREATE, nullptr, &folder);
	std::unique_ptr<WCHAR, decltype(&CoTaskMemFree)> cleanup(folder, CoTaskMemFree);
	if (FAILED(result) || !folder) throw std::runtime_error("Unable to determine where Application Data is stored");
	return std::filesystem::path(folder).u8string();
}

cli::Console::~Console() {
	FreeConsole();
}

void cli::console_write(bool error, rust::Slice<std::uint8_t const> bytes) noexcept {
	auto& out = error ? std::cerr : std::cout;
	out.write(reinterpret_cast<char const*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
	out.flush();
}

int Platform::stderr_fd = 2;

void Platform::initWindowsConsole() {
	// Preserve inherited pipes and redirected files. A GUI launch can have
	// no standard handles, and its parent may not have a console either.
	bool attached = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
	auto ensureOutput = [attached](FILE* file) {
		if (fileno(file) >= 0) return;
		FILE* opened = nullptr;
		if (!attached || freopen_s(&opened, "CONOUT$", "w", file) != 0)
			freopen_s(&opened, "NUL", "w", file);
	};
	ensureOutput(stdout);
	ensureOutput(stderr);
	stderr_fd = fileno(stderr);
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
