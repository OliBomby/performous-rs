#pragma once

#include "rust/cxx.h"
#include <cstddef>
#include <cstdint>
#include <memory>
#include <stdexcept>

namespace input {
	struct PortInfo;
	struct DeviceName;
	struct MidiRead;
	struct MidiInput final {
		MidiInput() = default;
		MidiInput(MidiInput const&) = delete;
		MidiInput& operator=(MidiInput const&) = delete;
		~MidiInput();
		MidiRead read() noexcept;
	private:
		friend std::unique_ptr<MidiInput> midi_open(std::int32_t, std::int32_t);
		void* stream = nullptr;
	};

	DeviceName joystick_name(std::int32_t instance);
	bool start_midi();
	void stop_midi() noexcept;
	std::int32_t midi_count() noexcept;
	PortInfo midi_info(std::int32_t id);
	std::unique_ptr<MidiInput> midi_open(std::int32_t id, std::int32_t capacity);

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	// Reference for the Rust controller and MIDI expression tests.
	struct NativePattern {
		virtual ~NativePattern() = default;
		virtual bool matches(rust::Slice<std::uint8_t const> name) const = 0;
	};
	std::unique_ptr<NativePattern> compile_pattern(rust::Str expression);
#endif
}
