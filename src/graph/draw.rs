//! Draw with the current window's shader handles. Texture binding persists,
//! while program changes are scoped to a draw or an instrument pass.
use super::ffi::{Painter, Quad, SpriteDraw, Texture, Vertex, Window};
use crate::{
    display::{Marker, ffi::Diagnostic, report_marker, report_operation, report_step},
    shader::{Change, Program},
};
use std::pin::Pin;

type Draw = super::AssetResult<()>;

const TRIANGLES: u32 = 0x0004;
const TRIANGLE_STRIP: u32 = 0x0005;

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
            image.bind();
            check
        });
        let state = &mut window.get_mut().binding;
        let id = program.id(&state.handles);
        let saved = state.select(id);
        if saved.changed {
            let [entry, finish] = self.use_program(id, false);
            report_operation("Shader::bind", entry, &[], finish);
        }
        saved
    }

    pub(crate) fn restore_program(&self, window: Pin<&mut Window>, saved: &Change) {
        let binding = &mut window.get_mut().binding;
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

    pub(crate) fn bound_strip(&self, vertices: &[Vertex]) -> Draw {
        i32::try_from(vertices.len()).map_err(|_| "Invalid strip length")?;
        self.draw_arrays(TRIANGLE_STRIP, vertices);
        Ok(())
    }

    fn bound_triangles(&self, vertices: &[Vertex]) -> Draw {
        i32::try_from(vertices.len()).map_err(|_| "Triangle count outside vertex buffer")?;
        self.draw_arrays(TRIANGLES, vertices);
        Ok(())
    }

    pub(crate) fn quad_vertices(&self, quad: &Quad) {
        self.draw_arrays(TRIANGLE_STRIP, &quad.vertices);
    }

    fn draw_arrays(&self, mode: u32, vertices: &[Vertex]) {
        let [entry, uploaded, finish] = self.submit_arrays(mode, vertices);
        report_operation(
            "VertexArray::draw",
            entry,
            &[("draw arrays", uploaded)],
            finish,
        );
    }

    // One upload per adjacent run. Nested texture checks must not inherit
    // the upload label, so only report it when a driver error is present.
    fn vertex_batch(&self, vertices: &[Vertex], draw: impl FnOnce()) {
        let check = |action, label| {
            report_step("VertexArray::draw", action, label, self.draw_error());
        };
        check(Diagnostic::Enter, "");
        if !vertices.is_empty() {
            self.upload_vertices(vertices);
            check(Diagnostic::Checkpoint, "draw arrays");
            draw();
        }
        check(Diagnostic::Leave, "");
    }

    pub(crate) fn glyph_quads(
        &self,
        window: Pin<&mut Window>,
        images: &[std::rc::Rc<Texture>],
        vertices: &[Vertex],
    ) -> Result<(), String> {
        self.draw_with(window, Program::Texture, None, |mut window| {
            let offsets = glyph_offsets(images.len(), vertices.len())?;
            self.vertex_batch(vertices, || {
                for (image, first) in images.iter().zip(offsets) {
                    if self.blend_image(window.as_mut(), image) {
                        let _check = self.check(Marker::Quad);
                        image.draw_glyph(first);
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
    ) -> Result<(), cxx::Exception> {
        let _check = self.check(Marker::Quad);
        self.draw_with(window, Program::Texture, Some(image), |_| {
            image.wrap(quad.wrap);
            self.quad_vertices(quad);
            Ok(())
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
            match strip_plan(vertices.len(), first, counts)? {
                Strips::Empty => (),
                Strips::Whole => return self.bound_strip(vertices),
                Strips::Ranges => self.vertex_batch(vertices, || self.draw_ranges(first, counts)),
            }
            Ok(())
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
                    self.draw_sprite(window.binding.handles.blocks.dance, draw);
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

#[derive(Debug, PartialEq, Eq)]
enum Strips {
    Empty,
    Whole,
    Ranges,
}

fn strip_plan(vertices: usize, first: &[i32], counts: &[i32]) -> Result<Strips, &'static str> {
    if first.len() != counts.len() || first.len() > i32::MAX as usize {
        return Err("Invalid triangle strip count");
    }
    Ok(match (first, counts) {
        ([], []) => Strips::Empty,
        ([0], [count]) if usize::try_from(*count) == Ok(vertices) => Strips::Whole,
        _ => Strips::Ranges,
    })
}

#[test]
fn separate_strips_keep_offsets_even_for_a_single_partial_strip() {
    assert_eq!(strip_plan(4, &[], &[]), Ok(Strips::Empty));
    assert_eq!(strip_plan(4, &[0], &[4]), Ok(Strips::Whole));
    assert_eq!(strip_plan(8, &[4], &[4]), Ok(Strips::Ranges));
    assert_eq!(strip_plan(8, &[0], &[4]), Ok(Strips::Ranges));
    assert_eq!(strip_plan(8, &[0, 4], &[4, 4]), Ok(Strips::Ranges));
    assert!(strip_plan(8, &[0, 4], &[4]).is_err());
}
