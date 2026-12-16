#pragma once

#include "rust/cxx.h"
#include "framehost.hh"
#include <cstdint>
#include <memory>

namespace encoding { struct Codecs; }
namespace logging { enum class Level: std::uint8_t; }

namespace desktop { struct EventSource; struct GameSession; struct GameSetup; }
namespace desktop_sdl { struct WindowSetup; }

namespace cli {
	struct Build;
	struct Application;
	std::unique_ptr<Application> start_desktop(Build&) noexcept;
	struct Resource { virtual ~Resource() = default; };
	struct AudioInit;
	struct AudioProbe;
	struct CatalogSetup;
	struct Features;

	struct TestWindow {
		virtual ~TestWindow() = default;
		virtual desktop_sdl::WindowSetup window_setup() noexcept = 0;
		virtual void blank() = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual bool scripted_start() { return false; }
		virtual desktop::EventSource& events() noexcept = 0;
		virtual void swap() = 0;
#else
		virtual desktop_sdl::System& system() noexcept = 0;
#endif
	};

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
		virtual CatalogSetup catalog() = 0;
		virtual AudioProbe audio_probe() noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual settings::Registry const& settings() const noexcept = 0;
#endif
		virtual std::unique_ptr<TestWindow> joystick_test() = 0;
		virtual desktop::GameSetup game_setup() const = 0;
		virtual std::unique_ptr<desktop::FrameHost> attach_game(rust::Box<desktop_sdl::System>, rust::Box<desktop::GameSession>) const noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual std::unique_ptr<desktop::FrameHost> scripted_game(rust::Slice<std::uint8_t const>) noexcept { return {}; }
#endif
	};
}
