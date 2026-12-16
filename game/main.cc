#define SDL_MAIN_HANDLED
#include "assets.hh"
#include "unicode.hh"
#include "game.hh"
#include "config.hh"
#include "performous-core/src/scores.rs.h"
#include <epoxy/gl.h>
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
#include <csignal>
#include <exception>
#include <iostream>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

#if 0 // Translation keys for the Rust startup sequence
_("Loading audio samples...") _("Creating screens...")
_("Entering main menu...") _("Loading complete!")
_("Done Loading!\n Loaded {0} songs.")
_("Screenshot taken!") _("Screenshot failed!")
#endif

class DesktopHost final: public desktop::FrameHost {
	// The Rust launcher owns one of these for the session. Declaration
	// order keeps all resources used by screen destructors alive.
	Window window;
	Game gm;
	Window::Target target{window, gm};
	Songs songs{gm.library()};
	std::optional<WebServer> server;

public:
	DesktopHost(rust::Box<desktop_sdl::System> system, rust::Box<desktop::GameSession> session):
	  window(std::move(system)), gm(window, std::move(session)) {}

	desktop::Feedback feedback() noexcept override {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		return {gm.banners(), config.get(), configLabels()};
#else
		return {gm.banners(), configLabels()};
#endif
	}
	desktop::Drawing drawing() noexcept override { return target.drawing(); }

	std::unique_ptr<menus::PanelHost> make_panels() noexcept override {
		return makePanels(gm);
	}

	desktop::Desktop const& views() const noexcept override { return gm.runtime(); }
	void ready() noexcept override { server.emplace(gm, songs); }
	void stop() noexcept override { server.reset(); }

	library::Progress const& library_progress() const noexcept override { return gm.library().loader->progress(); }

	void sync_gpu() noexcept override { glFinish(); }
	desktop::Desktop& runtime() noexcept override { return gm.runtime(); }
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	desktop::InputBatch input_batch() noexcept override {
		return {window.system().events(), gm.performance(), config.get(), gm.runtime()};
	}
	void screenshot() override { window.system().screenshot(); }
	void swap() noexcept override { window.system().swap(); }
	void resize() override { window.system().apply_mode(); }
#else
	desktop::InputBatch input_batch() noexcept override {
		return {window.system(), gm.performance(), gm.runtime()};
	}
	desktop_sdl::System& window_system() noexcept override { return window.system(); }
#endif
};

// Keep std::terminate at the original throw site. A catch in main would
// unwind the frames needed by a debugger and miss other threads entirely.
[[noreturn]] static void fatalErrorHandler() {
	// Guard against recursion (if anything below throws, std::terminate() is called again on
	// this thread) and against several threads failing at once (the others wait here until
	// the first one aborts the process, so only one popup is shown).
	static std::mutex fatalErrorMutex;
	thread_local bool insideHandler = false;
	if (insideHandler) std::abort();
	insideHandler = true;
	std::lock_guard<std::mutex> lock(fatalErrorMutex);

	// Rethrowing and catching here only handles a copy of the exception inside this handler.
	// The stack frames of the original throw are left as they are.
	std::string msg = "std::terminate() was called without an active exception.";
	if (std::exception_ptr eptr = std::current_exception()) {
		try {
			std::rethrow_exception(eptr);
		} catch (std::exception const& e) {
			msg = e.what();
		} catch (...) {
			msg = "Unknown exception (not derived from std::exception).";
		}
	}

	desktop_sdl::report_fatal(assets::bytes(msg));
	std::abort(); // Not exit(): abort keeps the stack intact for the debugger / core dump.
}

// The console is available before parsing arguments. The Rust launcher
// acquires the remaining resources only after handling early exits.
class NativeApplication final : public cli::Application {
#if BOOST_OS_WINDOWS
	Platform console;
#endif
	struct Audio final: cli::Resource {
		~Audio() override { Pa_Terminate(); }
	};
	struct Log final: cli::Resource {
		explicit Log(logging::Level level): logger(level) {}
		SpdLogger logger;
	};

public:
	void print(bool error, rust::Slice<std::uint8_t const> bytes) noexcept override {
		auto& out = error ? std::cerr : std::cout;
		out.write(reinterpret_cast<char const*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
		out.flush();
	}

	encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
	cli::AudioInit initialize_audio() noexcept override {
		auto code = Pa_Initialize();
		if (code != paNoError) return {code, Pa_GetErrorText(code), {}};
		return {0, {}, std::make_unique<Audio>()};
	}
	rust::String roaming_folder() override { return Platform::roaming_folder(); }
	std::unique_ptr<cli::Resource> start_logging(logging::Level level) noexcept override {
		return std::make_unique<Log>(level);
	}
	std::unique_ptr<cli::Resource> finish_platform() noexcept override {
#if BOOST_OS_WINDOWS
		return {};
#else
		struct Environment final: cli::Resource { Platform platform; };
		return std::make_unique<Environment>();
#endif
	}

	cli::Features features() const noexcept override {
		cli::Features available{false, Webcam::enabled(), WebServer::enabled()};
#ifdef USE_PORTMIDI
		available.midi = true;
#endif
		return available;
	}

	cli::CatalogSetup catalog() override {
		auto const* root = std::getenv("PERFORMOUS_ROOT");
		return {i18n::catalog(), root ? std::make_unique<std::string>(root) : nullptr};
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

	desktop::GameSetup game_setup() const override { return Window::game_setup(); }
	std::unique_ptr<desktop::FrameHost> attach_game(rust::Box<desktop_sdl::System> system, rust::Box<desktop::GameSession> session) const noexcept override {
		return std::make_unique<DesktopHost>(std::move(system), std::move(session));
	}
};

std::unique_ptr<cli::Application> cli::start_desktop(cli::Build& build) noexcept {
	std::set_terminate(fatalErrorHandler);
	SDL_SetMainReady();
	auto app = std::make_unique<NativeApplication>();
	std::srand(static_cast<unsigned>(std::time(nullptr)));
	build.package = PACKAGE;
	build.version = VERSION;
	build.shared = SHARED_DATA_DIR;
	build.locale = LOCALE_DIR;
	return app;
}
