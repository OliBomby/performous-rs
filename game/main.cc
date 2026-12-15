#define SDL_MAIN_HANDLED
#include "assets.hh"
#include "unicode.hh"
#include "game.hh"
#include "config.hh"
#include "controllers.hh"
#include "players.hh"
#include "performous-core/src/scores.rs.h"
#include "fs.hh"
#include "graphic/glutil.hh"
#include "i18n.hh"
#include "log.hh"
#include "platform.hh"
#include "songs.hh"
#include "graphic/window.hh"
#include "webcam.hh"
#include "webserver.hh"

// Screens
#include "screen_sing.hh"
#include "menu.hh"

#include "performous-core/src/cli.rs.h"
#include "performous-core/src/cli/desktop.rs.h"
#include <portaudio.h>
#include <boost/predef/os/windows.h>
#include <fmt/format.h>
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
_("Screenshot taken!") _("Screenshot failed!")
#endif

class DesktopHost final: public desktop::FrameHost {
	// The Rust launcher owns one of these for the session. Declaration
	// order keeps all resources used by screen destructors alive.
	Window window;
	Songs songs;
	Game gm;
	std::optional<WebServer> server;

	Window& startWindow() {
		loadFonts();
		window.start();
		return window;
	}

public:
	explicit DesktopHost(rust::Slice<std::uint8_t const> songlist):
	  songs(songlist), gm(startWindow()) {}

	void loading(rust::Str key, float progress) noexcept override {
		gm.loading(_(std::string(key)), progress);
	}

	void load_sample(rust::Str name, rust::Str file) noexcept override {
		gm.getAudio().load_theme_effect(*config.live, name, file);
	}

	std::unique_ptr<sing::StageHost> make_stage() noexcept override {
		return makeStage(gm, songs.database(), songs.backgrounds());
	}

	std::unique_ptr<menus::PanelHost> make_panels() noexcept override {
		return makePanels(gm, songs);
	}

	desktop::Desktop const& views() const noexcept override { return gm.runtime(); }
	void screenshot() override { window.screenshot(); }
	void screenshot_notice(rust::Str message) noexcept override {
		gm.banners().notice(assets::bytes(_(std::string(message))));
	}
	void ready() noexcept override { server.emplace(gm, songs); }
	void save() noexcept override { writeConfig(gm); }

	library::Progress const& library_progress() const noexcept override { return songs.progress(); }
	settings::Registry const& begin_frame() noexcept override {
		return *config.live;
	}
	void loaded(std::size_t count) noexcept override {
		gm.dialog(fmt::format(_("Done Loading!\n Loaded {0} songs."), count));
	}

	// CXX turns runtime errors into Rust Results. Keep logic errors and
	// other fatal exceptions out of the recoverable frame path.
	template<typename Callback>
	static void guarded(Callback call) {
		try { call(); }
		catch (rust::Error const& e) { throw std::runtime_error(e.what()); }
		catch (std::runtime_error const&) { throw; }
		catch (...) { std::terminate(); }
	}

	void draw() override {
		guarded([&] { window.render(gm, desktop::Layer::Screen); });
	}
	void sync_gpu() noexcept override { glFinish(); }
	void swap() noexcept override { window.swap(); }
	void flash(rust::Str text) override {
		guarded([&] { gm.banners().notice_text(text); });
	}
	desktop::Desktop& runtime() noexcept override { return gm.runtime(); }
	desktop::InputBatch input_batch() noexcept override {
		return {window.events(), gm.controllers(), *config.live, gm.runtime()};
	}
	void flash_setting(rust::Str key) override { gm.flashSetting(key); }
	void close_dialog() noexcept override { gm.banners().close_dialog(); }
	void resize() override { window.resize(); }
};

class JoystickWindow final : public cli::TestWindow {
	Window window;
public:
	JoystickWindow() { window.start(); }
	rust::Box<input::ControllerState> open_controllers() override {
		return input::controllers(UnicodeUtil::codecs(), *config.live, input::ports());
	}
	cli::TestEvent poll() override { return window.pollTest(); }
	void blank() override { window.blank(); }
	void swap() override { window.swap(); }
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
	void bootstrap_paths() noexcept override { PathCache::pathBootstrap(); }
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
		return {input::midiEnabled, Webcam::enabled(), WebServer::enabled()};
	}

	void configure() noexcept override {
		config.live->load(UnicodeUtil::codecs());
	}

	cli::CatalogSetup catalog() override {
		auto const* root = std::getenv("PERFORMOUS_ROOT");
		return {i18n::catalog(), root ? std::make_unique<std::string>(root) : nullptr};
	}

	settings::Registry const& settings() const noexcept override { return *config.live; }
	cli::AudioProbe audio_probe() noexcept override {
		return {portaudio::apis(), configLabels(), *config.live};
	}


	std::unique_ptr<cli::TestWindow> joystick_test() override {
		return std::make_unique<JoystickWindow>();
	}
	std::unique_ptr<desktop::FrameHost> open_game(rust::Slice<std::uint8_t const> songlist) noexcept override {
		return std::make_unique<DesktopHost>(songlist);
	}
};

std::unique_ptr<cli::Application> cli::start_desktop(cli::Build& build) noexcept {
	std::set_terminate(fatalErrorHandler);
	SDL_SetMainReady();
	auto app = std::make_unique<NativeApplication>();
	std::srand(static_cast<unsigned>(std::time(nullptr)));
	build.package = PACKAGE;
	build.version = VERSION;
	return app;
}
