//! Draw with the current window's shader handles. Texture binding persists,
//! while program changes are scoped to a draw or an instrument pass.
use super::ffi::{Painter, Quad, SpriteDraw, Texture, Vertex, Window};
use crate::{
    display::{
        ffi::{Diagnostic, Marker},
        report_marker, report_step,
    },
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

    fn draw_with<R>(
        &self,
        mut window: Pin<&mut Window>,
        program: Program,
        image: Option<&Texture>,
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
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

    // One upload per adjacent run. Nested texture checks must not inherit
    // the upload label, so only report it when a driver error is present.
    fn vertex_batch(&self, vertices: &[Vertex], draw: impl FnOnce()) {
        let check = |action, label| {
            let error = self.draw_error();
            if error != 0 {
                report_step("VertexArray::draw", action, label, error);
            }
        };
        check(Diagnostic::Enter, "");
        self.upload_vertices(vertices);
        check(Diagnostic::Checkpoint, "draw arrays");
        draw();
        check(Diagnostic::Leave, "");
    }

    pub(crate) fn glyph_quads(
        &self,
        window: Pin<&mut Window>,
        images: &[cxx::SharedPtr<Texture>],
        vertices: &[Vertex],
    ) -> Result<(), String> {
        self.draw_with(window, Program::Texture, None, |mut window| {
            let offsets = glyph_offsets(images.len(), vertices.len())?;
            self.vertex_batch(vertices, || {
                for (image, first) in images.iter().zip(offsets) {
                    let Some(texture) = image.as_ref() else {
                        continue;
                    };
                    if self.blend_image(window.as_mut(), texture) {
                        let _check = self.check(Marker::Quad);
                        self.draw_glyph(texture, first);
                    }
                }
            });
            Ok(())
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
            self.vertex_batch(vertices, || {
                for draw in draws {
                    self.draw_sprite(&window, draw);
                }
            });
            Ok(())
        })
    }
}

// Every texture owns four consecutive vertices, including skipped images.
fn glyph_offsets(images: usize, vertices: usize) -> Result<impl Iterator<Item = i32>, String> {
    if images > i32::MAX as usize / 4 || vertices != images * 4 {
        return Err("Invalid glyph vertex count".into());
    }
    Ok((0..vertices as i32).step_by(4))
}

#[test]
fn glyph_offsets_preserve_gaps_and_reject_invalid_vertex_counts() {
    assert_eq!(glyph_offsets(3, 12).unwrap().collect::<Vec<_>>(), [0, 4, 8]);
    assert_eq!(glyph_offsets(0, 0).unwrap().next(), None);
    assert!(glyph_offsets(2, 7).is_err());
    assert!(glyph_offsets(2, 9).is_err());
    assert!(glyph_offsets(usize::MAX, 0).is_err());
}
