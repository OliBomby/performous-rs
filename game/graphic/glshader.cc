#include "glshader.hh"

#include "performous-core/src/display.rs.h"
#include <stdexcept>

namespace {
	static_assert(sizeof(display::Matrices) == 256 && offsetof(display::Matrices, color) == 192);
	static_assert(sizeof(display::StereoParams) == 16 && sizeof(display::LyricColors) == 64);
	static_assert(sizeof(display::DanceNote) == 32 && offsetof(display::DanceNote, position) == 16);

	static_assert(GL_GEOMETRY_SHADER == 0x8dd9 && GL_VERTEX_SHADER == 0x8b31 && GL_FRAGMENT_SHADER == 0x8b30);

	struct OpenGL final: shaders::Driver {
		std::uint32_t uniform_alignment() const noexcept override {
			GLint alignment = 0;
			glGetIntegerv(GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT, &alignment);
			return static_cast<std::uint32_t>(alignment);
		}
		GLuint new_array() const noexcept override {
			GLuint id = 0;
			glGenVertexArrays(1, &id);
			return id;
		}
		void bind_array(GLuint id) const noexcept override { glBindVertexArray(id); }
		GLuint new_buffer() const noexcept override {
			GLuint id = 0;
			glGenBuffers(1, &id);
			return id;
		}
		void reserve_uniforms(std::size_t bytes) const noexcept override {
			glBufferData(GL_UNIFORM_BUFFER, static_cast<GLsizeiptr>(bytes), nullptr, GL_DYNAMIC_DRAW);
		}
		void bind_vertices(GLuint id) const noexcept override { glBindBuffer(GL_ARRAY_BUFFER, id); }
		void attribute(GLuint index, GLint components, GLsizei stride, std::size_t offset) const noexcept override {
			glEnableVertexAttribArray(index);
			glVertexAttribPointer(index, components, GL_FLOAT, GL_FALSE, stride, reinterpret_cast<void const*>(offset));
		}
		void delete_buffer(GLuint id) const noexcept override { glDeleteBuffers(1, &id); }
		void delete_array(GLuint id) const noexcept override { glDeleteVertexArrays(1, &id); }
		GLenum error() const noexcept override { return glGetError(); }
		GLuint new_stage(GLenum type) const noexcept override { return glCreateShader(type); }
		void upload(GLuint id, rust::Slice<std::uint8_t const> bytes) const override {
			if (bytes.empty() || bytes[bytes.size() - 1] != 0) throw std::invalid_argument("Unterminated shader source");
			auto code = reinterpret_cast<char const*>(bytes.data());
			glShaderSource(id, 1, &code, nullptr);
		}
		void compile(GLuint id) const noexcept override { glCompileShader(id); }
		bool compiled(GLuint id) const noexcept override {
			GLint status = GL_FALSE;
			glGetShaderiv(id, GL_COMPILE_STATUS, &status);
			return status == GL_TRUE;
		}
		GLuint new_program() const noexcept override { return glCreateProgram(); }
		void attach(GLuint program, GLuint stage) const noexcept override { glAttachShader(program, stage); }
		void link(GLuint program) const noexcept override { glLinkProgram(program); }
		void detach(GLuint program, GLuint stage) const noexcept override { glDetachShader(program, stage); }
		bool linked(GLuint id) const noexcept override {
			GLint status = GL_FALSE;
			glGetProgramiv(id, GL_LINK_STATUS, &status);
			return status == GL_TRUE;
		}
		GLint info_size(GLuint id, bool stage) const noexcept override {
			GLint capacity = 0;
			if (stage) glGetShaderiv(id, GL_INFO_LOG_LENGTH, &capacity);
			else glGetProgramiv(id, GL_INFO_LOG_LENGTH, &capacity);
			return capacity;
		}
		GLsizei read_info(GLuint id, bool stage, rust::Slice<std::uint8_t> bytes) const noexcept override {
			auto out = reinterpret_cast<GLchar*>(bytes.data());
			auto size = static_cast<GLsizei>(bytes.size());
			GLsizei length = 0;
			if (stage) glGetShaderInfoLog(id, size, &length, out);
			else glGetProgramInfoLog(id, size, &length, out);
			return length;
		}
		void activate(GLuint program) const noexcept override { glUseProgram(program); }
		void bind_uniforms(GLuint buffer) const noexcept override { glBindBuffer(GL_UNIFORM_BUFFER, buffer); }
		static char const* symbol(rust::Slice<std::uint8_t const> name) {
			if (name.empty() || name[name.size() - 1] != 0) throw std::invalid_argument("Unterminated shader name");
			return reinterpret_cast<char const*>(name.data());
		}
		GLuint block_index(GLuint program, rust::Slice<std::uint8_t const> name) const override {
			static_assert(GL_INVALID_INDEX == UINT32_MAX);
			return glGetUniformBlockIndex(program, symbol(name));
		}
		void bind_range(GLuint buffer, GLuint slot, std::size_t offset, std::size_t size) const noexcept override {
			glBindBufferRange(GL_UNIFORM_BUFFER, slot, buffer, static_cast<GLintptr>(offset), static_cast<GLsizeiptr>(size));
		}
		void bind_block(GLuint program, GLuint index, GLuint slot) const noexcept override {
			glUniformBlockBinding(program, index, slot);
		}
		GLint location(GLuint program, rust::Slice<std::uint8_t const> name) const override {
			return glGetUniformLocation(program, symbol(name));
		}
		void delete_stage(GLuint id) const noexcept override { glDeleteShader(id); }
		void delete_program(GLuint id) const noexcept override { glDeleteProgram(id); }
	};
}

shaders::Driver const& shaderDriver() noexcept {
	static OpenGL const driver;
	return driver;
}
