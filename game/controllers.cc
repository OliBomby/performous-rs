#include "performous-core/src/input.rs.h"

#ifndef PERFORMOUS_CORE_ONLY
#include <SDL_joystick.h>
#include <cstring>
#ifdef USE_PORTMIDI
#include <portmidi.h>
#endif
#endif

namespace input {
#ifndef PERFORMOUS_CORE_ONLY
	namespace {
		DeviceName read_name(char const* name) {
			if (!name) return {};
			return named_device({reinterpret_cast<std::uint8_t const*>(name), std::strlen(name)});
		}
	}

	DeviceName joystick_name(std::int32_t instance) {
		auto joy = SDL_JoystickFromInstanceID(instance);
		return read_name(joy ? SDL_JoystickName(joy) : nullptr);
	}
#else
	DeviceName joystick_name(std::int32_t) {
		throw std::logic_error("recorded events must not open live controller ports");
	}
#endif

#if defined(USE_PORTMIDI) && !defined(PERFORMOUS_CORE_ONLY)
	bool start_midi() {
		Pm_Initialize();
		return true;
	}
	void stop_midi() noexcept { Pm_Terminate(); }
	std::int32_t midi_count() noexcept { return Pm_CountDevices(); }

	PortInfo midi_info(std::int32_t id) {
		auto device = Pm_GetDeviceInfo(id);
		if (!device) return {};
		return {true, bool(device->input), bool(device->opened), read_name(device->name)};
	}

	std::unique_ptr<MidiInput> midi_open(std::int32_t id, std::int32_t capacity) {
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
	bool start_midi() {
#ifdef PERFORMOUS_CORE_ONLY
		throw std::logic_error("recorded events must not open live controller ports");
#else
		return false;
#endif
	}
	void stop_midi() noexcept {}
	std::int32_t midi_count() noexcept { return 0; }
	PortInfo midi_info(std::int32_t) { return {}; }
	std::unique_ptr<MidiInput> midi_open(std::int32_t, std::int32_t) { return {}; }
	MidiInput::~MidiInput() = default;
	MidiRead MidiInput::read() noexcept { return {}; }
#endif
}
