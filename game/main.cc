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
#include "performous-core/src/cli/exception.rs.h"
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

std::int32_t cli::initialize_audio() noexcept { return Pa_Initialize(); }
rust::Str cli::audio_error(std::int32_t code) noexcept { return Pa_GetErrorText(code); }
void cli::terminate_audio() noexcept { Pa_Terminate(); }
encoding::Codecs const& cli::desktop_codecs() noexcept { return UnicodeUtil::codecs(); }
cli::AudioProbe cli::desktop_probe() noexcept {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	return {portaudio::apis(), configLabels(), config.get()};
#else
	return {portaudio::apis(), configLabels()};
#endif
}

std::unique_ptr<desktop::LiveHost> desktop::attach_game(rust::Box<playlist::Queue> queue,
                                                       rust::Box<browser::Library> library) noexcept {
	return std::make_unique<DesktopHost>(std::move(queue), std::move(library));
}

cli::Build cli::start_desktop() noexcept {
	Build build{};
	// Catch native failures on the throwing thread without unwinding main.
	std::set_terminate(terminate_native);
	SDL_SetMainReady();
#if BOOST_OS_WINDOWS
	build.console = std::make_unique<Console>();
#endif
	std::srand(static_cast<unsigned>(std::time(nullptr)));
	build.package = PACKAGE;
	build.version = VERSION;
	build.shared = SHARED_DATA_DIR;
	build.locale = LOCALE_DIR;
	build.webcam = Webcam::enabled();
	build.server = WebServer::enabled();
#ifdef USE_PORTMIDI
	build.midi = true;
#endif
	return build;
}
