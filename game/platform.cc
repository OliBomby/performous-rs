#include "platform.hh"
#if defined(_WIN32) && !defined(__MINGW32__)
#include <filesystem>
#include <vector>
#include "performous-core/src/browser.rs.h"
#include <algorithm>

void browser::sort_paths(rust::Slice<browser::Key> keys) {
	// Native drive and separator comparisons, with a single UTF-16
	// conversion per row and no cross-language calls during sorting.
	if (keys.size() < 2) return;
	std::vector<std::filesystem::path> paths(keys.size());
	for (auto const& key: keys) {
		if (key.text.empty()) continue;
		auto first = reinterpret_cast<char const*>(key.text.data());
		paths.at(key.index) = std::filesystem::u8path(first, first + key.text.size());
	}
	std::stable_sort(keys.data(), keys.data() + keys.size(), [&](auto const& a, auto const& b) {
		if (!a.number || !b.number) return a.number < b.number;
		return paths[a.index].compare(paths[b.index]) < 0;
	});
}
#endif
