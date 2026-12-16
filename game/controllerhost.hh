#pragma once

#include "rust/cxx.h"
#include <cstddef>
#include <cstdint>
#include <memory>
#include <stdexcept>
#include <unordered_map>

namespace input {
	struct PortInfo;
	struct JoystickName;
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

	struct MidiRead;
	struct MidiInput final {
		MidiInput() = default;
		MidiInput(MidiInput const&) = delete;
		MidiInput& operator=(MidiInput const&) = delete;
		~MidiInput();
		MidiRead read() noexcept;
	private:
		friend struct MidiHost;
		void* stream = nullptr;
	};

	// Rust closes the individual inputs before releasing the MIDI library.
	struct MidiHost final {
		MidiHost() = default;
		MidiHost(MidiHost const&) = delete;
		MidiHost& operator=(MidiHost const&) = delete;
		~MidiHost();
		std::int32_t count() const noexcept;
		PortInfo info(std::int32_t id) const;
		std::unique_ptr<MidiInput> open(std::int32_t id, std::int32_t capacity);
	};

	JoystickName joystick_name(std::int32_t instance);
	std::unique_ptr<MidiHost> start_midi();

	// Only custom expressions outside the portable byte regex subset.
	struct NativePattern {
		virtual ~NativePattern() = default;
		virtual bool matches(rust::Slice<std::uint8_t const> name) const = 0;
	};
	std::unique_ptr<NativePattern> compile_pattern(rust::Str expression);
}
