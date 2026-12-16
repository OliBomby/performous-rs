//! Keep nested color and model transforms balanced across drawing errors.
use super::ffi::{Painter, Texture, Window};
use crate::display::ffi::{Layer, Matrix, Transforms};
use crate::textures::ffi::{Layout, Uv};
use std::pin::Pin;

// A model and its tint share the same uniform block. No draw can observe
// an intermediate value between pushes or during restoration.
#[derive(Debug, Default, PartialEq, Eq)]
enum Upload {
    #[default]
    None,
    Color,
    All,
}

impl Upload {
    fn include(&mut self, layer: Layer, changed: bool) {
        if changed && *self != Self::All {
            *self = if layer == Layer::Color {
                Self::Color
            } else {
                Self::All
            };
        }
    }

    fn send(self, painter: &Painter, window: Pin<&mut Window>) {
        if self != Self::None {
            painter.sync_layers(window, self == Self::Color);
        }
    }
}

fn push<const N: usize>(stack: &mut Transforms, layers: [(Layer, &Matrix); N]) -> Upload {
    let mut upload = Upload::None;
    for (layer, matrix) in layers {
        upload.include(layer, stack.push(layer, matrix));
    }
    upload
}

fn pop<const N: usize>(stack: &mut Transforms, layers: [Layer; N]) -> Upload {
    let mut upload = Upload::None;
    for layer in layers.into_iter().rev() {
        upload.include(layer, stack.pop(layer));
    }
    upload
}

struct Scope<'a, const N: usize> {
    painter: &'a Painter,
    window: Pin<&'a mut Window>,
    layers: [Layer; N],
}

impl<const N: usize> Drop for Scope<'_, N> {
    fn drop(&mut self) {
        let stack = &mut self.window.layers;
        pop(stack, self.layers).send(self.painter, self.window.as_mut());
    }
}

impl Painter {
    pub(crate) fn sync_layers(&self, window: Pin<&mut Window>, color_only: bool) {
        let matrices = &window.layers.current;
        if color_only {
            self.upload_color(window.binding.handles.blocks.color, &matrices.color);
        } else {
            self.upload_matrices(matrices);
        }
    }

    pub(crate) fn area(&self, image: &Texture) -> Layout {
        image.storage().area
    }

    pub(crate) fn screen_width(&self) -> f32 {
        crate::display::canvas().width
    }

    pub(crate) fn screen_height(&self) -> f32 {
        crate::display::canvas().virtual_height()
    }

    // A placed sprite also updates its saved rectangle. Drawing a label or
    // transient image at a supplied rectangle leaves that state untouched.
    pub(crate) fn place_image(
        &self,
        window: Pin<&mut Window>,
        image: &Texture,
        area: &Layout,
    ) -> Result<(), cxx::Exception> {
        image.place(*area);
        self.image_at(window, image, area)
    }

    pub(crate) fn blend(&self, window: Pin<&mut Window>, mode: crate::textures::ffi::Blend) {
        let state = &mut window.get_mut().binding.blend;
        if state.blend(mode) {
            self.blend_func(state);
        }
    }

    pub(super) fn blend_image(&self, window: Pin<&mut Window>, image: &Texture) -> bool {
        let mode = image.storage().blend;
        if mode == crate::textures::ffi::Blend::Empty {
            return false;
        }
        self.blend(window, mode);
        true
    }

    pub(crate) fn image_at(
        &self,
        mut window: Pin<&mut Window>,
        image: &Texture,
        area: &Layout,
    ) -> Result<(), cxx::Exception> {
        if !self.blend_image(window.as_mut(), image) {
            return Ok(());
        }
        let quad = area.quad(self.screen_height(), Uv::FULL, false, &[]);
        self.paint_quad(window, image, &quad)
    }

    pub(crate) fn transformed<R>(
        &self,
        window: Pin<&mut Window>,
        layer: Layer,
        matrix: &Matrix,
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
        self.with_layers(window, [(layer, matrix)], draw)
    }

    pub(crate) fn tinted_model<R>(
        &self,
        window: Pin<&mut Window>,
        model: &Matrix,
        tint: &Matrix,
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
        self.with_layers(window, [(Layer::Model, model), (Layer::Color, tint)], draw)
    }

    fn with_layers<const N: usize, R>(
        &self,
        mut window: Pin<&mut Window>,
        layers: [(Layer, &Matrix); N],
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
        push(&mut window.layers, layers).send(self, window.as_mut());
        let mut scope = Scope {
            painter: self,
            window,
            layers: layers.map(|(layer, _)| layer),
        };
        draw(scope.window.as_mut())
    }
}

impl Painter {
    pub(crate) fn alpha<R>(
        &self,
        window: Pin<&mut Window>,
        alpha: f32,
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
        self.transformed(
            window,
            Layer::Color,
            &crate::display::diagonal(alpha, alpha, alpha, alpha),
            draw,
        )
    }

    pub(crate) fn tinted<R>(
        &self,
        window: Pin<&mut Window>,
        color: crate::vocals::ffi::StarColor,
        draw: impl FnOnce(Pin<&mut Window>) -> R,
    ) -> R {
        let a = color.a;
        let tint = crate::display::diagonal(a * color.r, a * color.g, a * color.b, a);
        self.transformed(window, Layer::Color, &tint, draw)
    }
}

#[test]
fn cover_and_mirror_upload_once_each_and_restore_the_parent_model() {
    use crate::display::{diagonal, scale, transforms, translation};
    let mut combined = transforms();
    let mut separate = transforms();
    let placement = translation(0.25, 0.125, -0.5);
    let tint = diagonal(0.7, 0.7, 0.7, 1.);
    let mirror = scale(1., -1., 1.);
    let alpha = diagonal(0.4, 0.4, 0.4, 0.4);
    let same = |a: &Transforms, b: &Transforms| {
        let a = &a.current;
        let b = &b.current;
        for (x, y) in [
            (&a.model_view, &b.model_view),
            (&a.normal, &b.normal),
            (&a.color, &b.color),
            (&a.projection, &b.projection),
        ] {
            assert_eq!(x.values.map(f32::to_bits), y.values.map(f32::to_bits));
        }
    };
    for (model, color) in [(&placement, &tint), (&mirror, &alpha)] {
        separate.push(Layer::Model, model);
        separate.push(Layer::Color, color);
        assert_eq!(
            push(
                &mut combined,
                [(Layer::Model, model), (Layer::Color, color)]
            ),
            Upload::All
        );
        same(&combined, &separate);
    }
    for _ in 0..2 {
        separate.pop(Layer::Color);
        separate.pop(Layer::Model);
        assert_eq!(
            pop(&mut combined, [Layer::Model, Layer::Color]),
            Upload::All
        );
        same(&combined, &separate);
    }
    let identity = combined.current.color;
    for (color, expected) in [(&tint, Upload::Color), (&identity, Upload::None)] {
        assert_eq!(
            push(
                &mut combined,
                [(Layer::Model, &identity), (Layer::Color, color)]
            ),
            expected
        );
        assert_eq!(pop(&mut combined, [Layer::Model, Layer::Color]), expected);
        same(&combined, &separate);
    }
}
