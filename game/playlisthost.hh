#pragma once

#include "rust/cxx.h"
#include <algorithm>
#include <memory>
#include <random>

namespace playlist {
	// Keep the platform's shuffle algorithm and random engine. Rust lends
	// the queue exclusively while the permutation is applied.
	template<class Entry> void shuffle_entries(rust::Slice<Entry> entries) {
		std::shuffle(entries.data(), entries.data() + entries.size(), std::mt19937(std::random_device()()));
	}

	template<class Name> void shuffle_backgrounds(rust::Slice<Name> names) {
		shuffle_entries(names);
	}

}
