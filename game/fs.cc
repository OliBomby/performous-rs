#include "assets.hh"

#include "configuration.hh"

fs::path findFile(fs::path const& filename) {
	if (filename.empty()) throw std::logic_error("findFile expects a filename.");
	if (filename.is_absolute()) throw std::logic_error("findFile expects a filename without path.");
	auto file = assets::installation().resource(config["game/theme"].enum_name(), assets::bytes(filename.u8string()));
	if (!file.bytes.empty()) return assets::path(file);
	throw std::runtime_error("Cannot find file \"" + filename.string() + "\" in Performous theme or data folders");
}
