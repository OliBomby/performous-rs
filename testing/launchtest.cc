#include "common.hh"
#include "game/unicode.hh"
#include "game/song.hh"
#include "performous-core/src/display.rs.h"
#include "performous-core/src/cli.rs.h"
#include "performous-core/src/cli/desktop.rs.h"
#include "performous-core/src/game.rs.h"

#include "performous-core/src/playback.rs.h"
#include "performous-core/src/sing.rs.h"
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
		rust::Box<input::ControllerState> controls = input::idle_controllers();
		bool polling = false;
		unsigned count = 0;
		unsigned frames = 0;
		rust::Box<library::Progress> progress = library::progress();
	public:
		rust::Box<settings::Registry> config = settings::registry();
		bool failDraw = false;
		bool failCapture = false;
		rust::Box<desktop::Banners> messages = desktop::banners();
		settings::Labels const& labels;
		std::string text() const {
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
		void render_loading() noexcept override { observeMessage(); }
		void load_sample(rust::Str name, rust::Str file) noexcept override {
			if (++count == 1 || count == 12) calls.emplace_back(std::string(name) + " " + std::string(file));
		}
		std::unique_ptr<menus::PanelHost> make_panels() noexcept override {
			calls.emplace_back("panels " + std::to_string(count));
			return {};
		}
		desktop::Desktop const& views() const noexcept override { return *state; }
		void screenshot() override {
			calls.emplace_back("capture");
			if (failCapture) throw std::runtime_error("capture failed");
		}
		void ready() noexcept override { calls.emplace_back("ready"); }
		void save() noexcept override { calls.emplace_back("save"); }
		library::Progress const& library_progress() const noexcept override { return *progress; }
		void loaded(std::size_t) noexcept override { ADD_FAILURE() << "Unexpected library notification"; }
		settings::Registry const& begin_frame() noexcept override {
			observeMessage();
			state->activate(frames == 0 ? "Songs" : "Sing");
			if (++frames == 2) state->finish();
			calls.emplace_back("begin");
			polling = false;
			return *config;
		}
		void draw() override {
			observeMessage();
			calls.emplace_back("draw");
			if (std::exchange(failDraw, false)) throw std::runtime_error("draw failed");
		}
		void sync_gpu() noexcept override { ADD_FAILURE() << "Unexpected benchmark sync"; }
		void swap() noexcept override { calls.emplace_back("swap"); }
		desktop::Desktop& runtime() noexcept override { return *state; }
		desktop::InputBatch input_batch() noexcept override {
			if (!std::exchange(polling, true)) calls.emplace_back("controllers");
			return {*events, *controls, *config, *state};
		}
		void resize() override {
			EXPECT_TRUE(config->snapshot("graphic/fullscreen").b());
			observeMessage();
			calls.emplace_back("resize");
		}
	};


	class TestWindow final : public cli::TestWindow {
		std::vector<std::string>& calls;
		int next = 0;
	public:
		explicit TestWindow(std::vector<std::string>& log): calls(log) {}
		~TestWindow() override { calls.emplace_back("close"); }
		rust::Box<input::ControllerState> open_controllers() override {
			calls.emplace_back("devices");
			return input::idle_controllers();
		}
		cli::TestEvent poll() override {
			using K = cli::TestKind;
			switch (next++) {
				case 0: return {K::Joystick, 0, {}, 0, {input::JoyKind::Axis, 12, 1, -32768}};
				case 1: return {K::Key, 4, "A", 0x40, {}};
				case 2: return {K::Idle, 0, {}, 0, {}};
				case 3: return {K::Joystick, 0, {}, 0, {input::JoyKind::Axis, 12, 1, -32768}};
				case 4: return {K::Key, 41, "Escape", 0, {}};
				default:
					calls.emplace_back("overrun");
					return {K::Close, 0, {}, 0, {}};
			}
		}
		void blank() override { calls.emplace_back("clear"); }
		void swap() override { calls.emplace_back("swap"); }
	};


	struct Catalog final: settings::LocaleHost {
		unsigned warmed = 0;
		std::vector<std::string> log;
		void add_path(rust::Slice<std::uint8_t const> bytes) override { log.emplace_back(bytes.begin(), bytes.end()); }
		void start_catalog() override { log.emplace_back("start"); }
		void preload(rust::Str key) override { EXPECT_NE(std::string(key), "None"); ++warmed; }
		rust::String system_locale() const override { return "nl_NL.UTF-8"; }
		void configure(rust::Str key) override {
			log.emplace_back("catalog " + std::string(key));
			if (key == "nl_NL.UTF-8") throw std::runtime_error("missing locale");
		}
		void fallback(rust::Str key) override { log.emplace_back("fallback " + std::string(key)); }
		void collators(rust::Str key) override { log.emplace_back("sort " + std::string(key)); }
	};

	class TestApplication final : public cli::Application {
		using Bytes = rust::Slice<std::uint8_t const>;
	public:
		std::vector<std::string> calls;
		bool audioAvailable = true;
		std::vector<std::string> released;
		struct Resource final : cli::Resource {
			TestApplication& app;
			std::string name;
			Resource(TestApplication& owner, std::string id): app(owner), name(std::move(id)) {}
			~Resource() override { app.released.push_back(name); }
		};
		bool failDraw = false;
		bool failCapture = false;
		rust::Box<settings::Registry> config = settings::registry();
		void print(bool error, Bytes bytes) noexcept override {
			calls.emplace_back((error ? "error " : "out ") + std::string(bytes.begin(), bytes.end()));
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		cli::AudioInit initialize_audio() noexcept override {
			calls.emplace_back("audio");
			if (!audioAvailable) return {-9985, "Device unavailable", {}};
			return {0, {}, std::make_unique<Resource>(*this, "audio")};
		}
		void bootstrap_paths() noexcept override { calls.emplace_back("paths"); }
		std::unique_ptr<cli::Resource> start_logging(logging::Level level) noexcept override {
			EXPECT_EQ(level, logging::Level::Info);
			calls.emplace_back("log");
			return std::make_unique<Resource>(*this, "log");
		}
		std::unique_ptr<cli::Resource> finish_platform() noexcept override {
			calls.emplace_back("platform");
			return std::make_unique<Resource>(*this, "platform");
		}
		cli::Features features() const noexcept override { return {true, false, false}; }
		void configure() noexcept override {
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
			devices::Lookup lookup(std::int32_t) const noexcept override { return {0, false}; }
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
			rust::String item_count(std::size_t) const override { return {}; }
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
		cli::CatalogSetup catalog() override {
			calls.emplace_back("catalog");
			return {std::make_unique<Catalog>(), nullptr};
		}
		std::unique_ptr<desktop::FrameHost> open_game(Bytes path) noexcept override {
			calls.emplace_back("game " + std::string(path.begin(), path.end()));
			auto host = std::make_unique<TestDesktop>(calls, probe);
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
std::unique_ptr<cli::Application> cli::start_desktop(cli::Build& build) noexcept {
	build.package = "Game";
	build.version = "test";
	return std::make_unique<TestApplication>();
}

TEST(Launch, DesktopVersionUsesTheHostBuildBeforeOpeningAnyDevices) {
	cli::Build build{};
	auto app = cli::start_desktop(build);
	rust::Vec<cli::Argument> args;
	std::string flag("--version");
	args.push_back(cli::argument({reinterpret_cast<std::uint8_t const*>(flag.data()), flag.size()}));
	ASSERT_TRUE(cli::launch(*app, std::move(args), build.package, build.version));
	EXPECT_EQ(dynamic_cast<TestApplication&>(*app).calls, std::vector<std::string>{"out Game test\n"});
}

TEST(Launch, appliesFolderAndDeviceOverridesOnlyAfterConfiguration) {
	TestApplication app;
	ASSERT_TRUE(app.run({"--log", "info", "a", "--audio", "line", "b", "--songlist", "out"}));
	EXPECT_THAT(app.released, ElementsAre("platform", "log", "audio"));
	EXPECT_THAT(app.values("paths/songs"), ElementsAre("a", "b"));
	EXPECT_THAT(app.values("audio/devices"), ElementsAre("line"));
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "catalog", "game out",
		"Loading audio samples... 50%", "drum bass sounds/drum_bass.ogg", "notice.ogg notice.ogg", "Creating screens... 70%", "panels 12",
		"Entering main menu... 80%", "Loading complete! 100%", "ready", "begin", "draw", "swap", "controllers",
		"audio/preview_volume: 65", "resize",
		"begin", "capture", "Translated screenshot", "draw", "swap", "controllers", "resize", "save", "drop"));
	ASSERT_TRUE(app.run({"--log", "info", "--jstest", "dir"}));
	EXPECT_THAT(app.values("paths/songs"), ElementsAre("dir"));
	EXPECT_THAT(app.values("audio/devices"), ElementsAre(""));
	EXPECT_THAT(app.calls, ElementsAre("audio", "paths", "log", "platform", "read", "test", "devices",
		"out Joy ID=12, axis=1, value=-32768.\n", "out Keyboard key=4(A), modifier=CTRL.\n", "clear", "swap", "close"));
}

TEST(Launch, FailedScreenshotShowsTheTranslatedNoticeAndStillDraws) {
	TestApplication app;
	app.failCapture = true;
	ASSERT_TRUE(app.run({"--log", "info"}));
	auto begin = std::find(app.calls.begin(), app.calls.end(), "capture");
	ASSERT_NE(begin, app.calls.end());
	EXPECT_THAT(std::vector<std::string>(begin, app.calls.end()), ElementsAre(
		"capture", "Translated failure", "draw", "swap", "controllers", "resize", "save", "drop"));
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
		"audio/music_volume: 65", "resize", "save", "drop"));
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

TEST(Launch, RendersOnceForEachStereoModeAndCompositesLeftBeforeRight) {
	struct Target final: display::RenderTarget {
		std::vector<std::string> steps;
		display::Transforms stack = display::transforms();
		bool fail = false;
		unsigned released = 0;
		bool bound = false;
		bool failBuffer = false;
		display::Transforms& layers() noexcept override { return stack; }
		void sync_layers(bool) noexcept override {}
		void release_texture() noexcept override {
			EXPECT_TRUE(stack.colors.empty());
			EXPECT_EQ(stack.projections.size(), 1u);
			++released;
		}
		void notice(rust::Str) override { steps.emplace_back("warn"); }
		rust::Box<settings::Registry> config = settings::registry();
		bool supported = false;
		settings::Registry const& settings() const noexcept override { return *config; }
		bool viewport_array() const noexcept override { return supported; }
		void setup(display::StereoParams const& params, bool) override {
			if (params.separation != 0.f) EXPECT_FLOAT_EQ(params.separation, 0.025f);
			steps.emplace_back(params.separation != 0.f ? "stereo" : "mono");
		}
		bool fullscreen = false;
		bool begin_draw() override {
			steps.emplace_back("clear");
			return fullscreen;
		}
		void present() override {
			EXPECT_TRUE(stack.projections.empty());
			EXPECT_TRUE(stack.colors.empty());
			EXPECT_FALSE(bound);
			steps.emplace_back("swap");
		}
		void direct(bool split) override { steps.emplace_back(split ? "split" : "direct"); }
		void draw_screen() override {
			steps.emplace_back("screen");
			if (failBuffer) throw std::runtime_error("Scene failed");
		}
		void draw_banners(desktop::Layer layer) override {
			steps.emplace_back(layer == desktop::Layer::Loading ? "loading" : "banners");
		}
		display::StereoBuffer slot{};
		unsigned allocations = 0;
		std::vector<std::string> attachments;
		bool failDepth = false;
		display::StereoBuffer& buffer() noexcept override { return slot; }
		display::StereoBuffer make_buffer(display::Extent) override {
			struct Frame final: display::Framebuffer {
				Target& target;
				explicit Frame(Target& owner): target(owner) {}
				void bind() const noexcept override { EXPECT_FALSE(target.bound); target.bound = true; }
				void unbind() const noexcept override { EXPECT_TRUE(target.bound); target.bound = false; }
				void allocate(display::Attachment part, display::Extent size, std::uint32_t program) override {
					EXPECT_FALSE(target.bound);
					EXPECT_EQ(program, 47u);
					EXPECT_EQ(size.height, 1200.f);
					bool depth = part == display::Attachment::Depth;
					target.attachments.push_back(depth ? "depth" : "color");
					if (depth && target.failDepth) throw std::runtime_error("Depth failed");
				}
				void attach(display::Attachment part) const noexcept override {
					EXPECT_TRUE(target.bound);
					target.attachments.push_back(part == display::Attachment::Depth ? "bind depth" : "bind color");
				}
				OpenGLTexture& color() override { throw std::logic_error("Unexpected GPU access"); }
			};
			++allocations;
			return {std::make_unique<Frame>(*this), {800, 1200}, 47};
		}
		void unbind_buffer() noexcept override {
			EXPECT_TRUE(bound);
			EXPECT_EQ(stack.projections.size(), 1u);
			bound = false;
		}
		void render_buffer(display::Extent eye) override {
			EXPECT_TRUE(bound);
			EXPECT_FLOAT_EQ(eye.width, 800.f);
			EXPECT_FLOAT_EQ(eye.height, 600.f);
			steps.emplace_back("buffer");
		}
		void composite(display::StereoParams const& params) override {
			EXPECT_FLOAT_EQ(params.separation, 0.f);
			EXPECT_FALSE(bound);
			steps.emplace_back("composite");
		}
		void draw_eye(display::Eye const& eye) override {
			EXPECT_EQ(stack.colors.size(), 1u);
			EXPECT_EQ(stack.projections.size(), 1u);
			steps.emplace_back(eye.additive ? "right" : "left");
			if (fail && eye.additive) throw std::runtime_error("Right eye upload failed");
		}
	} target;
	auto& stereo = target.config->setup_item("graphic/stereo3d");
	auto& type = target.config->setup_item("graphic/stereo3dtype");
	auto& separation = target.config->setup_item("graphic/stereo3dseparation");
	stereo = settings::blank_item("bool");
	type = settings::blank_item("uint");
	separation = settings::blank_item("float");
	separation.value.current.decimal = 25.f;
	auto render = [&](desktop::Layer layer, bool enabled, bool supported, std::uint16_t mode, bool full) {
		stereo.set_flag(enabled);
		type.set_count(mode);
		target.supported = supported;
		target.fullscreen = full;
		display::render_window(target, layer);
	};
	render(desktop::Layer::Screen, false, false, 0, false);
	render(desktop::Layer::Screen, true, false, 0, false);
	render(desktop::Layer::Screen, true, false, 0, false);
	render(desktop::Layer::Screen, true, true, 2, true);
	render(desktop::Layer::Screen, true, true, 1, false);
	render(desktop::Layer::Loading, false, false, 0, false);
	render(desktop::Layer::Loading, true, true, 1, false);
	EXPECT_THAT(target.steps, ElementsAre(
		"clear", "mono", "direct", "screen", "banners",
		"clear", "warn", "mono", "direct", "screen", "banners",
		"clear", "mono", "direct", "screen", "banners",
		"clear", "stereo", "split", "screen", "banners",
		"clear", "stereo", "buffer", "screen", "banners", "composite", "left", "right",
		"clear", "mono", "direct", "loading", "swap",
		"clear", "stereo", "buffer", "loading", "composite", "left", "right", "swap"));
	EXPECT_EQ(target.allocations, 1u);
	EXPECT_THAT(target.attachments, ElementsAre("color", "depth", "bind color", "bind depth"));
	auto released = target.released;
	target.failBuffer = true;
	EXPECT_THROW(render(desktop::Layer::Screen, true, true, 1, false), rust::Error);
	EXPECT_FALSE(target.bound);
	EXPECT_EQ(target.released, released);
	EXPECT_TRUE(target.stack.projections.empty());
	target.failBuffer = false;
	target.fail = true;
	EXPECT_THROW(render(desktop::Layer::Screen, true, true, 1, false), rust::Error);
	EXPECT_EQ(target.released, released + 1);
	target.steps.clear();
	EXPECT_THROW(render(desktop::Layer::Loading, true, true, 1, false), rust::Error);
	EXPECT_EQ(target.steps.back(), "right");
	EXPECT_EQ(target.released, released + 2);
	EXPECT_TRUE(target.stack.colors.empty());
	EXPECT_TRUE(target.stack.projections.empty());
	render(desktop::Layer::Screen, false, false, 0, false);
	EXPECT_EQ(target.steps.back(), "banners");
	target.slot.resource.reset();
	target.failDepth = true;
	EXPECT_THROW(render(desktop::Layer::Loading, true, true, 1, false), rust::Error);
	EXPECT_FALSE(target.bound);
	EXPECT_FALSE(target.slot.resource);
	EXPECT_TRUE(target.stack.projections.empty());
	target.failDepth = target.fail = false;
	render(desktop::Layer::Loading, true, true, 1, false);
	EXPECT_EQ(target.allocations, 3u);
	EXPECT_EQ(target.steps.back(), "swap");
}

TEST(Launch, LocaleCatalogFallsBackWithoutReplacingTheSelectedCollation) {
	Catalog catalog;
	auto language = settings::blank_item("uint");
	language.name = "game/language";
	settings::open_catalog(catalog, language, false, {}, {});
	EXPECT_EQ(catalog.warmed, 17u);
	EXPECT_THAT(catalog.log, ElementsAre(".", "./lang", "start", "catalog nl_NL.UTF-8", "fallback en_US.UTF-8", "sort nl_NL.UTF-8"));
	EXPECT_EQ(std::string(settings::current_language()), "Dutch");
	catalog.log.clear();
	settings::set_language(catalog, "English", true);
	EXPECT_THAT(catalog.log, ElementsAre("catalog en_US.UTF-8", "sort en_US.UTF-8"));
	EXPECT_EQ(std::string(settings::current_language()), "English");
}
