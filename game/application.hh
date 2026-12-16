#pragma once

#include "rust/cxx.h"
#include "framehost.hh"
#include "settingshost.hh"
#include <cstdint>
#include <memory>

namespace encoding { struct Codecs; }
namespace logging { enum class Level: std::uint8_t; }

namespace desktop { struct EventSource; struct GameSetup; }
namespace playlist { struct Queue; }
namespace browser { struct Library; }

namespace platform { struct Bundle; }

namespace cli {
#ifdef _WIN32
	rust::String roaming_folder();
#elif defined(__APPLE__)
	rust::String bundle_resources() noexcept;
	rust::String preferred_language() noexcept;
	void apply_bundle(platform::Bundle&) noexcept;
#endif
	struct NativeException;
	NativeException active_exception() noexcept;
	struct Build;
	struct Application;
	std::unique_ptr<Application> start_desktop(Build&) noexcept;
	struct Resource { virtual ~Resource() = default; };
	struct AudioDriver {
		virtual ~AudioDriver() = default;
		virtual std::int32_t initialize() const noexcept = 0;
		virtual rust::Str error_text(std::int32_t code) const noexcept = 0;
		virtual void terminate() const noexcept = 0;
	};
	struct AudioProbe;
	struct Features;

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct TestWindow {
		virtual ~TestWindow() = default;
		virtual void scripted_start() = 0;
		virtual desktop::EventSource& events() noexcept = 0;
		virtual void blank() = 0;
		virtual void swap() = 0;
	};
#endif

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
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual std::unique_ptr<Resource> start_logging(logging::Level) noexcept { return {}; }
		virtual void scripted_paths() {}
		virtual std::unique_ptr<Resource> scripted_platform() noexcept { return {}; }
		virtual std::unique_ptr<settings::LocaleHost> scripted_catalog() { return {}; }
		virtual settings::Registry const& settings() const noexcept = 0;
#endif
		virtual desktop::GameSetup game_setup() const = 0;
		virtual std::unique_ptr<desktop::LiveHost> attach_game(rust::Box<playlist::Queue>, rust::Box<browser::Library>) const noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual std::unique_ptr<TestWindow> joystick_test() { return {}; }
		virtual std::unique_ptr<desktop::FrameHost> scripted_game(rust::Slice<std::uint8_t const>) noexcept { return {}; }
#endif
	};
}
