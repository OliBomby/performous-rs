#include "common.hh"
#include "performous-core/src/logging.rs.h"
#include "game/ffmpeg.hh"
#include "game/assets.hh"

#include "performous-core/src/devices.rs.h"
#include "performous-core/src/playback.rs.h"
#include "performous-core/src/browser.rs.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <aubio/aubio.h>
#include "performous-core/src/settings.rs.h"
#include <future>
#include <mutex>
#include <stdexcept>
#include <thread>

using namespace std::chrono_literals;

namespace {
	constexpr int again = -3, end = -7;

	// One complete snapshot delivered by a single simulated audio packet.
	constexpr unsigned clickFrames = 12 * 48000;
	std::int16_t click(unsigned frame) {
		return frame % 24000 < 1200 ? static_cast<std::int16_t>(19000 * std::sin(frame * 0.1)) : 0;
	}

	struct Trace {
		std::promise<void> ready;
		std::promise<void> done;
		std::string calls, startup;
		std::vector<playback::AudioOption> options;
		playback::AudioOption rejected = playback::AudioOption::OutputRate;
		std::vector<std::string> errors;
		std::vector<unsigned> scalerStarts;
		std::thread::id created, opened, destroyed, resamplerReleased;
		std::int64_t timestamp = -1;
		bool generatePts = false;
		bool interrupted = false;
		std::shared_ptr<std::atomic<int>> stopping;
		int rate = 0;
	};

	enum class Scenario { LateInput, LateDiscovery, LateParameters, BlockedDiscovery, BlockedRead, Clicks, Scale, Reject, Retry, Busy, ChangeTwice, ConfigError, InitError, Capacity, InvalidAudio, Seek, SeekError, Corrupt, Full, OtherStream, InputError, DiscoveryError, ProbeError, ParameterError, ActivationError, OpenError, OptionsError, InitialError, NoResampler };

	// Only the desktop test executable links this factory. Hand a trace to
	// the next simulated decoder without sharing a native decoder instance.
	std::atomic<unsigned> fileOpens{0};
	std::mutex fixtureMutex;
	std::shared_ptr<Trace> nextTrace;
	Scenario nextScenario;
	std::shared_ptr<Trace> prepare(Scenario scenario) {
		std::lock_guard lock(fixtureMutex);
		nextScenario = scenario;
		return nextTrace = std::make_shared<Trace>();
	}

	// Follow the same ownership contract as the native FFmpeg adapter. The
	// test inspects the trace only after the Rust worker has been joined.
	class TestCodec final: public playback::Codec {
	  public:
		TestCodec(std::shared_ptr<Trace> trace, Scenario scenario, playback::DecoderStop const& stop):
			m_trace(std::move(trace)), m_scenario(scenario), m_stop(stop) {
			m_trace->created = std::this_thread::get_id();
		}
		~TestCodec() override { m_trace->destroyed = std::this_thread::get_id(); }
		std::int32_t open_input() override {
			m_trace->startup += 'i';
			m_trace->opened = std::this_thread::get_id();
			if (m_scenario == Scenario::LateInput) waitForStop();
			if (m_scenario == Scenario::OpenError) throw std::runtime_error("audio open failed");
			return m_scenario == Scenario::InputError ? -15 : 0;
		}
		std::int32_t discover_streams() override {
			m_trace->startup += 'd';
			if (m_scenario == Scenario::LateDiscovery) waitForStop();
			if (m_scenario == Scenario::BlockedDiscovery) return waitForStop();
			return m_scenario == Scenario::DiscoveryError ? -16 : 1;
		}
		playback::StreamInfo probe(bool video) override {
			m_trace->startup += 'p';
			playback::Track track{3, end, again, -8};
			if (m_scenario == Scenario::ProbeError) track.index = -17;
			if (!video) return {"mpegts", false, track};
			m_trace->calls += 'o';
			return {m_scenario == Scenario::Reject || m_scenario == Scenario::Scale ? "avi" : "mpegts", true, track};
		}
		std::int32_t copy_parameters() override {
			if (m_scenario == Scenario::LateParameters) waitForStop();
			return m_scenario == Scenario::ParameterError ? -19 : 0;
		}
		playback::GainTags gain_tags() const override { return {}; }
		std::int32_t activate(bool generatePts) override {
			m_trace->generatePts = generatePts;
			return m_scenario == Scenario::ActivationError ? -18 : 0;
		}
		std::unique_ptr<playback::Resampler> resampler(int rate) override {
			struct Monitor final: playback::Resampler {
				explicit Monitor(std::shared_ptr<Trace> trace): events(std::move(trace)) {}
				~Monitor() override {
					EXPECT_EQ(events->destroyed, std::thread::id{});
					events->resamplerReleased = std::this_thread::get_id();
				}
				std::shared_ptr<Trace> events;
			};
			m_trace->rate = rate;
			if (m_scenario == Scenario::NoResampler) return {};
			return std::make_unique<Monitor>(m_trace);
		}
		std::int64_t duration_micros() const noexcept override { return 2'000'000; }
		std::int32_t seek_backward(std::int64_t timestamp) override {
			m_trace->calls += 's';
			m_trace->timestamp = timestamp;
			return m_scenario == Scenario::SeekError ? -9 : 0;
		}
		void flush() override {
			EXPECT_EQ(m_trace->rate, 0);
			m_trace->calls += 'f';
		}
		playback::EncodedPacket read_packet() override {
			++m_packets;
			m_submissions = 0;
			switch (m_scenario) {
				case Scenario::LateInput:
				case Scenario::LateDiscovery:
				case Scenario::LateParameters:
				case Scenario::BlockedDiscovery: throw std::logic_error("Read after interrupted discovery");
				case Scenario::BlockedRead: return {0, waitForStop(), false};
				case Scenario::Clicks:
					if (m_packets == 1) return {0, 3, true};
					break;
				case Scenario::Scale:
					m_frames = 0;
					// Leave a final frame behind the good one for the EOF fade.
					if (m_packets <= 4) return {25 * m_packets, 3, true};
					break;
				case Scenario::Reject:
					if (m_packets > 2) return {0, end, false};
					return {m_packets == 1 ? 0 : 50, 3, true};
				case Scenario::InputError:
				case Scenario::DiscoveryError:
				case Scenario::ProbeError:
				case Scenario::ParameterError:
				case Scenario::ActivationError:
				case Scenario::OptionsError:
				case Scenario::InitialError:
				case Scenario::OpenError: throw std::logic_error("Read after failed open");
				case Scenario::OtherStream:
					if (m_packets == 1) m_trace->ready.set_value();
					return {0, 0, true};
				case Scenario::Corrupt:
					throw std::runtime_error("bad packet");
				case Scenario::SeekError:
				case Scenario::Seek:
					if (m_packets == 1) {
						m_trace->ready.set_value();
						return {0, end, false};
					}
					if (m_packets == 2) return {0, 3, false};
					if (m_packets == 3) return {0, 3, true};
					break;
				case Scenario::Capacity:
				case Scenario::InvalidAudio:
				case Scenario::ConfigError:
				case Scenario::InitError:
				case Scenario::ChangeTwice:
					if (m_packets <= (m_scenario == Scenario::Capacity || m_scenario == Scenario::InvalidAudio ? 3u : 2u)) {
						m_frames = 0;
						return {0, 3, true};
					}
					break;
				case Scenario::Busy:
				case Scenario::Retry:
					if (m_packets == 1) return {0, 3, true};
					break;
				case Scenario::Full: return {0, 3, true};
			}
			m_trace->done.set_value();
			return {0, end, false};
		}
		playback::ErrorDetails error_details(std::int32_t) const noexcept override {
			return {{}, {'r', 'e', 'j', 'e', 'c', 't', 'e', 'd'}};
		}
		std::int32_t send_packet(bool drain) override {
			bool retry = ++m_submissions > 1;
			if (m_scenario == Scenario::Reject) {
				if (m_packets == 1) throw std::runtime_error("invalid packet");
				return 0;
			}
			if (drain) return end;
			m_trace->calls += retry ? 'r' : 'p';
			if (m_scenario == Scenario::Busy || (m_scenario == Scenario::Retry && !retry)) return again;
			return 0;
		}
		std::int32_t set_audio_option(playback::Resampler&, playback::AudioOption option) override {
			m_trace->options.push_back(option);
			if (m_scenario == Scenario::OptionsError && option == m_trace->rejected) {
				m_trace->calls += 'O';
				return -8;
			}
			return 0;
		}
		std::int32_t configure_audio(playback::Resampler&) override {
			m_trace->calls += 'R';
			return m_scenario == Scenario::ConfigError ? -8 : 0;
		}
		std::int32_t init_audio(playback::Resampler&) override {
			if (!m_initialized) {
				EXPECT_NE(m_scenario, Scenario::OptionsError);
				m_initialized = true;
				if (m_scenario == Scenario::InitialError) {
					m_trace->calls += 'I';
					return -8;
				}
				return 0;
			}
			m_trace->calls += 'I';
			if (m_scenario == Scenario::InitError) return -8;
			m_reconfigured = true;
			return 0;
		}
		std::int32_t audio_capacity(playback::Resampler&) override {
			// A second crossing is only needed after a format change.
			EXPECT_TRUE(m_reconfigured);
			m_trace->calls += 'c';
			return 3;
		}
		std::int32_t convert_audio(playback::Resampler&, rust::Slice<std::int16_t> stereo) override {
			if (m_scenario == Scenario::Clicks) {
				if (stereo.size() != 2 * clickFrames) throw std::logic_error("Wrong click buffer size");
				for (unsigned i = 0; i < clickFrames; ++i) stereo[2*i] = stereo[2*i+1] = click(i);
				return clickFrames;
			}
			auto retry = m_reconfigured;
			if (stereo.size() != (retry ? 6u : 4u)) throw std::logic_error("Wrong output buffer size");
			m_reconfigured = false;
			if ((m_frames == 3 && !retry) || (m_packets == 1 &&
			    (m_scenario == Scenario::ChangeTwice || m_scenario == Scenario::ConfigError || m_scenario == Scenario::InitError)))
				return -8;
			stereo[0] = retry ? 32767 : -32767;
			stereo[1] = 0;
			stereo[2] = stereo[3] = 32767; // An unused tail must not reach the ring.
			return 1;
		}
		playback::DecodedFrame receive_audio(playback::Resampler&) override {
			m_trace->calls += 'a';
			if (++m_frames % 2 == 0) return {0, 0, 1, 48000, 0, 0, 1, again};
			playback::DecodedFrame frame{0, 0, 1, 48000, 0, 0, 1, 0};
			frame.capacity = m_scenario == Scenario::Clicks ? clickFrames : 2;
			// A capacity failure may use the same code as a format change.
			if (m_scenario == Scenario::Capacity && m_packets <= 2)
				frame.capacity = m_packets == 1 ? -8 : 0;
			if (m_scenario == Scenario::InvalidAudio && m_packets <= 2)
				frame.audio = m_packets == 1 ? playback::AudioStatus::Invalid : playback::AudioStatus::MissingPlane;
			return frame;
		}
		playback::DecodedFrame receive_video() override {
			m_trace->calls += 'v';
			if (m_scenario == Scenario::Scale && !m_frames++) {
				playback::DecodedFrame frame{INT64_MIN, 0, 1, 25, m_packets == 4 ? 2 : 1, 2, 0, 0};
				frame.pixel_format = m_packets >= 3 ? 1 : 0;
				return frame;
			}
			if (m_scenario == Scenario::Reject && m_packets > 2) {
				if (!m_frames++) return {INT64_MIN, 0, 1, 25, 1, 1, 0, 0};
				m_trace->done.set_value();
				return {0, 0, 0, 0, 0, 0, 0, end};
			}
			if (m_scenario != Scenario::Full) return {0, 0, 0, 0, 0, 0, 0, again};
			if (++m_frames == 21) m_trace->ready.set_value();
			return {0, 0, 1, 1, 1, 1, 0, 0};
		}
		std::unique_ptr<playback::VideoScaler> video_scaler() const override {
			m_trace->scalerStarts.push_back(m_packets);
			return std::make_unique<playback::VideoScaler>();
		}
		std::int32_t convert_video(playback::VideoScaler&, rust::Slice<std::uint8_t> pixels, std::uint32_t stride) override {
			if (m_scenario != Scenario::Scale) return 1;
			EXPECT_EQ(stride, 48u);
			pixels[0] = static_cast<std::uint8_t>(m_packets);
			if (m_packets == 1) return -9;
			if (m_packets == 2) return 1;
			return 2;
		}
		bool capture_diagnostic(logging::Level level, rust::Slice<std::uint8_t const> message) const override {
			EXPECT_EQ(level, logging::Level::Error);
			m_trace->errors.emplace_back(message.begin(), message.end());
			if (m_scenario == Scenario::SeekError || m_trace->errors.size() == 4) m_trace->done.set_value();
			return true;
		}
	  private:
		int waitForStop() {
			m_trace->ready.set_value();
			auto deadline = std::chrono::steady_clock::now() + 2s;
			while (std::chrono::steady_clock::now() < deadline) {
				if (m_stop.stopped()) {
					if (auto group = m_trace->stopping) {
						++*group;
						while (*group < 2 && std::chrono::steady_clock::now() < deadline)
							std::this_thread::sleep_for(1ms);
						if (*group < 2) return -9;
					}
					m_trace->interrupted = true;
					break;
				}
				std::this_thread::sleep_for(1ms);
			}
			return -9;
		}

		std::shared_ptr<Trace> m_trace;
		Scenario m_scenario;
		playback::DecoderStop const& m_stop;
		unsigned m_packets = 0;
		unsigned m_submissions = 0;
		bool m_initialized = false;
		bool m_reconfigured = false;
		unsigned m_frames = 0;
	};
}

std::unique_ptr<playback::Codec> playback::make_codec(rust::Slice<std::uint8_t const> filename, playback::DecoderStop const& stop) {
	if (filename.empty() || filename[filename.size() - 1] != 0)
		throw std::logic_error("Expected a terminated media path");
	if (filename.size() > 1) {
		++fileOpens;
		return std::make_unique<FFmpeg>(filename, stop);
	}
	std::lock_guard lock(fixtureMutex);
	if (!nextTrace) throw std::logic_error("No test decoder prepared");
	return std::make_unique<TestCodec>(std::move(nextTrace), nextScenario, stop);
}

TEST(DecoderReader, missingTrackRetainsTheNativeOpenDiagnostic) {
	try {
		auto reader = playback::audio_reader(assets::bytes("missing-performous-test-track.ogg"), 256, 48000);
		FAIL() << "Expected an immediate open error";
	} catch (rust::Error const& error) {
		std::string message(error.what());
		EXPECT_THAT(message, ::testing::StartsWith("Error processing file=missing-performous-test-track.ogg, error="));
		EXPECT_THAT(message, ::testing::HasSubstr("), in function="));
		EXPECT_THAT(message, ::testing::HasSubstr("FFmpeg::FFmpeg("));
		EXPECT_THAT(message, ::testing::EndsWith(")."));
	}
}

TEST(DecoderReader, startupFailureJoinsWorkerAndPreservesOpenError) {
	auto trace = prepare(Scenario::OpenError);
	try {
		auto reader = playback::audio_reader({}, 256, 48000);
		FAIL() << "Expected an immediate open error";
	} catch (rust::Error const& error) {
		EXPECT_STREQ(error.what(), "audio open failed");
	}
	EXPECT_NE(trace->created, std::this_thread::get_id());
	EXPECT_EQ(trace->created, trace->opened);
	EXPECT_EQ(trace->created, trace->destroyed);
	EXPECT_TRUE(trace->calls.empty());
}

TEST(DecoderReader, inputFailureStopsAtTheFirstFailedOperation) {
	struct Case { Scenario scenario; char const* steps; int error; };
	for (auto [scenario, steps, code] : {
		Case{Scenario::InputError, "i", -15},
		Case{Scenario::DiscoveryError, "id", -16},
		Case{Scenario::ProbeError, "idp", -17},
		Case{Scenario::ActivationError, "idp", -18},
	}) {
		auto trace = prepare(scenario);
		try {
			auto reader = playback::audio_reader({}, 256, 48000);
			FAIL() << "Audio started without a usable codec";
		} catch (rust::Error const& error) {
			EXPECT_THAT(error.what(), ::testing::StartsWith(
				"Error processing file=<blank>, error=" + std::to_string(code) + "(rejected), in function="));
			EXPECT_THAT(error.what(), ::testing::HasSubstr("FFmpeg::FFmpeg("));
		}
		EXPECT_EQ(trace->startup, steps);
		EXPECT_EQ(trace->generatePts, scenario == Scenario::ActivationError);
		EXPECT_EQ(trace->rate, 0);
		EXPECT_EQ(trace->created, trace->destroyed);
		EXPECT_TRUE(trace->calls.empty());
	}
}

TEST(DecoderReader, invalidParametersStopBeforeOpeningTheDecoder) {
	auto trace = prepare(Scenario::ParameterError);
	try {
		auto reader = playback::audio_reader({}, 256, 48000);
		FAIL() << "Audio started with rejected stream parameters";
	} catch (rust::Error const& error) {
		EXPECT_STREQ(error.what(), "Error processing file=<blank>, error=-19(rejected), in function=avcodec_parameters_to_context.");
	}
	EXPECT_FALSE(trace->generatePts);
	EXPECT_EQ(trace->rate, 0);
	EXPECT_EQ(trace->created, trace->destroyed);
	EXPECT_TRUE(trace->calls.empty());
}

TEST(DecoderReader, durationProbeSkipsTheResamplerAndWorker) {
	auto trace = prepare(Scenario::NoResampler);
	auto chart = library::empty_chart(0);
	EXPECT_DOUBLE_EQ(chart.duration_seconds(), 2.);
	EXPECT_EQ(trace->created, std::this_thread::get_id());
	EXPECT_EQ(trace->destroyed, trace->created);
	EXPECT_EQ(trace->rate, 0);
	EXPECT_EQ(trace->resamplerReleased, std::thread::id{});
	EXPECT_TRUE(trace->calls.empty());
}

TEST(DecoderReader, failedResamplerStopsBeforeTheFirstPacket) {
	auto trace = prepare(Scenario::NoResampler);
	try {
		auto reader = playback::audio_reader({}, 256, 44100);
		FAIL() << "Audio started without a converter";
	} catch (rust::Error const& error) {
		EXPECT_STREQ(error.what(), "Cannot create resampling context");
	}
	EXPECT_EQ(trace->rate, 44100);
	EXPECT_EQ(trace->destroyed, trace->created);
	EXPECT_TRUE(trace->calls.empty());
}

TEST(DecoderReader, failedInitialConversionSetupDropsTheConverterOnItsWorker) {
	using playback::AudioOption;
	constexpr std::array options{AudioOption::InputLayout, AudioOption::OutputLayout, AudioOption::InputRate,
	                             AudioOption::OutputRate, AudioOption::InputFormat, AudioOption::OutputFormat};
	for (std::size_t fail = 0; fail <= options.size(); ++fail) {
		bool rejectOption = fail < options.size();
		auto trace = prepare(rejectOption ? Scenario::OptionsError : Scenario::InitialError);
		if (rejectOption) trace->rejected = options[fail];
		try {
			auto reader = playback::audio_reader({}, 256, 44100);
			FAIL() << "Audio started without initializing the converter";
		} catch (rust::Error const& error) {
			EXPECT_THAT(error.what(), ::testing::HasSubstr("AudioFFmpeg::AudioFFmpeg("));
		}
		EXPECT_EQ(trace->rate, 44100);
		EXPECT_EQ(trace->resamplerReleased, trace->created);
		EXPECT_EQ(trace->destroyed, trace->created);
		EXPECT_EQ(trace->calls, rejectOption ? "O" : "I");
		EXPECT_THAT(trace->options, ::testing::ElementsAreArray(options.data(), rejectOption ? fail + 1 : fail));
	}
}

TEST(DecoderReader, drainsFramesThenRetriesTheSamePacket) {
	auto trace = prepare(Scenario::Retry);
	{
		auto reader = playback::audio_reader({}, 256, 48000);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		float preview[3]{};
		reader->samples().preview({preview, 3}, 1.f);
		EXPECT_EQ(preview[0], -0.5f);
		EXPECT_EQ(preview[1], 0.5f);
		EXPECT_EQ(preview[2], 0.f);
	}
	EXPECT_EQ(trace->created, trace->opened);
	EXPECT_EQ(trace->created, trace->destroyed);
	// Decode and convert before retrying the packet, then reconfigure once.
	EXPECT_TRUE(trace->generatePts);
	EXPECT_EQ(trace->rate, 48000);
	EXPECT_EQ(trace->resamplerReleased, trace->created);
	EXPECT_EQ(trace->calls, "paaraRIca");
	EXPECT_TRUE(trace->errors.empty());
	EXPECT_NE(trace->destroyed, std::thread::id{});
	EXPECT_NE(trace->destroyed, std::this_thread::get_id());
}

TEST(DecoderReader, repeatedFormatChangeSkipsOnlyTheRejectedFrame) {
	auto trace = prepare(Scenario::ChangeTwice);
	{
		auto reader = playback::audio_reader({}, 256, 48000);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		float sample[1]{};
		reader->samples().preview({sample, 1}, 1.f);
		EXPECT_EQ(sample[0], -0.5f);
	}
	EXPECT_EQ(trace->calls, "paRIcpaa");
	EXPECT_THAT(trace->errors, ElementsAre("Error=Error processing file=<blank>, error=-8(rejected), in function=swr_convert_frame.."));
}

TEST(DecoderReader, resamplerErrorsDiscardOneFrameAndResumeWithTheNextPacket) {
	for (auto scenario: {Scenario::ConfigError, Scenario::InitError}) {
		auto trace = prepare(scenario);
		{
			auto reader = playback::audio_reader({}, 256, 48000);
			ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
			float sample[1]{};
			reader->samples().preview({sample, 1}, 1.f);
			EXPECT_EQ(sample[0], -0.5f);
		}
		bool config = scenario == Scenario::ConfigError;
		EXPECT_EQ(trace->calls, config ? "paRpaa" : "paRIpaa");
		EXPECT_THAT(trace->errors, ElementsAre(config ? "Error=Error processing file=<blank>, error=-8(rejected), in function=swr_config_frame.." : "Error=Error processing file=<blank>, error=-8(rejected), in function=swr_init.."));
	}
}

TEST(DecoderReader, failedCapacityAndEmptyFrameDoNotAdvanceAudioOrReconfigure) {
	auto trace = prepare(Scenario::Capacity);
	{
		auto reader = playback::audio_reader({}, 256, 48000);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		float sample[1]{};
		reader->samples().preview({sample, 1}, 1.f);
		EXPECT_EQ(sample[0], -0.5f);
	}
	EXPECT_EQ(trace->calls, "papaapaa");
	EXPECT_THAT(trace->errors, ElementsAre("Error=Error processing file=<blank>, error=-8(rejected), in function=swr_get_out_samples.."));
}

TEST(DecoderReader, invalidAudioPlanesSkipConversionAndTheNextFrameStillPlays) {
	auto trace = prepare(Scenario::InvalidAudio);
	{
		auto reader = playback::audio_reader({}, 256, 48000);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		float sample[1]{};
		reader->samples().preview({sample, 1}, 1.f);
		EXPECT_EQ(sample[0], -0.5f);
	}
	EXPECT_EQ(trace->calls, "papapaa");
	EXPECT_THAT(trace->errors, ElementsAre("Error=Invalid decoded audio frame.", "Error=Missing decoded audio plane."));
}

TEST(DecoderReader, repeatedBusyPacketReportsOneErrorAndMovesOn) {
	auto trace = prepare(Scenario::Busy);
	{
		auto reader = playback::video_reader({}, 0.);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
	}
	EXPECT_EQ(trace->calls, "opvr");
	EXPECT_THAT(trace->errors, ElementsAre("Error=Error processing file=<blank>, error=-3(rejected), in function=avcodec_send_packet., reading file=<blank>."));
}

TEST(DecoderReader, seeksAfterEofAndSkipsPredictiveTransportPackets) {
	auto trace = prepare(Scenario::Seek);
	{
		auto chart = library::empty_chart(0);
		chart.info.video_gap = 0.25;
		auto reader = playback::chart_video(chart);
		ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		reader->frames().take(7.5);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
	}
	EXPECT_EQ(trace->created, trace->opened);
	EXPECT_EQ(trace->created, trace->destroyed);
	EXPECT_TRUE(trace->generatePts);
	EXPECT_EQ(trace->rate, 0);
	EXPECT_EQ(trace->calls, "osfpv");
	EXPECT_EQ(trace->timestamp, 7750000);
	EXPECT_TRUE(trace->errors.empty());
}

TEST(DecoderReader, failedSeekReportsTheOperationWithoutFlushingVideo) {
	auto trace = prepare(Scenario::SeekError);
	{
		auto reader = playback::video_reader({}, 0.);
		ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		reader->frames().take(7.5);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
	}
	EXPECT_EQ(trace->calls, "os");
	EXPECT_THAT(trace->errors, ElementsAre("Error=Error processing file=<blank>, error=-9(rejected), in function=av_seek_frame., reading file=<blank>."));
}

TEST(DecoderReader, terminatesAfterThreeConsecutiveNativeExceptions) {
	auto trace = prepare(Scenario::Corrupt);
	{
		auto reader = playback::video_reader({}, 0.);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
	}
	EXPECT_THAT(trace->errors, ElementsAre(
		"Error=bad packet, reading file=<blank>.", "Error=bad packet, reading file=<blank>.",
		"Error=bad packet, reading file=<blank>.", "Error=Terminating due to multiple errors., reading file=<blank>."));
}

TEST(DecoderReader, skipsFurtherStartupAfterALateVideoOpen) {
	// FFmpeg may return success when there was enough data in its buffers
	// even though the user switched away during the call.
	struct Case { Scenario scenario; char const* steps; };
	for (auto [scenario, steps] : {
		Case{Scenario::LateInput, "i"},
		Case{Scenario::LateDiscovery, "id"},
		Case{Scenario::LateParameters, "idp"},
	}) {
		auto trace = prepare(scenario);
		{
			auto reader = playback::video_reader({}, 0.);
			ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		}
		EXPECT_TRUE(trace->interrupted);
		EXPECT_EQ(trace->created, trace->destroyed);
		EXPECT_EQ(trace->startup, steps);
		EXPECT_FALSE(trace->generatePts);
		EXPECT_TRUE(trace->errors.empty());
	}
}

TEST(DecoderReader, cancelsVideoDuringDiscoveryAndPacketReads) {
	for (auto scenario: {Scenario::BlockedDiscovery, Scenario::BlockedRead}) {
		auto trace = prepare(scenario);
		{
			auto reader = playback::video_reader({}, 0.);
			ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		}
		EXPECT_TRUE(trace->interrupted);
		EXPECT_EQ(trace->created, trace->destroyed);
		EXPECT_EQ(trace->startup, scenario == Scenario::BlockedDiscovery ? "id" : "idp");
		EXPECT_TRUE(trace->errors.empty());
	}
}

TEST(DecoderReader, cancelsBlockedWriterAndUnrelatedStreams) {
	for (auto scenario: {Scenario::Full, Scenario::OtherStream}) {
		auto trace = prepare(scenario);
		{
			auto reader = playback::video_reader({}, 0.);
			ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		}
		EXPECT_NE(trace->destroyed, std::thread::id{});
	}
}

TEST(DecoderReader, resamplesStereoMonoStereoWithTwoSampleRates) {
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	auto audio = playback::audio_reader(assets::bytes(path), 144000, 48000);
	std::vector<float> pcm(33000);
	// The file contains 11 stereo, 10 mono and 11 stereo AAC frames.
	// Wait for audio past the last measurement window before counting pitches.
	auto crossings = [&](std::size_t start) {
		int count = 0;
		for (auto i = start; i < start + 4800; ++i)
			if (pcm[i] < 0 && pcm[i + 1] >= 0) ++count;
		return count;
	};
	auto deadline = std::chrono::steady_clock::now() + 5s;
	do {
		audio->samples().preview({pcm.data(), pcm.size()}, 1.f);
		if (std::any_of(pcm.begin() + 31000, pcm.end(), [](float s) { return s != 0.f; })) break;
		std::this_thread::sleep_for(1ms);
	} while (std::chrono::steady_clock::now() < deadline);
	EXPECT_NEAR(crossings(3000), 44, 2);
	EXPECT_NEAR(crossings(14000), 22, 2);
	EXPECT_NEAR(crossings(26000), 44, 2);
}

TEST(DecoderReader, replacingPendingMusicJoinsItsDecoderBeforeReturning) {
	auto output = playback::output();
	auto queue = playback::queue();
	auto trace = prepare(Scenario::OtherStream);
	auto pending = playback::music(48000, false, false, 0.1, 0.0);
	pending->attach("guitar", playback::audio_reader({}, 256, 48000));
	queue->enqueue(*output, std::move(pending));
	ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
	EXPECT_EQ(queue->poll(*output, true), playback::Poll::Idle);
	queue->enqueue(*output, playback::music(48000, false, false, 0.0, 0.0));
	EXPECT_NE(trace->destroyed, std::thread::id{});
	EXPECT_EQ(queue->poll(*output, true), playback::Poll::Started);
}

TEST(DecoderReader, cancelsAllStemsBeforeJoiningTheFirst) {
	auto output = playback::output();
	auto queue = playback::queue();
	auto song = playback::music(48000, false, false, 0.1, 0.0);
	auto first = prepare(Scenario::BlockedRead);
	first->stopping = std::make_shared<std::atomic<int>>(0);
	song->attach("guitar", playback::audio_reader({}, 256, 48000));
	auto second = prepare(Scenario::BlockedRead);
	second->stopping = first->stopping;
	song->attach("drums", playback::audio_reader({}, 256, 48000));
	queue->enqueue(*output, std::move(song));
	for (auto trace: {first, second})
		ASSERT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
	queue->enqueue(*output, playback::music(48000, false, false, 0.0, 0.0));
	for (auto trace: {first, second}) {
		EXPECT_TRUE(trace->interrupted);
		EXPECT_EQ(trace->created, trace->destroyed);
		EXPECT_TRUE(trace->errors.empty());
	}
}

TEST(DecoderReader, previewResumesAfterBeatAnalysis) {
	auto output = playback::output();
	auto queue = playback::queue();
	auto song = playback::music(48000, true, false, 0.1, 0.001);
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	song->attach("background", playback::audio_reader(assets::bytes(path), 144000, 48000));
	queue->enqueue(*output, std::move(song));
	auto deadline = std::chrono::steady_clock::now() + 5s;
	auto status = queue->poll(*output, true);
	while (status == playback::Poll::Idle && std::chrono::steady_clock::now() < deadline) {
		std::this_thread::sleep_for(1ms);
		status = queue->poll(*output, true);
	}
	ASSERT_EQ(status, playback::Poll::Preview);
	EXPECT_EQ(queue->preview_pcm().size(), 72000u);
	EXPECT_EQ(queue->poll(*output, true), playback::Poll::Started);
	EXPECT_EQ(queue->poll(*output, true), playback::Poll::Idle);
}

TEST(DecoderReader, duplicateEffectsStillOpenButNeverReplaceTheActiveReader) {
	auto session = devices::idle_session();
	auto original = prepare(Scenario::OtherStream);
	session->load_effect("kick", {});
	ASSERT_EQ(original->ready.get_future().wait_for(5s), std::future_status::ready);
	auto failed = prepare(Scenario::OpenError);
	EXPECT_THROW(session->load_effect("kick", {}), rust::Error);
	EXPECT_EQ(failed->created, failed->destroyed);
	auto duplicate = prepare(Scenario::OtherStream);
	session->load_effect("kick", {});
	EXPECT_NE(duplicate->destroyed, std::thread::id{});
	EXPECT_GT(original.use_count(), 1L);
	session->unload_effect("kick");
	EXPECT_NE(original->destroyed, std::thread::id{});
	auto replacement = prepare(Scenario::OtherStream);
	session->load_effect("kick", {});
	EXPECT_GT(replacement.use_count(), 1L);
	session->unload_effect("kick");
	EXPECT_NE(replacement->destroyed, std::thread::id{});
}

TEST(DecoderReader, unloadingOneEffectJoinsOnlyItsReader) {
	auto output = playback::output();
	auto load = [&](char const* name) {
		auto trace = prepare(Scenario::OtherStream);
		auto reader = playback::audio_reader({}, 256, 48000);
		rust::Vec<rust::String> order;
		order.push_back("kick");
		order.push_back("snare");
		output->load_sample(name, std::move(reader), std::move(order));
		EXPECT_EQ(trace->ready.get_future().wait_for(5s), std::future_status::ready);
		return trace;
	};
	auto kick = load("kick");
	auto snare = load("snare");
	output->remove_sample("kick");
	EXPECT_NE(kick->destroyed, std::thread::id{});
	EXPECT_GT(snare.use_count(), 1L);
	output->remove_sample("kick");
	output->remove_sample("snare");
	EXPECT_NE(snare->destroyed, std::thread::id{});
}

TEST(DecoderReader, presentsEveryUntimedAviPictureIncludingDelayedFramesAfterRewind) {
	auto path = (fs::path(REPLAY_DIR) / "reordered.avi").u8string();
	auto chart = library::empty_chart(0);
	for (auto byte: assets::bytes(path)) chart.video.bytes.push_back(byte);
	auto reader = playback::chart_video(chart);
	auto& frames = reader->frames();
	for (int pass = 0; pass < 2; ++pass) {
		ASSERT_TRUE(frames.take(-1.).pixels.empty());
		auto deadline = std::chrono::steady_clock::now() + 5s;
		for (int i = 0; i < 25; ++i) {
			auto time = (i + 0.5) / 25.;
			auto picture = frames.take(time);
			while (picture.pixels.empty() && std::chrono::steady_clock::now() < deadline) {
				std::this_thread::sleep_for(1ms);
				picture = frames.take(time);
			}
			ASSERT_FALSE(picture.pixels.empty()) << "pass " << pass << " frame " << i;
			ASSERT_NEAR(picture.timestamp, i / 25., 1e-9);
		}
	}
}

TEST(DecoderReader, failedAndShortConversionsConsumeTheirOwnAviTimestamps) {
	auto trace = prepare(Scenario::Scale);
	{
		auto reader = playback::video_reader({}, 0.);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		EXPECT_TRUE(reader->frames().take(1.).pixels.empty());
		EXPECT_TRUE(reader->frames().take(2.).pixels.empty());
		auto picture = reader->frames().take(3.);
		ASSERT_FALSE(picture.pixels.empty());
		EXPECT_EQ(picture.pixels[0], 3);
		EXPECT_DOUBLE_EQ(picture.timestamp, 3.);
	}
	// The first two pictures share the input format even when conversion
	// fails. The third changes pixel format and the fourth changes width.
	EXPECT_THAT(trace->scalerStarts, ElementsAre(1u, 3u, 4u));
	EXPECT_THAT(trace->errors, ElementsAre(
		"Error=Error processing file=<blank>, error=-9(rejected), in function=sws_scale., reading file=<blank>.",
		"Error=Incomplete video frame, reading file=<blank>."));
}

TEST(DecoderReader, rejectedAviPacketDoesNotShiftDelayedPictures) {
	auto trace = prepare(Scenario::Reject);
	{
		auto reader = playback::video_reader({}, 0.);
		ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
		auto picture = reader->frames().take(2.);
		ASSERT_FALSE(picture.pixels.empty());
		EXPECT_DOUBLE_EQ(picture.timestamp, 2.);
	}
	EXPECT_FALSE(trace->generatePts);
	EXPECT_EQ(trace->rate, 0);
	EXPECT_THAT(trace->errors, ElementsAre("Error=invalid packet, reading file=<blank>."));
}

TEST(DecoderReader, backgroundPreviewPublishesTheOriginalAubioBeatsOnce) {
	auto output = playback::output();
	auto timeline = playback::preview_beats(0.001, true);
	auto song = playback::music(48000, true, false, 0.1, 0.001);
	auto trace = prepare(Scenario::Clicks);
	song->attach("background", playback::audio_reader({}, 2 * clickFrames, 48000));
	ASSERT_EQ(trace->done.get_future().wait_for(5s), std::future_status::ready);
	song->analyze_preview(*timeline, 48000);
	output->play_music(std::move(song));
	auto volume = settings::music_volume(true);
	settings::publish("audio/preview_volume", 100.);
	float block[512]{};
	for (unsigned i = 0; i < 3; ++i) {
		output->render_block({block, 512}, 48000);
	}
	settings::publish("audio/preview_volume", volume);
	auto deadline = std::chrono::steady_clock::now() + 5s;
	auto beats = timeline->take_beats();
	while (beats.empty() && std::chrono::steady_clock::now() < deadline) {
		std::this_thread::sleep_for(1ms);
		beats = timeline->take_beats();
	}
	ASSERT_FALSE(beats.empty());
	// Compare with the original fixed-hop loop on the same aubio version.
	auto tempo = std::unique_ptr<aubio_tempo_t, decltype(&del_aubio_tempo)>(
		new_aubio_tempo("default", 1536, 768, 48000), &del_aubio_tempo);
	ASSERT_TRUE(tempo);
	float samples[768], value{};
	fvec_t input{768, samples}, detected{1, &value};
	std::size_t count = 0;
	for (unsigned i = 0; i + 768 <= clickFrames; i += 768) {
		for (unsigned j = 0; j < 768; ++j) samples[j] = click(i+j) / 32767.f;
		aubio_tempo_do(tempo.get(), &input, &detected);
		if (value == 0.f) continue;
		ASSERT_LT(count, beats.size());
		EXPECT_EQ(beats[count++], aubio_tempo_get_last_s(tempo.get()) + 0.001);
	}
	EXPECT_EQ(count, beats.size());
	EXPECT_TRUE(timeline->take_beats().empty());
}

TEST(DecoderReader, stemLoaderKeepsEmptyMusicAndOpensRealTracks) {
	auto output = playback::output();
	library::Music files{};
	files.set_track("preview", {});
	output->play_music(playback::read_music(files, 48000, false, false, 0., 0.));
	float pcm[1024]{};
	output->render_block({pcm, 1024}, 48000);
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	files.set_track("background", assets::bytes(path));
	auto song = playback::read_music(files, 48000, false, false, 0., 0.);
	output->play_music(std::move(song));
	auto deadline = std::chrono::steady_clock::now() + 5s;
	do {
		output->render_block({pcm, 1024}, 48000);
		if (output->duration() > 0) break;
		std::this_thread::sleep_for(1ms);
	} while (std::chrono::steady_clock::now() < deadline);
	EXPECT_GT(output->duration(), 0.);
}

TEST(DecoderReader, browserRestartsAndStopsRealPreviewAudio) {
	auto picker = browser::screen();
	auto output = playback::output();
	auto chart = library::empty_chart(0);
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	chart.music.set_track("background", assets::bytes(path));
	chart.timeline.preview = 0.001;
	float block[512]{};
	for (auto action: {browser::Preview::Keep, browser::Preview::Restart}) {
		ASSERT_TRUE(picker->select_preview(action, chart.music));
		picker->play_preview(chart, *output, false);
		auto deadline = std::chrono::steady_clock::now() + 5s;
		do {
			output->render_block({block, 512}, 48000);
			picker->collect_beats(chart);
			if (output->duration() > 0) break;
			std::this_thread::sleep_for(1ms);
		} while (std::chrono::steady_clock::now() < deadline);
		EXPECT_GT(output->duration(), 0.);
		EXPECT_FALSE(picker->select_preview(browser::Preview::Keep, chart.music));
	}
	picker->stop_preview();
	EXPECT_TRUE(picker->playing().stems.empty());
}

TEST(DecoderReader, previewUsesTheOriginalContainerLengthWithoutOpeningTwice) {
	auto chart = library::empty_chart(0);
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	chart.music.set_track("background", assets::bytes(path));
	auto probed = chart.duration_seconds();
	ASSERT_GT(probed, 0.);
	chart.set_cached_duration(0.);
	auto picker = browser::screen();
	ASSERT_TRUE(picker->select_preview(browser::Preview::Keep, chart.music));
	auto before = fileOpens.load();
	auto output = playback::output();
	picker->play_preview(chart, *output, false);
	EXPECT_EQ(fileOpens.load(), before + 1);
	EXPECT_EQ(chart.cached_duration(), probed);
	EXPECT_EQ(chart.timeline.preview, probed < 50. ? 5. : 30.);
}

TEST(DecoderReader, explicitPreviewLeavesDurationUnset) {
	auto chart = library::empty_chart(0);
	chart.timeline.preview = 0.;
	auto path = (fs::path(REPLAY_DIR) / "channel-change.aac").u8string();
	chart.music.set_track("background", assets::bytes(path));
	auto picker = browser::screen();
	ASSERT_TRUE(picker->select_preview(browser::Preview::Keep, chart.music));
	auto output = playback::output();
	picker->play_preview(chart, *output, false);
	EXPECT_EQ(chart.cached_duration(), 0.);
	EXPECT_EQ(chart.timeline.preview, 0.);
}
