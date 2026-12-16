#include "performous-core/src/input.rs.h"

#include <SDL_joystick.h>
#ifdef USE_PORTMIDI
#include <portmidi.h>
#endif

namespace input {
	namespace {
		rust::Vec<std::uint8_t> bytes(char const* name) {
			rust::Vec<std::uint8_t> result;
			if (name) for (; *name; ++name) result.push_back(static_cast<std::uint8_t>(*name));
			return result;
		}

#ifdef USE_PORTMIDI
		struct Input final : MidiInput {
			PortMidiStream* stream = nullptr;
			~Input() override { if (stream) Pm_Close(stream); }
			std::uint32_t read() noexcept override {
				PmEvent event;
				return Pm_Read(stream, &event, 1) == 1 ? static_cast<std::uint32_t>(event.message) : 0u;
			}
		};
#endif

		struct Ports final : ControllerHost {
			JoystickName joystick_name(std::int32_t instance) const override {
				// Look up the current instance after hotplug without decoding profile bytes.
				auto joy = SDL_JoystickFromInstanceID(instance);
				auto name = joy ? SDL_JoystickName(joy) : nullptr;
				return {name != nullptr, bytes(name)};
			}
#ifdef USE_PORTMIDI
			bool started = false;
			bool start_midi() noexcept override {
				Pm_Initialize();
				started = true;
				return true;
			}
			~Ports() override {
				if (started) Pm_Terminate();
			}
			std::int32_t count() const noexcept override { return Pm_CountDevices(); }
			PortInfo info(std::int32_t id) const override {
				auto device = Pm_GetDeviceInfo(id);
				if (!device) return {};
				return {true, device->name != nullptr, bool(device->input), bool(device->opened), bytes(device->name)};
			}
			std::unique_ptr<MidiInput> open(std::int32_t id, std::int32_t capacity) override {
				auto input = std::make_unique<Input>();
				PortMidiStream* stream = nullptr;
				if (Pm_OpenInput(&stream, id, nullptr, capacity, nullptr, nullptr)) return {};
				input->stream = stream;
				return input;
			}
#else
			bool start_midi() noexcept override { return false; }
			std::int32_t count() const noexcept override { return 0; }
			PortInfo info(std::int32_t) const override { return {}; }
			std::unique_ptr<MidiInput> open(std::int32_t, std::int32_t) override { return {}; }
#endif
		};
	}

	std::unique_ptr<ControllerHost> ports() { return std::make_unique<Ports>(); }

}
