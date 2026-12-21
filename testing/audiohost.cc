#include "performous-core/src/devices.rs.h"
#include "application.hh"

#include <portaudio.h>

namespace {
	struct HostApis final : devices::Discovery {
		std::int32_t api_count() const noexcept override { return Pa_GetHostApiCount(); }

		std::int32_t api_index(std::int32_t type) const noexcept override {
			if (type < 0 || type > paAudioScienceHPI) return paHostApiNotFound;
			return Pa_HostApiTypeIdToHostApiIndex(PaHostApiTypeId(type));
		}

		devices::Api describe(std::int32_t index) const override {
			auto info = Pa_GetHostApiInfo(index);
			if (!info) return {};
			return {info->type, devices::name_bytes(info->name), info->deviceCount, true};
		}

		devices::DeviceInfo device(std::int32_t api, std::int32_t local) const override {
			auto index = Pa_HostApiDeviceIndexToDeviceIndex(api, local);
			auto info = Pa_GetDeviceInfo(index);
			if (!info || !info->name) return {};
			return {index, devices::name_bytes(info->name),
				info->maxInputChannels, info->maxOutputChannels};
		}

		bool live_streams() const noexcept override { return true; }
		std::unique_ptr<devices::NativeStream> open_stream(devices::StreamSpec const&) const override { return {}; }
	};
}

devices::Discovery const& portaudio::apis() noexcept {
	static HostApis catalog;
	return catalog;
}

// Scripted frames can substitute the device list as well as messages.
settings::Labels const& configLabels() {
	struct Host final : settings::Labels {
		devices::Discovery const& audio_apis() const override { return portaudio::apis(); }
	};
	static Host const host;
	return host;
}
