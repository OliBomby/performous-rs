#pragma once

#include "config.hh"

#include <cstdint>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string_view>
#include <vector>

namespace fs {
	using namespace std::filesystem;
	using std::ifstream;
	using std::fstream;
	using std::ofstream;
}

struct PathCache {
	/// Determine where the important system paths and most importantly the config schema are. Must be run before any of the functions below.
	static void pathBootstrap();
};

fs::path findFile(fs::path const& filename);  ///< Look for the specified file in theme and data folders.
