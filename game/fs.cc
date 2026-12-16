#include "assets.hh"

#include "configuration.hh"
#include "platform.hh"

#if (BOOST_OS_WINDOWS)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>  // Before the other Windows headers, which need its types
#include <shlobj.h>
#endif

void PathCache::pathBootstrap() {
	std::string roaming;
#if (BOOST_OS_WINDOWS)
	PWSTR folder = nullptr;
	auto result = SHGetKnownFolderPath(FOLDERID_RoamingAppData, KF_FLAG_CREATE, nullptr, &folder);
	std::unique_ptr<WCHAR, decltype(&CoTaskMemFree)> cleanup(folder, CoTaskMemFree);
	if (FAILED(result) || !folder) throw std::runtime_error("Unable to determine where Application Data is stored");
	roaming = fs::path(folder).u8string();
#endif
	assets::bootstrap(SHARED_DATA_DIR, LOCALE_DIR, assets::bytes(roaming));
}

fs::path findFile(fs::path const& filename) {
	if (filename.empty()) throw std::logic_error("findFile expects a filename.");
	if (filename.is_absolute()) throw std::logic_error("findFile expects a filename without path.");
	auto file = assets::installation().resource(config["game/theme"].enum_name(), assets::bytes(filename.u8string()));
	if (!file.bytes.empty()) return assets::path(file);
	throw std::runtime_error("Cannot find file \"" + filename.string() + "\" in Performous theme or data folders");
}
