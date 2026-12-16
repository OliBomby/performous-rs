#pragma once

#include "rust/cxx.h"
#include "framehost.hh"
#include <cstdint>
#include <memory>

namespace encoding { struct Codecs; }
namespace logging { enum class Level: std::uint8_t; }

namespace desktop { struct EventSource; }

namespace cli {
	struct Build;
	struct Application;
	std::unique_ptr<Application> start_desktop(Build&) noexcept;
	struct Resource { virtual ~Resource() = default; };
	struct AudioInit;
	struct AudioProbe;
	struct InitialSettings;
	struct CatalogSetup;
	struct Features;

	struct TestWindow {
		virtual ~TestWindow() = default;
		virtual rust::Box<input::ControllerState> open_controllers() = 0;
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
		virtual AudioInit initialize_audio() noexcept = 0;
		virtual rust::String roaming_folder() = 0;
		virtual std::unique_ptr<Resource> start_logging(logging::Level level) noexcept = 0;
		virtual std::unique_ptr<Resource> finish_platform() noexcept = 0;
		virtual Features features() const noexcept = 0;
		virtual InitialSettings initial_settings() noexcept = 0;
		virtual CatalogSetup catalog() = 0;
		virtual AudioProbe audio_probe() noexcept = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual std::unique_ptr<TestWindow> joystick_test() = 0;
		virtual std::unique_ptr<desktop::FrameHost> open_game(rust::Slice<std::uint8_t const> songlist) noexcept = 0;
	};
}
