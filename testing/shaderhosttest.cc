#include "game/assets.hh"
#include "performous-core/src/shader.rs.h"
#include <gtest/gtest.h>
#include <memory>
#include <vector>

namespace {
	assets::Installation const& resources() {
		static auto paths = [] {
			assets::SystemPaths root{};
			auto base = fs::absolute(fs::path(REPLAY_DIR) / "../..").lexically_normal();
			for (auto b: base.u8string()) root.base.bytes.push_back(static_cast<std::uint8_t>(b));
			for (auto b: (base / "data").u8string()) root.share.bytes.push_back(static_cast<std::uint8_t>(b));
			return assets::open_installation(std::move(root));
		}();
		return *paths;
	}

	struct Calls {
		std::vector<unsigned> logs;
		std::vector<std::size_t> attributes;
		std::vector<unsigned> deleted;
		unsigned created = 0, released = 0, alignments = 0;
		bool compile = true;
		bool link = true;
		bool omitStereo = false;
		std::vector<unsigned> ranges;
		unsigned stage = 0, program = 100, queries = 0;
		std::vector<unsigned> attached, detached, stages, programs, bindings;
	};

	struct TestDriver final: shaders::Driver {
		Calls& calls;
		explicit TestDriver(Calls& state): calls(state) {}
		unsigned error() const noexcept override { return 0; }
		unsigned new_stage(unsigned) const noexcept override { return ++calls.stage; }
		void upload(unsigned, rust::Slice<std::uint8_t const> bytes) const override {
			ASSERT_GT(bytes.size(), 18u);
			EXPECT_EQ(bytes[bytes.size() - 1], 0);
			std::string code(bytes.begin(), bytes.end() - 1);
			EXPECT_EQ(code.find("#version 330 core"), 0u);
			EXPECT_EQ(code.find('\0'), std::string::npos);
		}
		void compile(unsigned) const noexcept override {}
		bool compiled(unsigned) const noexcept override { return calls.compile; }
		unsigned new_program() const noexcept override { return ++calls.program; }
		void attach(unsigned, unsigned stage) const noexcept override { calls.attached.push_back(stage); }
		void link(unsigned) const noexcept override {}
		void detach(unsigned, unsigned stage) const noexcept override { calls.detached.push_back(stage); }
		bool linked(unsigned) const noexcept override { return calls.link; }
		int info_size(unsigned id, bool stage) const noexcept override {
			EXPECT_EQ(id < 100, stage);
			return stage ? (calls.compile ? 0 : -1) : 11;
		}
		int read_info(unsigned id, bool stage, rust::Slice<std::uint8_t> bytes) const noexcept override {
			calls.logs.push_back(id);
			EXPECT_FALSE(stage);
			EXPECT_EQ(bytes.size(), 11u);
			for (auto value : bytes) EXPECT_EQ(value, 0);
			unsigned at = 0;
			for (char ch : std::string("Vertex")) bytes.at(at++) = ch;
			return 6;
		}
		unsigned uniform_alignment() const noexcept override {
			++calls.alignments;
			return 256;
		}
		unsigned new_array() const noexcept override { ++calls.created; return 31; }
		void bind_array(unsigned id) const noexcept override { array = id; }
		unsigned new_buffer() const noexcept override {
			EXPECT_EQ(array, 31u);
			return nextBuffer++;
		}
		void reserve_uniforms(std::size_t bytes) const noexcept override {
			EXPECT_EQ(uniforms, 33u);
			EXPECT_EQ(bytes, 800u);
		}
		void bind_vertices(unsigned id) const noexcept override { vertices = id; }
		void attribute(unsigned index, int components, int stride, std::size_t offset) const noexcept override {
			EXPECT_EQ(array, 31u);
			EXPECT_EQ(vertices, 32u);
			EXPECT_EQ(index * 2u, calls.attributes.size());
			EXPECT_EQ(stride, 48);
			calls.attributes.push_back(components);
			calls.attributes.push_back(offset);
		}
		void delete_buffer(unsigned id) const noexcept override {
			EXPECT_EQ(vertices, 0u);
			EXPECT_EQ(uniforms, 0u);
			EXPECT_EQ(array, 0u);
			calls.deleted.push_back(id);
		}
		void delete_array(unsigned id) const noexcept override {
			calls.deleted.push_back(id);
			++calls.released;
		}
		mutable unsigned nextBuffer = 32, array = 0, vertices = 0, uniforms = 0;
		void activate(unsigned) const noexcept override {}
		void bind_uniforms(unsigned buffer) const noexcept override { uniforms = buffer; }
		static std::string symbol(rust::Slice<std::uint8_t const> bytes) {
			if (bytes.empty()) return {};
			EXPECT_EQ(bytes[bytes.size() - 1], 0);
			return {bytes.begin(), bytes.end() - 1};
		}
		unsigned block_index(unsigned program, rust::Slice<std::uint8_t const> bytes) const override {
			EXPECT_EQ(uniforms, 33u);
			auto name = symbol(bytes);
			if (calls.omitStereo && name == "stereoParams") return UINT32_MAX;
			unsigned slot = name == "shaderMatrices" ? 7 : name == "stereoParams" ? 8 : name == "lyricColors" ? 9 : 10;
			if (slot == 10) EXPECT_EQ(name, "danceNote");
			return program * 10 + slot;
		}
		void bind_range(unsigned buffer, unsigned slot, std::size_t offset, std::size_t size) const noexcept override {
			EXPECT_EQ(buffer, 33u);
			calls.ranges.push_back(slot);
			EXPECT_EQ(offset, (slot - 7) * 256u);
			EXPECT_GT(size, 0u);
		}
		void bind_block(unsigned program, unsigned index, unsigned slot) const noexcept override {
			EXPECT_EQ(calls.ranges.size(), calls.bindings.size() + 1);
			EXPECT_EQ(index, program * 10 + slot);
			calls.bindings.push_back(slot);
		}
		int location(unsigned, rust::Slice<std::uint8_t const> bytes) const override {
			++calls.queries;
			return symbol(bytes) == "missing" ? -1 : 7;
		}
		void delete_stage(unsigned id) const noexcept override { calls.stages.push_back(id); }
		void delete_program(unsigned id) const noexcept override { if (id) calls.programs.push_back(id); }
	};
}

TEST(ShaderPrograms, VertexLayoutSurvivesShaderResetAndReleasesOnce) {
	Calls calls;
	{
		auto programs = shaders::programs(std::make_unique<TestDriver>(calls));
		programs->build(false, resources(), "default");
		programs->reset();
		programs->build(true, resources(), "default");
		EXPECT_EQ(calls.attributes, (std::vector<std::size_t>{3, 0, 2, 12, 3, 20, 4, 32}));
		EXPECT_EQ(calls.released, 0u);
	}
	EXPECT_EQ(calls.created, 1u);
	EXPECT_EQ(calls.released, 1u);
	EXPECT_EQ(calls.deleted, (std::vector<unsigned>{32, 33, 31}));
}

TEST(ShaderPrograms, FailedCompileReleasesTheRejectedStage) {
	Calls calls;
	calls.compile = false;
	{
		auto programs = shaders::programs(std::make_unique<TestDriver>(calls));
		EXPECT_THROW(programs->build(false, resources(), "default"), rust::Error);
	}
	EXPECT_EQ(calls.created, 1u);
	EXPECT_EQ(calls.released, 1u);
	EXPECT_EQ(calls.deleted, (std::vector<unsigned>{32, 33, 31}));
	EXPECT_EQ(calls.stages, std::vector<unsigned>{1});
	EXPECT_TRUE(calls.programs.empty());
	EXPECT_TRUE(calls.logs.empty());
}

TEST(ShaderPrograms, FailedLinkDetachesEveryStageBeforeCleanup) {
	Calls calls;
	calls.link = false;
	auto programs = shaders::programs(std::make_unique<TestDriver>(calls));
	EXPECT_THROW(programs->build(false, resources(), "default"), rust::Error);
	EXPECT_EQ(calls.attached, (std::vector<unsigned>{1, 2}));
	EXPECT_EQ(calls.detached, calls.attached);
	programs->reset();
	EXPECT_EQ(calls.stages, calls.attached);
	EXPECT_EQ(calls.programs, std::vector<unsigned>{101});
	EXPECT_EQ(calls.logs, calls.programs);
}

TEST(ShaderPrograms, MissingStereoBlockLeavesItsSlotUnused) {
	Calls calls;
	calls.omitStereo = true;
	auto programs = shaders::programs(std::make_unique<TestDriver>(calls));
	programs->build(false, resources(), "default");
	EXPECT_EQ(calls.ranges, (std::vector<unsigned>{7,9,10,7,9,10,7,9,10,7,9,10}));
	EXPECT_EQ(calls.bindings, calls.ranges);
}

TEST(ShaderPrograms, StereoResetRebuildsProgramsAndDropsCachedLocations) {
	Calls calls;
	auto programs = shaders::programs(std::make_unique<TestDriver>(calls));
	auto handles = programs->build(true, resources(), "default");
	EXPECT_EQ(handles.color, 101u);
	EXPECT_EQ(handles.texture, 102u);
	EXPECT_EQ(handles.object, 103u);
	EXPECT_EQ(handles.dance, 104u);
	EXPECT_EQ(calls.attached, (std::vector<unsigned>{1,5,6,2,7,8,3,9,10,4,11,12}));
	EXPECT_EQ(calls.detached, calls.attached);
	EXPECT_EQ(calls.bindings.size(), 16u);
	EXPECT_EQ(calls.logs, (std::vector<unsigned>{101, 102, 103, 104}));
	EXPECT_EQ(programs->uniform("texture", "test"), 7);
	EXPECT_EQ(programs->uniform("texture", "test"), 7);
	EXPECT_EQ(calls.queries, 1u);
	EXPECT_THROW(programs->uniform("texture", "missing"), rust::Error);
	programs->reset();
	EXPECT_EQ(calls.programs.size(), 4u);
	EXPECT_EQ(calls.stages.size(), 12u);
	handles = programs->build(false, resources(), "default");
	EXPECT_EQ(handles.texture, 106u);
	EXPECT_EQ(calls.alignments, 1u);
	EXPECT_EQ(handles.blocks.stereo, 256u);
	EXPECT_EQ(handles.blocks.lyrics, 512u);
	EXPECT_EQ(handles.blocks.dance, 768u);
	EXPECT_EQ(handles.blocks.size, 800u);
	EXPECT_EQ(programs->uniform("texture", "test"), 7);
	EXPECT_EQ(calls.queries, 3u);
	EXPECT_EQ(calls.created, 1u);
	EXPECT_EQ(calls.released, 0u);
}
