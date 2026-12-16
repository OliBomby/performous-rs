#pragma once

#include "rust/cxx.h"
#include "framehost.hh"
#include "settingshost.hh"
#include <cstdint>
#include <memory>

namespace encoding { struct Codecs; }
namespace logging { enum class Level: std::uint8_t; }

namespace desktop { struct EventSource; struct DesktopSession; struct GameSetup; }

namespace cli {
	struct Build;
	struct Application;
	std::unique_ptr<Application> start_desktop(Build&) noexcept;
	struct Resource { virtual ~Resource() = default; };
	struct AudioInit;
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
		virtual AudioInit initialize_audio() noexcept = 0;
		virtual rust::String roaming_folder() = 0;
		virtual std::unique_ptr<Resource> start_logging(logging::Level level) noexcept = 0;
		virtual std::unique_ptr<Resource> finish_platform() noexcept = 0;
		virtual Features features() const noexcept = 0;
		virtual void configure_embedded() {}
		virtual AudioProbe audio_probe() noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual std::unique_ptr<settings::LocaleHost> scripted_catalog() { return {}; }
		virtual settings::Registry const& settings() const noexcept = 0;
#endif
		virtual desktop::GameSetup game_setup() const = 0;
		virtual std::unique_ptr<desktop::FrameHost> attach_game(rust::Box<desktop::DesktopSession>) const noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual std::unique_ptr<TestWindow> joystick_test() { return {}; }
		virtual std::unique_ptr<desktop::FrameHost> scripted_game(rust::Slice<std::uint8_t const>) noexcept { return {}; }
#endif
	};
}
