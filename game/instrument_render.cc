#include "instruments.hh"

#include "graphic/glutil.hh"
#include "opengl_text.hh"
#include "texture.hh"

#include <optional>

#if 0 // Translation keys selected by the Rust instrument menus.
_("Saved for a bug report:") _("Could not save the game for a bug report")
_("Ready!") _("Start performing!") _("Select track") _("Select difficulty")
_("Lefty-mode") _("Toggle lefty-mode") _("ON") _("OFF")
_("Quit") _("Exit to song browser") _("Resume") _("Back to performing!")
_("Save for a bug report") _("Save this game so that it\ncan be attached to a bug report")
_("Rejoin") _("Change selections") _("Restart") _("Start the song\nfrom the beginning")
_("Streak!") _("STOP!")
_("Kids") _("Easy") _("Medium") _("Hard") _("Expert")
_("God Mode\nActivated!") _("Mistakes ignored!")
_("God Mode Ready!") _("Drum Fill!") _("Solo!")
_("Beginner") _("Easy") _("Medium") _("Hard") _("Challenge")
_("Perfect!") _("Excellent!-") _("Great!-") _(" Good!- ") _("  OK!-  ") _("Late!-")
_("-Excellent!") _("-Great!") _(" -Good! ") _("  -OK!  ") _("-Early!") _("Way off!")
#endif

namespace {
	// Each call borrows the window only while issuing GL commands. The
	// guards restore depth and shader state on all exits from the draw.
	struct Batch final: instrument::Primitives {
		std::optional<glutil::GLErrorChecker> check;
		std::optional<glutil::UseDepthTest> test;
		std::optional<UseTexture> texture;
		std::optional<UseShader> shader;

		void check_draw(bool drawing) override {
			if (drawing) check.emplace(display::Marker::Guitar);
			else check.reset();
		}
		void bind(Window& window, Texture const& image) override { texture.emplace(window, image); }
		void solid(Window& window) override { shader.emplace(window.binding(), window.programs().color); }
		void release() noexcept override {
			shader.reset();
			texture.reset();
		}
		void depth(bool enabled) override {
			if (enabled) test.emplace();
			else test.reset();
		}
		void strip(Vertices vertices, bool flat) const override {
			if (flat) glDisable(GL_DEPTH_TEST);
			glutil::drawVertices(GL_TRIANGLE_STRIP, vertices.data(), static_cast<GLsizei>(vertices.size()));
			if (flat) glEnable(GL_DEPTH_TEST);
		}
		void triangles(Vertices vertices) const override {
			glutil::drawVertices(GL_TRIANGLES, vertices.data(), static_cast<GLsizei>(vertices.size()));
		}
		void object(Window& window, Vertices vertices) const override {
			UseShader use(window.binding(), window.programs().object);
			triangles(vertices);
		}
	};

}

std::unique_ptr<instrument::Primitives> instrument::primitives() {
	return std::make_unique<Batch>();
}
