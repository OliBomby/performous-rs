#include "common.hh"
#include "game/unicode.hh"
#include "performous-core/src/devices.rs.h"
#include "performous-core/src/playback.rs.h"
#include "performous-core/src/platform.rs.h"
#include <optional>
#include <stdexcept>
#include <vector>

namespace {
	class DeviceSetup final: public devices::Discovery {
		struct Stream final: devices::NativeStream {
			DeviceSetup const& setup;
			int id;
			std::optional<rust::Box<devices::Callback>> callback;
			explicit Stream(DeviceSetup const& host): setup(host), id(++host.opened) {}
			~Stream() override {
				callback.reset();
				setup.lifetime.emplace_back("release " + std::to_string(id));
			}
			devices::StreamClose close_stream() noexcept override {
				EXPECT_TRUE(callback.has_value());
				setup.calls.emplace_back("close " + std::to_string(id));
				setup.lifetime.push_back(setup.calls.back());
				if (setup.failClose > 0) {
					--setup.failClose;
					return {static_cast<std::size_t>(id), -1, devices::name_bytes("close failed")};
				}
				return {};
			}
			void start_stream(rust::Box<devices::Callback> state) override {
				callback.emplace(std::move(state));
				float samples[8]{};
				if ((*callback)->render({samples, 8})) setup.calls.emplace_back("output");
				setup.calls.emplace_back("start");
				if (setup.failStart > 0) { --setup.failStart; throw std::runtime_error("start failed"); }
			}
			void stop_stream() override {
				setup.calls.emplace_back("stop " + std::to_string(id));
				if (setup.failStop > 0) { --setup.failStop; throw std::runtime_error("stop failed"); }
			}
		};
	public:
		mutable std::vector<std::string> calls, lifetime;
		mutable std::vector<std::int32_t> requested;
		mutable std::vector<float> latencies;
		rust::Box<settings::Registry> config = settings::registry();
		DeviceSetup() {
			auto& latency = config->setup_item("audio/latency");
			latency = settings::blank_item("float");
			latency.value.current.decimal = 0.025f;
		}
		mutable std::vector<std::uint32_t> flags;
		mutable int opened = 0;
		mutable int failOpen = 0;
		mutable int failStart = 0;
		mutable int failStop = 0;
		mutable int failClose = 0;

		std::int32_t api_count() const noexcept override {
			calls.emplace_back("list APIs");
			return 1;
		}
		std::int32_t api_index(std::int32_t backend) const noexcept override {
			requested.push_back(backend);
			return 0;
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		devices::Api describe(std::int32_t) const override {
			return {8, devices::name_bytes("ALSA"), 1, true};
		}
		devices::DeviceInfo device(std::int32_t, std::int32_t local) const override {
			calls.emplace_back("enumerate");
			return {17, devices::name_bytes("USB"), 3, 2};
		}
		std::unique_ptr<devices::NativeStream> open_stream(devices::StreamSpec const& request) const override {
			latencies.push_back(request.latency);
			flags.push_back(request.flags);
			calls.emplace_back("open " + std::to_string(request.index) + " " + std::to_string(request.rate));
			if (failOpen > 0) { --failOpen; throw std::runtime_error("open failed"); }
			return std::make_unique<Stream>(*this);
		}
		void run(std::initializer_list<std::string> lines) {
			settings::Control config{};
			for (auto const& line: lines)
				config.append({reinterpret_cast<std::uint8_t const*>(line.data()), line.size()});
			auto session = devices::start_streams(*this, "Auto", {config.text.data(), config.text.size()}, 2, *this->config);
			EXPECT_EQ(session->is_open(), opened != 0);
			for (auto const& route: session->inputs().routes())
				calls.emplace_back(std::string(route.name) + " " + std::to_string(route.index));
		}
	};
}

TEST(DeviceSetup, enumeratesTheReportBeforeEachSetOfDeviceRules) {
	DeviceSetup host;
	host.run({"dev=Missing out=2", "bad=rule", "out=2"});
	auto preferred = platform::defaults().backend;
	EXPECT_THAT(host.requested, ElementsAre(8, preferred, preferred));
	EXPECT_THAT(host.calls, ElementsAre("list APIs", "enumerate", "enumerate", "enumerate",
		"open 17 48000", "output", "start", "OUT 17", "stop 1", "close 1"));
}

TEST(DeviceSetup, primesOnlyStreamsWithPlaybackChannels) {
	DeviceSetup host;
	host.run({"mics=red", "out=2", "mics=blue out=2"});
	EXPECT_THAT(host.flags, ElementsAre(0u, 8u, 8u));
}

TEST(DeviceSetup, openFailureLeavesChannelsForTheNextRule) {
	DeviceSetup host;
	host.failOpen = 1;
	host.run({"dev=USB out=2 mics=red", "mics=,red,blue out=2 rate=44100"});
	EXPECT_THAT(host.calls, ElementsAre("list APIs", "enumerate", "enumerate", "open 17 48000",
		"enumerate", "open 17 44100", "output", "start", "OUT 17", "red 17", "blue 17", "stop 1", "close 1"));
}

TEST(DeviceSetup, startFailureKeepsAssignmentsAndContinues) {
	DeviceSetup host;
	host.failStart = 1;
	host.failStop = 1;
	host.run({"dev=USB out=2 mics=red", "mics=red,blue,green out=2"});
	EXPECT_THAT(host.calls, ElementsAre("list APIs", "enumerate", "enumerate", "open 17 48000", "output", "start",
		"enumerate", "open 17 48000", "start", "OUT 17", "red 17", "blue 17",
		"stop 1", "stop 2", "close 1", "close 2"));
}

TEST(DeviceSetup, closeFailureStillReleasesEachCallbackBeforeTheNextDevice) {
	DeviceSetup host;
	host.failClose = 1;
	host.run({"dev=USB out=2 mics=red", "mics=blue"});
	EXPECT_EQ(host.failClose, 0);
	EXPECT_THAT(host.lifetime, ElementsAre("close 1", "release 1", "close 2", "release 2"));
}

TEST(DeviceSetup, skipsInvalidMissingAndUnderpoweredDevices) {
	DeviceSetup host;
	host.run({"unknown=value", "dev=Missing out=2", "dev=USB in=1 out=4", "out=2"});
	EXPECT_THAT(host.calls, ElementsAre("list APIs", "enumerate", "enumerate", "enumerate", "enumerate",
		"open 17 48000", "output", "start", "OUT 17", "stop 1", "close 1"));
}

TEST(DeviceSetup, discoveryFallsBackOnlyForMissingApisAndPreservesNativeIds) {
	struct Probe final: devices::Discovery {
		std::unique_ptr<devices::NativeStream> open_stream(devices::StreamSpec const&) const override {
			ADD_FAILURE() << "Discovery must not open streams";
			return {};
		}
		int count = 3;
		mutable std::vector<std::int32_t> requested;
		std::int32_t api_count() const noexcept override { return count; }
		std::int32_t api_index(std::int32_t type) const noexcept override {
			requested.push_back(type);
			if (type == 12) return -9979;
			if (type == 13) return -2;
			return 2;
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		devices::Api describe(std::int32_t index) const override {
			if (index == 0) return {1337, {}, 0, true};
			if (index == 1) return {16, devices::name_bytes("Future"), 0, true};
			if (index != 2) return {};
			return {8, devices::name_bytes("ALSA"), 3, true};
		}
		devices::DeviceInfo device(std::int32_t index, std::int32_t local) const override {
			EXPECT_EQ(index, 2);
			if (local == 0) return {};
			return {10 + local, devices::name_bytes(local == 1 ? "dmix" : "\xef\xbb\xbfStudio"), 2, 4};
		}
	} host;
	auto names = devices::discover_names(host);
	ASSERT_EQ(names.size(), 1u);
	EXPECT_EQ(std::string(names[0]), "ALSA");
	EXPECT_TRUE(host.requested.empty());
	auto newer = devices::resolve_api(host, 16);
	EXPECT_FALSE(newer.missing);
	EXPECT_EQ(newer.index, 1);
	EXPECT_TRUE(devices::resolve_api(host, 1337).missing);
	EXPECT_TRUE(devices::resolve_api(host, -1).missing);
	EXPECT_TRUE(host.requested.empty());
	host.requested.clear();
	auto rows = devices::detect(host, 77);
	ASSERT_EQ(rows.size(), 1u);
	EXPECT_EQ(rows[0].id, 2);
	EXPECT_EQ(rows[0].index, 12);
	EXPECT_EQ(std::string(rows[0].name), "Studio");
	ASSERT_EQ(host.requested.size(), 1u);
	auto preferred = host.requested.back();
	EXPECT_NE(preferred, 77);
	host.requested.clear();
	devices::detect(host, 1337);
	EXPECT_THAT(host.requested, ElementsAre(preferred));
	host.requested.clear();
	EXPECT_TRUE(devices::resolve_api(host, 12).missing);
	EXPECT_FALSE(devices::resolve_api(host, 13).missing);
	EXPECT_THAT(host.requested, ElementsAre(12, 13));
	host.requested.clear();
	EXPECT_TRUE(devices::detect(host, 13).empty());
	EXPECT_THAT(host.requested, ElementsAre(13));
	auto report = std::string(devices::discover_report(host));
	EXPECT_NE(report.find("#2: ALSA (3 devices)"), std::string::npos);
	EXPECT_NE(report.find("#2: Studio"), std::string::npos);
	host.count = 0;
	EXPECT_THROW(devices::discover_names(host), rust::Error);
}

TEST(DeviceSetup, configuresBackendLabelsAndRereadsRoutesBeforeRestart) {
	struct Labels final: settings::Labels {
		DeviceSetup catalog;
		mutable int queries = 0;
		devices::Discovery const& audio_apis() const override {
			++queries;
			return catalog;
		}
		rust::Vec<std::uint8_t> translate(rust::Slice<std::uint8_t const>) const override { return {}; }
		rust::String extended_count(rust::Str, std::size_t) const override { return {}; }
	} labels;
	DeviceSetup host;
	auto& registry = host.config;
	auto& backend = registry->setup_item("audio/backend");
	backend = settings::blank_item("uint");
	backend.name = "audio/backend";
	backend.value.labels.emplace_back("Auto");
	backend.value.current.count = 8;
	auto& rules = registry->setup_item("audio/devices");
	rules = settings::blank_item("string_list");
	std::string line = "dev=USB out=2";
	rules.value.append({reinterpret_cast<std::uint8_t const*>(line.data()), line.size()});
	auto session = devices::open_audio(host, labels, *registry);
	EXPECT_THAT(labels.catalog.requested, ElementsAre(8, 8));
	EXPECT_EQ(std::string(backend.previous), "ALSA");
	EXPECT_EQ(backend.value.current.count, 1u);
	ASSERT_TRUE(session->is_open());
	backend.value.current.count = 0;
	rules.kind = "string";
	EXPECT_THROW(session->restart_audio(host, labels, *registry), rust::Error);
	EXPECT_TRUE(session->is_open());
	rules.kind = "string_list";
	rules.value.text.clear();
	session->restart_audio(host, labels, *registry);
	EXPECT_FALSE(session->is_open());
	EXPECT_EQ(labels.queries, 4);
	EXPECT_THAT(labels.catalog.requested, ElementsAre(8, 8));
}

TEST(DeviceSetup, restartReleasesOldDevicesBeforeEnumerationAndResetsPlayback) {
	DeviceSetup host;
	settings::Control config{};
	std::string rule = "dev=USB out=2 mics=red";
	config.append({reinterpret_cast<std::uint8_t const*>(rule.data()), rule.size()});
	rust::Slice<settings::Field const> rules(config.text.data(), config.text.size());
	auto session = devices::start_streams(host, "Auto", rules, 2, *host.config);
	session->toggle_pause();
	ASSERT_TRUE(session->output().paused());
	host.config->setup_item("audio/latency").value.current.decimal = 0.125f;
	session->restart_streams(host, "Auto", rules, 2, *host.config);
	EXPECT_THAT(host.latencies, ElementsAre(0.025f, 0.125f));
	EXPECT_FALSE(session->output().paused());
	EXPECT_EQ(session->inputs().count(), 1u);
	EXPECT_THAT(host.calls, ElementsAre("list APIs", "enumerate", "enumerate", "open 17 48000", "output", "start",
		"stop 1", "close 1", "list APIs", "enumerate", "enumerate", "open 17 48000", "output", "start"));
}
