//! Draw with the current window's shader handles. Texture binding persists,
//! while program changes are scoped to a draw or an instrument pass.
use super::ffi::{GlyphImage, Painter, Quad, SpriteDraw, Texture, Vertex, Window};
use crate::{
    display::{ffi::Marker, report_marker},
    shader::{Change, Program},
};
use std::pin::Pin;

type Draw = Result<(), cxx::Exception>;

pub(crate) struct Check<'a>(&'a Painter);

impl Drop for Check<'_> {
    fn drop(&mut self) {
        report_marker(Marker::End, self.0.draw_error());
    }
}

struct Scope<'a> {
    painter: &'a Painter,
    window: Pin<&'a mut Window>,
    saved: Change,
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        self.painter
            .restore_program(self.window.as_mut(), &self.saved);
    }
}

impl Painter {
    pub(crate) fn check(&self, marker: Marker) -> Check<'_> {
        report_marker(marker, self.draw_error());
        Check(self)
    }

    pub(crate) fn select(
        &self,
        window: Pin<&mut Window>,
        program: Program,
        image: Option<&Texture>,
    ) -> Change {
        let _check = image.map(|image| {
            let check = self.check(Marker::Texture);
            self.bind_texture(image);
            check
        });
        let state = self.shader_state(window);
        let id = program.id(&state.handles);
        let saved = state.select(id);
        if saved.changed {
            self.use_program(id, false);
        }
        saved
    }

    pub(crate) fn restore_program(&self, window: Pin<&mut Window>, saved: &Change) {
        let binding = self.shader_state(window);
        if binding.restore(saved) {
            self.use_program(binding.active, true);
        }
    }

    fn draw_with(
        &self,
        mut window: Pin<&mut Window>,
        program: Program,
        image: Option<&Texture>,
        draw: impl FnOnce(Pin<&mut Window>) -> Draw,
    ) -> Draw {
        let saved = self.select(window.as_mut(), program, image);
        // These calls only submit geometry. They cannot change shaders
        // inside a draw, so repeated texture draws need no restore.
        if !saved.changed {
            return draw(window);
        }
        let mut scope = Scope {
            painter: self,
            window,
            saved,
        };
        draw(scope.window.as_mut())
    }

    pub(crate) fn bind_image(&self, window: Pin<&mut Window>, image: &Texture) -> Change {
        self.select(window, Program::Texture, Some(image))
    }

    pub(crate) fn fill_background(&self, window: Pin<&mut Window>, quad: &Quad) -> Draw {
        // The background establishes the default shader for the whole frame.
        self.select(window, Program::Texture, None);
        self.bound_strip(&quad.vertices)
    }

    pub(crate) fn solid_strip(&self, window: Pin<&mut Window>, vertices: &[Vertex]) -> Draw {
        self.draw_with(window, Program::Color, None, |_| self.bound_strip(vertices))
    }

    pub(crate) fn solid_triangles(&self, window: Pin<&mut Window>, vertices: &[Vertex]) -> Draw {
        self.draw_with(window, Program::Color, None, |_| {
            self.bound_triangles(vertices)
        })
    }

    pub(crate) fn object(&self, window: Pin<&mut Window>, vertices: &[Vertex]) -> Draw {
        self.draw_with(window, Program::Object, None, |_| {
            self.bound_triangles(vertices)
        })
    }

    pub(crate) fn triangles(
        &self,
        window: Pin<&mut Window>,
        image: &Texture,
        vertices: &[Vertex],
    ) -> Draw {
        self.draw_with(window, Program::Texture, Some(image), |_| {
            self.bound_triangles(vertices)
        })
    }

    pub(crate) fn glyph_quads(
        &self,
        window: Pin<&mut Window>,
        images: &[GlyphImage],
        vertices: &[Vertex],
    ) -> Draw {
        self.draw_with(window, Program::Texture, None, |window| {
            self.bound_glyphs(window, images, vertices)
        })
    }

    pub(crate) fn paint_quad(
        &self,
        window: Pin<&mut Window>,
        image: &Texture,
        quad: &Quad,
    ) -> Draw {
        let _check = self.check(Marker::Quad);
        self.draw_with(window, Program::Texture, Some(image), |_| {
            self.bound_quad(image, quad)
        })
    }

    pub(crate) fn strips(
        &self,
        window: Pin<&mut Window>,
        image: &Texture,
        vertices: &[Vertex],
        first: &[i32],
        counts: &[i32],
    ) -> Draw {
        self.draw_with(window, Program::Texture, Some(image), |_| {
            self.bound_strips(vertices, first, counts)
        })
    }

    pub(crate) fn sprites(
        &self,
        window: Pin<&mut Window>,
        image: &Texture,
        draws: &[SpriteDraw],
        vertices: &[Vertex],
    ) -> Draw {
        if draws.is_empty() {
            return Ok(());
        }
        self.draw_with(window, Program::Dance, Some(image), |window| {
            self.bound_sprites(window, draws, vertices)
        })
    }
}
