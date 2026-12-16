#pragma once

#include "texture.hh"
#include "performous-core/src/display.rs.h"

static_assert(GL_COLOR_ATTACHMENT0 == 0x8ce0 && GL_RGBA == 0x1908 && GL_FLOAT == 0x1406);
static_assert(GL_DEPTH_ATTACHMENT == 0x8d00 && GL_DEPTH_COMPONENT == 0x1902 && GL_UNSIGNED_INT == 0x1405);

/// Framebuffer storage requires a bound texture, independent of the draw program.
class FBO final: public display::Framebuffer {
  public:
	FBO() { glGenFramebuffers(1, &m_fbo); }
	FBO(const FBO&) = delete;
	FBO& operator=(const FBO&) = delete;
	~FBO() override {
		if (glIsFramebuffer(m_fbo)) glDeleteFramebuffers(1, &m_fbo);
	}
	void bind_color() const noexcept override { m_texture.bind(); }
	textures::WrapErrors wrap_color(textures::Wrap mode, bool changed) const noexcept override { return m_texture.setWrap(mode, changed); }
	void bind() const noexcept override { glBindFramebuffer(GL_FRAMEBUFFER, m_fbo); }
	void unbind() const noexcept override { glBindFramebuffer(GL_FRAMEBUFFER, 0); }
	void allocate(display::Attachment part, display::Extent size) override {
		image(part).bind();
		glTexImage2D(GL_TEXTURE_2D, 0, static_cast<GLint>(part.format),
		             static_cast<GLsizei>(size.width), static_cast<GLsizei>(size.height),
		             0, part.format, part.element, nullptr);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0);
	}
	void attach(display::Attachment part) const noexcept override {
		glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, part.target, GL_TEXTURE_2D, image(part).id(), 0);
	}

  private:
	OpenGLTexture const& image(display::Attachment part) const noexcept {
		return part.target == GL_DEPTH_ATTACHMENT ? m_depth : m_texture;
	}
	GLuint m_fbo{0};
	OpenGLTexture m_texture;
	OpenGLTexture m_depth;
};
