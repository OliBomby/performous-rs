#define SDL_MAIN_HANDLED
#include "unicode.hh"
#include "audio.hh"
#include "configuration.hh"
#include "config.hh"
#include "performous-core/src/scores.rs.h"
#include "i18n.hh"
#include "log.hh"
#include "platform.hh"
#include "graphic/window.hh"
#include "webcam.hh"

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
#ifdef USE_WEBSERVER
	build.server = true;
#endif
#ifdef USE_PORTMIDI
	build.midi = true;
#endif
	return build;
}
