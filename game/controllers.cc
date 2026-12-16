#include "performous-core/src/input.rs.h"

#ifndef PERFORMOUS_CORE_ONLY
#include <SDL_joystick.h>
#ifdef USE_PORTMIDI
#include <portmidi.h>
#endif
#endif

namespace input {
#ifndef PERFORMOUS_CORE_ONLY
	namespace {
		rust::Vec<std::uint8_t> bytes(char const* name) {
			rust::Vec<std::uint8_t> result;
			if (name) for (; *name; ++name) result.push_back(static_cast<std::uint8_t>(*name));
			return result;
		}
	}

	JoystickName joystick_name(std::int32_t instance) {
		auto joy = SDL_JoystickFromInstanceID(instance);
		auto name = joy ? SDL_JoystickName(joy) : nullptr;
		return {name != nullptr, bytes(name)};
	}
#else
	JoystickName joystick_name(std::int32_t) {
		throw std::logic_error("recorded events must not open live controller ports");
	}
#endif

#if defined(USE_PORTMIDI) && !defined(PERFORMOUS_CORE_ONLY)
	std::unique_ptr<MidiHost> start_midi() {
		auto host = std::make_unique<MidiHost>();
		Pm_Initialize();
		return host;
	}
	MidiHost::~MidiHost() { Pm_Terminate(); }
	std::int32_t MidiHost::count() const noexcept { return Pm_CountDevices(); }

	PortInfo MidiHost::info(std::int32_t id) const {
		auto device = Pm_GetDeviceInfo(id);
		if (!device) return {};
		return {true, device->name != nullptr, bool(device->input), bool(device->opened), bytes(device->name)};
	}

	std::unique_ptr<MidiInput> MidiHost::open(std::int32_t id, std::int32_t capacity) {
		auto input = std::make_unique<MidiInput>();
		PortMidiStream* stream = nullptr;
		if (Pm_OpenInput(&stream, id, nullptr, capacity, nullptr, nullptr)) return {};
		input->stream = stream;
		return input;
	}

	MidiInput::~MidiInput() { if (stream) Pm_Close(stream); }
	MidiRead MidiInput::read() noexcept {
		PmEvent event{};
		auto count = Pm_Read(stream, &event, 1);
		return {count, static_cast<std::uint32_t>(event.message)};
	}
#else
	std::unique_ptr<MidiHost> start_midi() {
#ifdef PERFORMOUS_CORE_ONLY
		throw std::logic_error("recorded events must not open live controller ports");
#else
		return {};
#endif
	}
	MidiHost::~MidiHost() = default;
	std::int32_t MidiHost::count() const noexcept { return 0; }
	PortInfo MidiHost::info(std::int32_t) const { return {}; }
	std::unique_ptr<MidiInput> MidiHost::open(std::int32_t, std::int32_t) { return {}; }
	MidiInput::~MidiInput() = default;
	MidiRead MidiInput::read() noexcept { return {}; }
#endif
}
