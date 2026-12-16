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

fs::path findFile(fs::path const& filename);  ///< Look for the specified file in theme and data folders.
