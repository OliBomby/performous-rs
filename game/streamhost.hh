#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <cstring>
#include <stdexcept>

namespace encoding { struct Codecs; }
namespace cli { encoding::Codecs const& desktop_codecs() noexcept; }

namespace devices {
	struct DeviceInfo;
	struct Api;
	struct NativeStream;
	struct StreamSpec;
	struct StreamClose;
	// Names point into PortAudio's descriptors or static test data.
	// The discovery owner keeps these alive until enumeration ends.
	inline rust::Slice<std::uint8_t const> name_bytes(char const* name) noexcept {
		if (!name) return {};
		return {reinterpret_cast<std::uint8_t const*>(name), std::strlen(name)};
	}
#if defined(PERFORMOUS_SCRIPTED_FRAMES) || defined(PERFORMOUS_CORE_ONLY)
	struct Discovery {
		virtual ~Discovery() = default;
		virtual encoding::Codecs const& codecs() const noexcept = 0;
		virtual std::int32_t api_count() const noexcept = 0;
		virtual std::int32_t api_index(std::int32_t type) const noexcept = 0;
		virtual Api describe(std::int32_t index) const = 0;
		virtual DeviceInfo device(std::int32_t api, std::int32_t local) const = 0;
		virtual std::unique_ptr<NativeStream> open_stream(StreamSpec const& request) const = 0;
	};
#endif
	std::unique_ptr<NativeStream> open_native_stream(StreamSpec const& request);
	struct Callback;

	// Each successful open transfers ownership to the session. The callback
	// stays in the stream until PortAudio has closed the device.
	struct NativeStream {
		virtual ~NativeStream() = default;
		virtual void start_stream(rust::Box<Callback>) = 0;
		virtual void stop_stream() = 0;
		virtual StreamClose close_stream() noexcept = 0;
	};

}

#if defined(PERFORMOUS_SCRIPTED_FRAMES) || defined(PERFORMOUS_CORE_ONLY)
namespace portaudio {
#ifdef PERFORMOUS_CORE_ONLY
	inline devices::Discovery const& apis() { throw std::runtime_error("Missing desktop labels"); }
#else
	devices::Discovery const& apis() noexcept;
#endif
}
#endif
