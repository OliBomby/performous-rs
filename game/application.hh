#pragma once

#include "rust/cxx.h"
#include "framehost.hh"
#include "settingshost.hh"
#include <cstdint>
#include <memory>

namespace encoding { struct Codecs; }
namespace logging { enum class Level: std::uint8_t; }

namespace desktop { struct EventSource; }

namespace cli {
#ifdef _WIN32
	rust::Vec<std::uint16_t> roaming_folder();
#elif defined(__APPLE__)
	rust::String bundle_resources() noexcept;
	rust::String preferred_language() noexcept;
	void set_bundle_value(rust::Slice<std::uint8_t const>, rust::String) noexcept;
#endif
	struct NativeException;
	NativeException active_exception() noexcept;
	void install_terminate() noexcept;
	void main_ready() noexcept;
	void seed_random() noexcept;
	encoding::Codecs const& desktop_codecs() noexcept;
	std::int32_t initialize_audio() noexcept;
	rust::Str audio_error(std::int32_t) noexcept;
	void terminate_audio() noexcept;
#ifdef _WIN32
	struct Console {
		Console();
		~Console();
	};
	std::unique_ptr<Console> open_console() noexcept;
	void console_write(bool, rust::Slice<std::uint8_t const>) noexcept;
#endif

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct AudioProbe;
	struct Features;
	struct Resource { virtual ~Resource() = default; };
	struct AudioDriver {
		virtual ~AudioDriver() = default;
		virtual std::int32_t initialize() const noexcept = 0;
		virtual rust::Str error_text(std::int32_t code) const noexcept = 0;
		virtual void terminate() const noexcept = 0;
	};
	struct TestWindow {
		virtual ~TestWindow() = default;
		virtual void scripted_start() = 0;
		virtual desktop::EventSource& events() noexcept = 0;
		virtual void blank() = 0;
		virtual void swap() = 0;
	};

	// All calls stay on the SDL main thread. An unhandled platform error
	// still reaches the game's fatal error handler at its original site.
	struct Application {
		virtual ~Application() = default;
		virtual void print(bool error, rust::Slice<std::uint8_t const> bytes) noexcept = 0;
		virtual encoding::Codecs const& codecs() const noexcept = 0;
		virtual std::unique_ptr<AudioDriver> audio_driver() noexcept = 0;
		virtual Features features() const noexcept = 0;
		virtual void configure_embedded() {}
		virtual AudioProbe audio_probe() noexcept = 0;
		virtual std::unique_ptr<Resource> start_logging(logging::Level) noexcept { return {}; }
		virtual void scripted_paths() {}
		virtual std::unique_ptr<Resource> scripted_platform() noexcept { return {}; }
		virtual std::unique_ptr<settings::LocaleHost> scripted_catalog() { return {}; }
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual std::unique_ptr<TestWindow> joystick_test() { return {}; }
		virtual std::unique_ptr<desktop::FrameHost> scripted_game(rust::Slice<std::uint8_t const>) noexcept { return {}; }
	};
#endif
}
