#include "performous-core/src/devices.rs.h"
#include "application.hh"
#include "unicode.hh"

#include <portaudio.h>
#include <optional>
#include <stdexcept>

std::int32_t cli::initialize_audio() noexcept { return Pa_Initialize(); }
rust::Str cli::audio_error(std::int32_t code) noexcept { return Pa_GetErrorText(code); }
void cli::terminate_audio() noexcept { Pa_Terminate(); }

namespace {
	static_assert(paPrimeOutputBuffersUsingStreamCallback == 0x08 && paNoFlag == 0);
	void check(PaError code) {
		if (code != paNoError) throw std::runtime_error(Pa_GetErrorText(code));
	}

	struct Device final: ::devices::NativeStream {
		Device(Device const&) = delete;
		Device& operator=(Device const&) = delete;
		std::size_t inputs;
		std::size_t outputs;
		std::optional<rust::Box<::devices::Callback>> callback;
		PaStream* stream = nullptr;

		explicit Device(::devices::StreamSpec const& request):
		  inputs(static_cast<std::size_t>(request.inputs)), outputs(static_cast<std::size_t>(request.outputs)) {
			PaStreamParameters in{request.index, request.inputs, paFloat32, request.latency, nullptr};
			PaStreamParameters out{request.index, request.outputs, paFloat32, request.latency, nullptr};
			check(Pa_OpenStream(&stream, request.inputs > 0 ? &in : nullptr,
				request.outputs > 0 ? &out : nullptr, request.rate, paFramesPerBufferUnspecified,
				request.flags, process, this));
		}

		~Device() override {
			if (stream) Pa_CloseStream(stream);
		}

		devices::StreamClose close_stream() noexcept override {
			if (!stream) return {};
			auto id = reinterpret_cast<std::uintptr_t>(stream);
			auto code = Pa_CloseStream(stream);
			stream = nullptr;
			return {id, code, devices::name_bytes(code == paNoError ? nullptr : Pa_GetErrorText(code))};
		}

		void start_stream(rust::Box<::devices::Callback> state) override {
			callback.emplace(std::move(state));
			check(Pa_StartStream(stream));
		}
		void stop_stream() override { check(Pa_AbortStream(stream)); }

		static int process(void const* inbuf, void* outbuf, unsigned long frames, PaStreamCallbackTimeInfo const*,
			PaStreamCallbackFlags, void* context) {
			auto const& device = *static_cast<Device const*>(context);
			if (!frames) return paContinue;
			if (!device.callback) return paAbort;
			// End the capture borrow before lending out the output buffer.
			auto const& callback = **device.callback;
			if (inbuf) callback.receive({static_cast<float const*>(inbuf), frames * device.inputs});
			if (outbuf) callback.render({static_cast<float*>(outbuf), frames * device.outputs});
			return paContinue;
		}
	};

	struct HostApis final : devices::Discovery {
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		std::int32_t api_count() const noexcept override { return Pa_GetHostApiCount(); }

		std::int32_t api_index(std::int32_t type) const noexcept override {
			static_assert(paAudioScienceHPI == 14 && paHostApiNotFound == -9979);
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

		std::unique_ptr<::devices::NativeStream> open_stream(::devices::StreamSpec const& request) const override {
			return std::make_unique<Device>(request);
		}
	};
}

devices::Discovery const& portaudio::apis() noexcept {
	static HostApis catalog;
	return catalog;
}

#ifdef PERFORMOUS_SCRIPTED_FRAMES
// Scripted frames can substitute the device list as well as messages.
settings::Labels const& configLabels() {
	struct Host final : settings::Labels {
		devices::Discovery const& audio_apis() const override { return portaudio::apis(); }
	};
	static Host const host;
	return host;
}
#endif
