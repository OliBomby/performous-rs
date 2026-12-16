#define SDL_MAIN_HANDLED
#include "unicode.hh"
#include "game.hh"
#include "config.hh"
#include "performous-core/src/scores.rs.h"
#include "i18n.hh"
#include "log.hh"
#include "platform.hh"
#include "songs.hh"
#include "graphic/window.hh"
#include "webcam.hh"
#include "webserver.hh"

// Screens
#include "menu.hh"

#include "performous-core/src/cli.rs.h"
#include "performous-core/src/cli/desktop.rs.h"
#include <portaudio.h>
#include <boost/predef/os/windows.h>
#include <SDL_main.h>

#include <cstdlib>
#include <cstdint>
#include <ctime>
#include <exception>
#include <iostream>
#include <optional>

#if 0 // Translation keys for the Rust startup sequence
_("Loading audio samples...") _("Creating screens...")
_("Entering main menu...") _("Loading complete!")
_("Done Loading!\n Loaded {0} songs.")
_("Screenshot taken!") _("Screenshot failed!")
#endif

class DesktopHost final: public desktop::LiveHost {
	Game gm;
	menus::PanelServices services{gm};
	Songs songs{gm.library()};
	std::optional<WebServer> server;

public:
	DesktopHost(rust::Box<playlist::Queue> queue, rust::Box<browser::Library> library):
	    gm(std::move(queue), std::move(library)) {}

	menus::SharedPanel shared_panel() noexcept override {
		auto& library = gm.library();
		return {services, *library.history, *library.view, *library.loader,
		        gm.getCurrentPlayList(), *library.backgrounds};
	}

	void ready() noexcept override { server.emplace(gm, songs); }
	void stop() noexcept override { server.reset(); }
};

// The console is available before parsing arguments. The Rust launcher
// acquires the remaining resources only after handling early exits.
class NativeApplication final : public cli::Application {
#if BOOST_OS_WINDOWS
	Platform console;
#endif
	struct Audio final: cli::AudioDriver {
		std::int32_t initialize() const noexcept override { return Pa_Initialize(); }
		rust::Str error_text(std::int32_t code) const noexcept override { return Pa_GetErrorText(code); }
		void terminate() const noexcept override { Pa_Terminate(); }
	};

public:
	void print(bool error, rust::Slice<std::uint8_t const> bytes) noexcept override {
		auto& out = error ? std::cerr : std::cout;
		out.write(reinterpret_cast<char const*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
		out.flush();
	}

	encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
	std::unique_ptr<cli::AudioDriver> audio_driver() noexcept override {
		return std::make_unique<Audio>();
	}
	cli::Features features() const noexcept override {
		cli::Features available{false, Webcam::enabled(), WebServer::enabled()};
#ifdef USE_PORTMIDI
		available.midi = true;
#endif
		return available;
	}

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	settings::Registry const& settings() const noexcept override { return config.get(); }
#endif
	cli::AudioProbe audio_probe() noexcept override {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		return {portaudio::apis(), configLabels(), config.get()};
#else
		return {portaudio::apis(), configLabels()};
#endif
	}

	desktop::GameSetup game_setup() const override { return display::game_setup(); }
	std::unique_ptr<desktop::LiveHost> attach_game(rust::Box<playlist::Queue> queue,
	                                             rust::Box<browser::Library> library) const noexcept override {
		return std::make_unique<DesktopHost>(std::move(queue), std::move(library));
	}
};

std::unique_ptr<cli::Application> cli::start_desktop(cli::Build& build) noexcept {
	// Catch native failures on the throwing thread without unwinding main.
	std::set_terminate(terminate_native);
	SDL_SetMainReady();
	auto app = std::make_unique<NativeApplication>();
	std::srand(static_cast<unsigned>(std::time(nullptr)));
	build.package = PACKAGE;
	build.version = VERSION;
	build.shared = SHARED_DATA_DIR;
	build.locale = LOCALE_DIR;
	return app;
}
