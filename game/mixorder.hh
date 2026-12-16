#pragma once

#include "rust/cxx.h"
#include "performous-core/src/library.rs.h"
#include <memory>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>

namespace playback {
	// Use the linked standard library's string hash, including its ABI
	// choices on Apple platforms. A view hashes the same bytes as a string.
	inline std::uint64_t name_hash(rust::Str name) noexcept {
		return std::hash<std::string_view>{}({name.data(), name.size()});
	}

	// Floating point summation must follow the platform STL's traversal.
	// Keep only the names here. All sources and lifetimes belong to Rust.
	inline rust::Vec<std::size_t> native_order(library::Music const& files) {
		std::unordered_map<std::string, std::size_t> tracks;
		for (std::size_t i = 0; i < files.stems.size(); ++i)
			if (!files.stems[i].file.empty()) tracks.emplace(std::string(files.stems[i].name), i);
		rust::Vec<std::size_t> indices;
		indices.reserve(tracks.size());
		for (auto const& track: tracks) indices.push_back(track.second);
		return indices;
	}

	class SampleOrder {
		std::unordered_set<std::string> names;
		rust::Vec<rust::String> order_names() const {
			rust::Vec<rust::String> order;
			order.reserve(names.size());
			for (auto const& key: names) order.emplace_back(key);
			return order;
		}
	public:
		SampleOrder() = default;
		explicit SampleOrder(rust::Slice<rust::String const> current) {
			if (current.empty()) return;
			// A full table can move here before its next rehash.
			// Rebuild the current groups without any intermediate growth.
			names.rehash(current.size());
			for (auto i = current.size(); i > 0; --i) names.emplace(std::string(current[i - 1]));
		}
		static rust::Vec<rust::String> columns(rust::Slice<rust::String const> keys) {
			SampleOrder order;
			for (auto const& key: keys) order.names.emplace(std::string(key));
			return order.order_names();
		}
		rust::Vec<rust::String> insert(rust::Str name) {
			if (!names.emplace(name.data(), name.size()).second) return {};
			return order_names();
		}
		void erase(rust::Str name) { names.erase(std::string(name)); }
	};

	inline std::unique_ptr<SampleOrder> sample_order(rust::Slice<rust::String const> current) {
		return std::make_unique<SampleOrder>(current);
	}
}
