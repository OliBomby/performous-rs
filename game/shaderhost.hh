#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace display { struct VertexLayout; }
namespace shaders {
	struct Buffers;
	struct Driver {
		virtual ~Driver() = default;
		virtual std::uint32_t uniform_alignment() const noexcept = 0;
		virtual Buffers create_buffers(display::VertexLayout const&, std::size_t) const = 0;
		virtual void delete_buffers(Buffers const&) const noexcept = 0;
		virtual std::uint32_t error() const noexcept = 0;
		virtual std::uint32_t new_stage(std::uint32_t kind) const noexcept = 0;
		virtual void upload(std::uint32_t id, rust::Slice<std::uint8_t const> bytes) const = 0;
		virtual void compile(std::uint32_t id) const noexcept = 0;
		virtual bool compiled(std::uint32_t id) const noexcept = 0;
		virtual std::uint32_t new_program() const noexcept = 0;
		virtual void attach(std::uint32_t program, std::uint32_t stage) const noexcept = 0;
		virtual void link(std::uint32_t program) const noexcept = 0;
		virtual void detach(std::uint32_t program, std::uint32_t stage) const noexcept = 0;
		virtual bool linked(std::uint32_t id) const noexcept = 0;
		virtual std::int32_t info_size(std::uint32_t id, bool stage) const noexcept = 0;
		virtual std::int32_t read_info(std::uint32_t id, bool stage, rust::Slice<std::uint8_t> bytes) const noexcept = 0;
		virtual void activate(std::uint32_t program) const noexcept = 0;
		virtual void bind_uniforms(std::uint32_t buffer) const noexcept = 0;
		virtual std::uint32_t block_index(std::uint32_t program, rust::Str name) const = 0;
		virtual void bind_range(std::uint32_t buffer, std::uint32_t slot, std::size_t offset, std::size_t size) const noexcept = 0;
		virtual void bind_block(std::uint32_t program, std::uint32_t index, std::uint32_t slot) const noexcept = 0;
		virtual std::int32_t location(std::uint32_t program, rust::Str name) const = 0;
		virtual void delete_stage(std::uint32_t id) const noexcept = 0;
		virtual void delete_program(std::uint32_t id) const noexcept = 0;
	};
}
