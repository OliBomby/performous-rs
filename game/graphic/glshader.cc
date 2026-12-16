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
		shaders::Buffers create_buffers(display::VertexLayout const& layout, std::size_t bytes) const override {
			shaders::Buffers buffers{};
			glutil::DirectCheck error("Initializing buffers");
			glGenVertexArrays(1, &buffers.array);
			glBindVertexArray(buffers.array);
			glGenBuffers(1, &buffers.vertices);
			glGenBuffers(1, &buffers.uniforms);
			// resetShaders writes defaults before the first draw.
			glBindBuffer(GL_UNIFORM_BUFFER, buffers.uniforms);
			glBufferData(GL_UNIFORM_BUFFER, static_cast<GLsizeiptr>(bytes), nullptr, GL_DYNAMIC_DRAW);
			glBindBuffer(GL_ARRAY_BUFFER, buffers.vertices);
			GLuint index = 0;
			for (auto const& field : layout.attributes) {
				glEnableVertexAttribArray(index);
				glVertexAttribPointer(index, field.components, GL_FLOAT, GL_FALSE, layout.stride,
				                      reinterpret_cast<void const*>(field.offset));
				++index;
			}
			return buffers;
		}
		void delete_buffers(shaders::Buffers const& buffers) const noexcept override {
			glBindBuffer(GL_ARRAY_BUFFER, 0);
			glBindBuffer(GL_UNIFORM_BUFFER, 0);
			glBindVertexArray(0);
			glDeleteBuffers(1, &buffers.vertices);
			glDeleteBuffers(1, &buffers.uniforms);
			glDeleteVertexArrays(1, &buffers.array);
		}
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
		GLuint block_index(GLuint program, rust::Str name) const override {
			static_assert(GL_INVALID_INDEX == UINT32_MAX);
			return glGetUniformBlockIndex(program, std::string(name).c_str());
		}
		void bind_range(GLuint buffer, GLuint slot, std::size_t offset, std::size_t size) const noexcept override {
			glBindBufferRange(GL_UNIFORM_BUFFER, slot, buffer, static_cast<GLintptr>(offset), static_cast<GLsizeiptr>(size));
		}
		void bind_block(GLuint program, GLuint index, GLuint slot) const noexcept override {
			glUniformBlockBinding(program, index, slot);
		}
		GLint location(GLuint program, rust::Str name) const override {
			return glGetUniformLocation(program, std::string(name).c_str());
		}
		void delete_stage(GLuint id) const noexcept override { glDeleteShader(id); }
		void delete_program(GLuint id) const noexcept override { glDeleteProgram(id); }
	};
}

std::unique_ptr<shaders::Driver> shaderDriver() {
	return std::make_unique<OpenGL>();
}
