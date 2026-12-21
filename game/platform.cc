#include "platform.hh"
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
