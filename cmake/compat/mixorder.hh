#pragma once

#include "rust/cxx.h"
#include <memory>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>

namespace playback {
	// Only the index permutation depends on the platform STL. The stream
	// handles stay with the Rust controller for their entire lifetime.
	inline rust::Vec<std::size_t> midi_order(rust::Slice<std::uint32_t const> ports) {
		std::unordered_map<unsigned, std::size_t> slots;
		for (std::size_t i = 0; i < ports.size(); ++i) slots.emplace(ports[i], i);
		rust::Vec<std::size_t> order;
		order.reserve(slots.size());
		for (auto const& slot: slots) order.push_back(slot.second);
		return order;
	}

	inline std::uint64_t name_hash(rust::Str name) noexcept {
		return std::hash<std::string_view>{}({name.data(), name.size()});
	}

	// Floating point summation must follow the platform STL's traversal.
	// Keep only the names here. All sources and lifetimes belong to Rust.
	template<class Key> inline rust::Vec<std::size_t> native_order(rust::Slice<Key const> keys) {
		std::unordered_map<std::string, std::size_t> tracks;
		for (auto const& key: keys) tracks.emplace(std::string(key.name), key.index);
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

	inline std::unique_ptr<SampleOrder> sample_order() {
		return std::make_unique<SampleOrder>();
	}
}
