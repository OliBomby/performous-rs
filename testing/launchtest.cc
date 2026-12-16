#include "common.hh"
#include "game/unicode.hh"
#include "game/song.hh"
#include "performous-core/src/display.rs.h"
#include "performous-core/src/sdl.rs.h"
#include "performous-core/src/cli.rs.h"
#include "performous-core/src/cli/desktop.rs.h"
#include "performous-core/src/cli/exception.rs.h"
#include "performous-core/src/game.rs.h"
#include "performous-core/src/game/session.rs.h"

#include "performous-core/src/playback.rs.h"
#include "performous-core/src/playlist.rs.h"
#include "performous-core/src/browser.rs.h"
#include "performous-core/src/menu.rs.h"
#include "performous-core/src/devices.rs.h"
#include <algorithm>
#include <stdexcept>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace {
	class TestDesktop final : public desktop::FrameHost {
		std::vector<std::string>& calls;
		rust::Box<desktop::Desktop> state = desktop::desktop();
		static rust::Box<desktop::EventSource> recordedInput() {
			rust::Vec<desktop::PlatformInput> batch;
			batch.push_back({true, 0x300, 68, 0, 0x40, {}, 123});
			batch.push_back({true, 0x301, 68, 0, 0x40, {}, 123});
			batch.push_back({true, 0x300, 70, 0, 0x40, {}, 123});
			batch.push_back({true, 0x301, 70, 0, 0x40, {}, 123});
			batch.push_back({true, 0x303, 0, 0, 0, {'o', 'k'}, 123});
			batch.push_back({true, 0x300, 81, 0x40, 0x40, {}, 123});
			batch.push_back({true, 0x301, 81, 0, 0x40, {}, 123});
			batch.push_back({true, 0x300, 40, 0, 0x40, {}, 123});
			return desktop::queued_input(std::move(batch));
		}
		rust::Box<desktop::EventSource> events = recordedInput();
		rust::Box<menus::Performance> performance = menus::idle_performance();
		bool polling = false;
		unsigned frames = 0;
		rust::Box<library::Progress> progress = library::progress();
	public:
		rust::Box<settings::Registry> config = settings::registry();
		bool failLoading = false;
		bool failDraw = false;
		bool failCapture = false;
		rust::Box<desktop::Banners> messages = desktop::banners();
		settings::Labels const& labels;
		std::string text() {
			auto bytes = messages->current_text();
			return {bytes.begin(), bytes.end()};
		}
		std::string lastMessage;
		void observeMessage() {
			auto message = text();
			if (lastMessage == message) return;
			lastMessage = message;
			calls.push_back(message);
		}
		TestDesktop(std::vector<std::string>& log, settings::Labels const& locale): calls(log), labels(locale) {
			for (auto key: {"graphic/fps", "graphic/fullscreen", "game/keyboard_guitar", "game/keyboard_keytar",
					"game/keyboard_drumkit", "game/keyboard_dancepad"})
				config->setup_item(key) = settings::blank_item("bool");
			for (auto key: {"audio/preview_volume", "audio/music_volume"}) {
				auto& volume = config->setup_item(key);
				volume = settings::blank_item("uint");
				volume.short_desc = rust::String(key);
				volume.bounds = {0, 100, 5};
				volume.set_count(70);
			}
		}
		~TestDesktop() override { calls.emplace_back("drop"); }
		desktop::Feedback feedback() noexcept override { return {*messages, *config, labels}; }
		desktop::Desktop const& views() const noexcept override { return *state; }
		void screenshot() override {
			calls.emplace_back("capture");
			if (failCapture) throw std::runtime_error("capture failed");
		}
		void ready() noexcept override { calls.emplace_back("ready"); }
		void stop() noexcept override { calls.emplace_back("stop"); }
		library::Progress const& library_progress() const noexcept override { return *progress; }
		void begin_frame() noexcept override {
			observeMessage();
			state->activate(frames == 0 ? "Songs" : "Sing");
			if (++frames == 2) state->finish();
			calls.emplace_back("begin");
			polling = false;
		}
		bool scripted_draw(desktop::Layer layer) override {
			observeMessage();
			if (layer == desktop::Layer::Loading) {
				if (failLoading) throw std::runtime_error("loading failed");
				return true;
			}
			EXPECT_EQ(layer, desktop::Layer::Screen);
			calls.emplace_back("draw");
			if (std::exchange(failDraw, false)) throw std::runtime_error("draw failed");
			return true;
		}
		void sync_gpu() noexcept override { ADD_FAILURE() << "Unexpected benchmark sync"; }
		void swap() noexcept override { calls.emplace_back("swap"); }
		desktop::Desktop& runtime() noexcept override { return *state; }
		desktop::InputBatch input_batch() noexcept override {
			if (!std::exchange(polling, true)) calls.emplace_back("controllers");
			return {*events, *performance, *config, *state};
		}
		void resize() override {
			EXPECT_TRUE(config->snapshot("graphic/fullscreen").b());
			observeMessage();
			calls.emplace_back("resize");
		}
	};


	class TestWindow final : public cli::TestWindow {
		std::vector<std::string>& calls;
		static rust::Box<desktop::EventSource> recordedInput() {
			rust::Vec<desktop::PlatformInput> batch;
			batch.push_back({true, 0x300, 4, 0x40, 0, {'A'}, 0});
			batch.push_back({});
			batch.push_back({true, 0x300, 41, 0, 0, {}, 0});
			return desktop::queued_input(std::move(batch));
		}
		rust::Box<desktop::EventSource> input = recordedInput();
	public:
		explicit TestWindow(std::vector<std::string>& log): calls(log) {}
		~TestWindow() override { calls.emplace_back("close"); }
		void scripted_start() override { calls.emplace_back("start"); }
		desktop::EventSource& events() noexcept override {
			calls.emplace_back("input");
			return *input;
		}
		void blank() override { calls.emplace_back("clear"); }
		void swap() override { calls.emplace_back("swap"); }
	};


	struct Catalog final: settings::LocaleHost {
		unsigned warmed = 0;
		bool failFallback = false;
		bool failSorting = false;
		std::string selected;
		std::vector<std::string> log;
		void add_path(rust::Slice<std::uint8_t const> bytes) override { log.emplace_back(bytes.begin(), bytes.end()); }
		void start_catalog() override { log.emplace_back("start"); }
		void preload(rust::Str key) override { EXPECT_NE(std::string(key), "None"); ++warmed; }
		rust::String system_locale() const override { return "nl_NL.UTF-8"; }
		void select_locale(rust::Str key) override {
			selected = std::string(key);
			log.emplace_back("locale " + selected);
		}
		void standard_order() override {
			log.emplace_back("standard");
			if (failSorting) throw std::runtime_error("no sort order");
		}
		void search_order() override { log.emplace_back("search"); }
		void install_messages(rust::Str key) override {
			log.emplace_back("catalog " + std::string(key));
			if (key == "nl_NL.UTF-8") throw std::runtime_error("missing locale");
			if (failFallback) throw std::runtime_error("fallback unavailable");
		}
		void publish_collators() override { log.emplace_back("sort " + selected); }
	};

	class TestApplication final : public cli::Application {
		using Bytes = rust::Slice<std::uint8_t const>;
	public:
		std::vector<std::string> calls;
		bool audioAvailable = true;
		bool failPaths = false;
		std::vector<std::string> released;
		struct Resource final : cli::Resource {
			TestApplication& app;
			std::string name;
			Resource(TestApplication& owner, std::string id): app(owner), name(std::move(id)) {}
			~Resource() override { app.released.push_back(name); }
		};
		bool failLoading = false;
		bool failDraw = false;
		bool failCapture = false;
		rust::Box<settings::Registry> config = settings::registry();
		void print(bool error, Bytes bytes) noexcept override {
			calls.emplace_back((error ? "error " : "out ") + std::string(bytes.begin(), bytes.end()));
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		struct Audio final : cli::AudioDriver {
			TestApplication& app;
			explicit Audio(TestApplication& owner): app(owner) {}
			std::int32_t initialize() const noexcept override {
				app.calls.emplace_back("audio");
				return app.audioAvailable ? 0 : -9985;
			}
			rust::Str error_text(std::int32_t code) const noexcept override {
				EXPECT_EQ(code, -9985);
				return "Device unavailable";
			}
			void terminate() const noexcept override { app.released.emplace_back("audio"); }
		};
		std::unique_ptr<cli::AudioDriver> audio_driver() noexcept override {
			return std::make_unique<Audio>(*this);
		}
		void scripted_paths() override {
			calls.emplace_back("paths");
			if (failPaths) throw std::runtime_error("path error");
		}
		std::unique_ptr<cli::Resource> start_logging(logging::Level level) noexcept override {
			EXPECT_EQ(level, logging::Level::Info);
			calls.emplace_back("log");
			return std::make_unique<Resource>(*this, "log");
		}
		std::unique_ptr<cli::Resource> scripted_platform() noexcept override {
			calls.emplace_back("platform");
			return std::make_unique<Resource>(*this, "platform");
		}
		cli::Features features() const noexcept override { return {true, false, false}; }
		void configure_embedded() override {
			calls.emplace_back("read");
			auto& language = config->setup_item("game/language");
			language = settings::blank_item("uint");
			language.name = "game/language";
			for (auto key: {"paths/songs", "audio/devices"}) {
				auto& item = config->setup_item(key);
				item = settings::blank_item("string_list");
				item.value.text.push_back({});
			}
			auto& fullscreen = config->setup_item("graphic/fullscreen");
			fullscreen = settings::blank_item("bool");
			fullscreen.set_flag(true);
			for (auto key: {"graphic/window_width", "graphic/window_height"})
				config->setup_item(key) = settings::blank_item("int");
		}
		struct Probe final: devices::Discovery, settings::Labels {
			std::int32_t api_count() const noexcept override { return 1; }
			std::int32_t api_index(std::int32_t) const noexcept override { return 0; }
			encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
			devices::Api describe(std::int32_t) const override { return {8, devices::name_bytes("\xef\xbb\xbf" "ALSA"), 1, true}; }
			devices::DeviceInfo device(std::int32_t, std::int32_t) const override {
				return {0, devices::name_bytes("Test device"), 2, 2};
			}
			std::unique_ptr<devices::NativeStream> open_stream(devices::StreamSpec const&) const override {
				ADD_FAILURE() << "Audio overrides must not be used by --audiohelp";
				return {};
			}
			devices::Discovery const& audio_apis() const override { return *this; }
			rust::Vec<std::uint8_t> translate(Bytes key) const override {
				std::string text(key.begin(), key.end());
				if (text == "Screenshot taken!") text = "Translated screenshot";
				if (text == "Screenshot failed!") text = "Translated failure";
				rust::Vec<std::uint8_t> result;
				for (auto ch: text) result.push_back(ch);
				return result;
			}
			rust::String extended_count(rust::Str, std::size_t) const override { return {}; }
		} probe;
		cli::AudioProbe audio_probe() noexcept override {
			calls.emplace_back("devices");
			auto& backend = config->setup_item("audio/backend");
			backend = settings::blank_item("uint");
			backend.value.labels.emplace_back("Auto");
			config->setup_item("audio/devices").value.text.clear();
			return {probe, probe, *config};
		}
		settings::Registry const& settings() const noexcept override { return *config; }
		std::vector<std::string> values(rust::Str name) {
			std::vector<std::string> result;
			for (auto const& field: config->snapshot(name).value.text)
				result.emplace_back(field.bytes.begin(), field.bytes.end());
			return result;
		}
		std::unique_ptr<cli::TestWindow> joystick_test() override {
			EXPECT_FALSE(config->snapshot("graphic/fullscreen").b());
			EXPECT_EQ(config->setup_item("graphic/window_width").value.current.integer, 640);
			EXPECT_EQ(config->setup_item("graphic/window_height").value.current.integer, 360);
			calls.emplace_back("test");
			return std::make_unique<TestWindow>(calls);
		}
		std::unique_ptr<settings::LocaleHost> scripted_catalog() override {
			calls.emplace_back("catalog");
			return std::make_unique<Catalog>();
		}
		std::unique_ptr<desktop::FrameHost> scripted_game(Bytes path) noexcept override {
			calls.emplace_back("game " + std::string(path.begin(), path.end()));
			auto host = std::make_unique<TestDesktop>(calls, probe);
			host->failLoading = failLoading;
			host->failDraw = failDraw;
			host->failCapture = failCapture;
			return host;
		}

		bool run(std::initializer_list<std::string> args) {
			calls.clear();
			released.clear();
			rust::Vec<cli::Argument> list;
			for (auto const& arg: args)
				list.push_back(cli::argument({reinterpret_cast<std::uint8_t const*>(arg.data()), arg.size()}));
			return cli::launch(*this, std::move(list), "Game", "v");
		}
	};
}

// The test executable supplies its own process entry and application.
// No SDL, audio or graphics device is needed for startup diagnostics.
desktop::GameSetup desktop::game_setup() {
	throw std::logic_error("Scripted startup requested a live device");
}

std::unique_ptr<desktop::LiveHost> desktop::attach_game(rust::Box<playlist::Queue>, rust::Box<browser::Library>) noexcept {
	ADD_FAILURE() << "Scripted startup created a live game";
	return {};
}

bool desktop_sdl::read_rgb(std::int32_t, std::int32_t, rust::Slice<std::uint8_t>) noexcept {
	ADD_FAILURE() << "Scripted windows must not read an OpenGL framebuffer";
	return false;
}

std::int32_t cli::initialize_audio() noexcept { ADD_FAILURE(); return -1; }
rust::Str cli::audio_error(std::int32_t) noexcept { ADD_FAILURE(); return ""; }
void cli::terminate_audio() noexcept { ADD_FAILURE(); }
encoding::Codecs const& cli::desktop_codecs() noexcept { return UnicodeUtil::codecs(); }
cli::AudioProbe cli::desktop_probe() noexcept {
	ADD_FAILURE() << "Scripted startup requested a live audio device";
	static TestApplication fallback;
	return fallback.audio_probe();
}

cli::Build cli::start_desktop() noexcept {
	Build build{};
	build.package = "Game";
	build.version = "test";
	return build;
}

TEST(Launch, DesktopVersionUsesTheHostBuildBeforeOpeningAnyDevices) {
	auto build = cli::start_desktop();
	TestApplication app;
	rust::Vec<cli::Argument> args;
	std::string flag("--version");
	args.push_back(cli::argument({reinterpret_cast<std::uint8_t const*>(flag.data()), flag.size()}));
	ASSERT_TRUE(cli::launch(app, std::move(args), build.package, build.version));
	EXPECT_EQ(app.calls, std::vector<std::string>{"out Game test\n"});
}

TEST(Launch, appliesFolderAndDeviceOverridesOnlyAfterConfiguration) {
	TestApplication app;
	ASSERT_TRUE(app.run({"--log", "info", "a", "--audio", "line", "b", "--songlist", "out"}));
	EXPECT_THAT(app.released, ElementsAre("platform", "log", "audio"));
	EXPECT_THAT(app.values("paths/songs"), ElementsAre("a", "b"));
	EXPECT_THAT(app.values("audio/devices"), ElementsAre("line"));
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "catalog", "game out",
		"Loading audio samples... 50%", "Creating screens... 70%",
		"Entering main menu... 80%", "Loading complete! 100%", "ready", "begin", "draw", "swap", "controllers",
		"audio/preview_volume: 65", "resize",
		"begin", "capture", "Translated screenshot", "draw", "swap", "controllers", "resize", "stop", "drop"));
	ASSERT_TRUE(app.run({"--log", "info", "--jstest", "dir"}));
	EXPECT_THAT(app.values("paths/songs"), ElementsAre("dir"));
	EXPECT_THAT(app.values("audio/devices"), ElementsAre(""));
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "test", "start", "input",
		"out Keyboard key=4(A), modifier=CTRL.\n", "clear", "swap", "input", "close"));
}

TEST(Launch, FailedScreenshotShowsTheTranslatedNoticeAndStillDraws) {
	TestApplication app;
	app.failCapture = true;
	ASSERT_TRUE(app.run({"--log", "info"}));
	auto begin = std::find(app.calls.begin(), app.calls.end(), "capture");
	ASSERT_NE(begin, app.calls.end());
	EXPECT_THAT(std::vector<std::string>(begin, app.calls.end()), ElementsAre(
		"capture", "Translated failure", "draw", "swap", "controllers", "resize", "stop", "drop"));
}

TEST(Launch, LoadingDrawFailureStopsBeforeScreenCreation) {
	TestApplication app;
	app.failLoading = true;
	try {
		app.run({"--log", "info"});
		FAIL() << "A loading failure must reach the launcher";
	} catch (rust::Error const& error) {
		EXPECT_STREQ(error.what(), "loading failed");
	}
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "catalog", "game ",
		"Loading audio samples... 50%", "drop"));
	EXPECT_THAT(app.released, ElementsAre("platform", "log", "audio"));
}

TEST(Launch, FrameErrorFlashesOnceAndResumesOnTheNextDraw) {
	TestApplication app;
	app.failDraw = true;
	ASSERT_TRUE(app.run({"--log", "info"}));
	auto begin = std::find(app.calls.begin(), app.calls.end(), "draw");
	ASSERT_NE(begin, app.calls.end());
	EXPECT_THAT(std::vector<std::string>(begin, app.calls.end()), ElementsAre(
		"draw", "ERROR: draw failed",
		"begin", "draw", "swap", "controllers",
		"audio/music_volume: 65", "resize", "stop", "drop"));
}

TEST(Launch, PathFailureReleasesOnlyTheInitializedAudioLibrary) {
	TestApplication app;
	app.failPaths = true;
	EXPECT_THROW(app.run({}), rust::Error);
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths"));
	EXPECT_THAT(app.released, ElementsAre("audio"));
}

TEST(Launch, preservesEarlyReturnOrderAndAudioFailure) {
	TestApplication app;
	ASSERT_TRUE(app.run({"--log", "info", "--audiohelp", "--jstest", "--audio", "line", "dir"}));
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "devices",
	    ::testing::StartsWith("out PortAudio backends:\n"
	        "             └---#0: ALSA (1 devices):\n"
	        "                   └---#0: Test device (2 in, 2 out)\n"
	        "Example --audio parameters\n")));
	EXPECT_THAT(app.released, ElementsAre("platform", "log", "audio"));
	app.audioAvailable = false;
	ASSERT_FALSE(app.run({"--log", "debug"}));
	EXPECT_TRUE(app.released.empty());
	EXPECT_THAT(app.calls, ElementsAre("audio", "error Pa_Initialize failed: Device unavailable (-9985)\n"));
	ASSERT_TRUE(app.run({"--log", "debug", "--version", "--help"}));
	EXPECT_THAT(app.calls, ElementsAre("out Game v\n"));
}

TEST(Launch, LocaleFailureDoesNotPublishCollatorsIfFallbackAlsoFails) {
	Catalog catalog;
	catalog.failFallback = true;
	EXPECT_THROW(settings::set_language(catalog, "Dutch", true), rust::Error);
	EXPECT_THAT(catalog.log, ElementsAre("locale nl_NL.UTF-8", "standard", "search",
	    "catalog nl_NL.UTF-8", "catalog en_US.UTF-8"));
}

TEST(Launch, LocaleSetupFailureSkipsLaterOrdersButKeepsTheRequestedLanguage) {
	Catalog catalog;
	catalog.failSorting = true;
	settings::set_language(catalog, "Dutch", true);
	EXPECT_THAT(catalog.log, ElementsAre("locale nl_NL.UTF-8", "standard",
	    "catalog en_US.UTF-8", "sort nl_NL.UTF-8"));
}

TEST(Launch, LocaleCatalogFallsBackWithoutReplacingTheSelectedCollation) {
	Catalog catalog;
	auto language = settings::blank_item("uint");
	language.name = "game/language";
	settings::open_catalog(catalog, language, false, {}, {});
	EXPECT_EQ(catalog.warmed, 17u);
	EXPECT_THAT(catalog.log, ElementsAre(".", "./lang", "start", "locale nl_NL.UTF-8",
	    "standard", "search", "catalog nl_NL.UTF-8", "catalog en_US.UTF-8", "sort nl_NL.UTF-8"));
	EXPECT_EQ(std::string(settings::current_language()), "Dutch");
	catalog.log.clear();
	settings::set_language(catalog, "English", true);
	EXPECT_THAT(catalog.log, ElementsAre("locale en_US.UTF-8", "standard", "search",
	    "catalog en_US.UTF-8", "sort en_US.UTF-8"));
	EXPECT_EQ(std::string(settings::current_language()), "English");
}

TEST(Launch, NativeExceptionTextPreservesDiagnosticsAndTheActiveException) {
	auto message = [] {
		auto bytes = cli::exception_message();
		return std::string(bytes.begin(), bytes.end());
	};
	EXPECT_EQ(message(), "std::terminate() was called without an active exception.");
	try {
		throw std::runtime_error("decoder \xff");
	} catch (...) {
		auto original = std::current_exception();
		EXPECT_EQ(message(), "decoder \xff");
		EXPECT_EQ(std::current_exception(), original);
		try {
			throw 1;
		} catch (...) {
			EXPECT_EQ(message(), "Unknown exception (not derived from std::exception).");
		}
		EXPECT_EQ(message(), "decoder \xff");
	}
	try {
		throw std::runtime_error("");
	} catch (...) {
		EXPECT_TRUE(message().empty());
	}
}
