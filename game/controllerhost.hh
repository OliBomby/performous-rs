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
	template<class Port>
	rust::Vec<std::size_t> midi_order(rust::Slice<Port> ports) {
		std::unordered_map<unsigned, std::size_t> slots;
		for (std::size_t i = 0; i < ports.size(); ++i) slots.emplace(ports[i].device, i);
		rust::Vec<std::size_t> order;
		order.reserve(slots.size());
		for (auto const& slot: slots) order.push_back(slot.second);
		return order;
	}

	struct MidiInput {
		virtual ~MidiInput() = default;
		virtual std::uint32_t read() noexcept = 0;
	};

	// Only the SDL thread uses these handles.
	struct ControllerHost {
		virtual ~ControllerHost() = default;
		virtual JoystickName joystick_name(std::int32_t instance) const = 0;
		virtual bool start_midi() noexcept = 0;
		virtual std::int32_t count() const noexcept = 0;
		virtual PortInfo info(std::int32_t id) const = 0;
		virtual std::unique_ptr<MidiInput> open(std::int32_t id, std::int32_t capacity) = 0;
	};

#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<ControllerHost> ports() {
		throw std::logic_error("Controller ports require the Performous desktop build");
	}
#else
	std::unique_ptr<ControllerHost> ports();
#endif

	// Only custom expressions outside the portable byte regex subset.
	struct NativePattern {
		virtual ~NativePattern() = default;
		virtual bool matches(rust::Slice<std::uint8_t const> name) const = 0;
	};
	std::unique_ptr<NativePattern> compile_pattern(rust::Str expression);
}
