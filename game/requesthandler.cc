#ifdef USE_WEBSERVER
#include "webhost.hh"
#include "performous-core/src/web.rs.h"
#include "fs.hh"
#include "i18n.hh"
#include "unicode.hh"
#include <iterator>

rust::Vec<std::uint8_t> remote::asset(rust::Str path) {
	auto name = fs::path(std::string(path)).filename().string();
	auto filename = findFile(name).u8string();
	rust::Vec<std::uint8_t> result;
	result.reserve(filename.size());
	for (auto byte: filename) result.push_back(static_cast<std::uint8_t>(byte));
	return result;
}

rust::Vec<remote::Translation> remote::language() {
	static const std::string keys[] = {
		translate_noop("Performous web frontend"),
		translate_noop("View database"),
		translate_noop("View playlist"),
		translate_noop("Search and add"),
		translate_noop("Sort by"),
		translate_noop("Artist"),
		translate_noop("Title"),
		translate_noop("Language"),
		translate_noop("Edition"),
		translate_noop("Creator"),
		translate_noop("Sort order"),
		translate_noop("Normal"),
		translate_noop("Inverted"),
		translate_noop("Update every 10 sec"),
		translate_noop("Refresh database"),
		translate_noop("Upcoming songs"),
		translate_noop("Refresh playlist"),
		translate_noop("Web interface by Niek Nooijens and Arjan Speiard, for full credits regarding Performous see /docs/Authors.txt"),
		translate_noop("Search"),
		translate_noop("Available songs"),
		translate_noop("Search for songs"),
		translate_noop("Yes"),
		translate_noop("No"),
		translate_noop("Move up"),
		translate_noop("Move down"),
		translate_noop("Set position"),
		translate_noop("Remove song"),
		translate_noop("Desired position of song"),
		translate_noop("Cancel"),
		translate_noop("Successfully removed song from playlist."),
		translate_noop("Failed removing song from playlist!"),
		translate_noop("Successfully changed position of song."),
		translate_noop("Failed changing position of song!"),
		translate_noop("Successfully moved song up."),
		translate_noop("Failed moving song up!"),
		translate_noop("Successfully moved song down."),
		translate_noop("Failed moving song down!"),
		translate_noop("Successfully added song to the playlist."),
		translate_noop("Failed adding song to the playlist!"),
		translate_noop("No songs found with current filter."),
		translate_noop("Has error")
	};
	rust::Vec<remote::Translation> items;
	items.reserve(std::size(keys));
	for (auto const& key: keys)
		items.push_back({rust::String(UnicodeUtil::toLower(key)), rust::String(_(key))});
	return items;
}
#endif
