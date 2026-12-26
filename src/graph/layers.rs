//! Keep nested color and model transforms balanced across drawing errors.
use super::types::{DrawState, Painter, Texture};
use crate::display::types::{Layer, Matrix, Transforms};
use crate::textures::types::{Layout, Uv};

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
            *self = if layer == Layer::Color { Self::Color } else { Self::All };
        }
    }

    fn send(self, window: &mut DrawState) {
        if self != Self::None {
            window.sync_layers(self == Self::Color);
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
    window: &'a mut DrawState,
    layers: [Layer; N],
}

impl<const N: usize> Drop for Scope<'_, N> {
    fn drop(&mut self) {
        let stack = &mut self.window.layers;
        pop(stack, self.layers).send(self.window);
    }
}

impl DrawState {
    pub(crate) fn sync_layers(&mut self, color_only: bool) {
        use crate::gl::Uniform;
        let matrices = &self.layers.current;
        if color_only {
            matrices.color.upload(self.binding.handles.blocks.color);
        } else {
            matrices.upload(0);
        }
    }
}

impl Painter {
    pub(crate) fn area(&self, image: &Texture) -> Layout {
        image.storage().area
    }

    pub(crate) fn screen_width(&self) -> f32 {
        crate::display::canvas().width
    }

    pub(crate) fn screen_height(&self) -> f32 {
        crate::display::canvas().virtual_height()
    }

    pub(crate) fn blend(&self, window: &mut DrawState, mode: crate::textures::types::Blend) {
        let state = &mut window.binding.blend;
        if state.blend(mode) {
            self.blend_func(state);
        }
    }

    pub(super) fn blend_image(&self, window: &mut DrawState, image: &Texture) -> bool {
        let mode = image.storage().blend;
        if mode == crate::textures::types::Blend::Empty {
            return false;
        }
        self.blend(window, mode);
        true
    }
}

impl DrawState {
    // Placement persists on the texture, while a one-off label does not.
    pub(crate) fn place_image(&mut self, image: &Texture, area: &Layout) {
        image.place(*area);
        self.image_at(image, area);
    }

    pub(crate) fn image_at(&mut self, image: &Texture, area: &Layout) {
        let painter = Painter::current();
        if painter.blend_image(self, image) {
            self.paint_quad(image, &area.quad(painter.screen_height(), Uv::FULL, false, &[]));
        }
    }

    pub(crate) fn transformed<R>(
        &mut self,
        layer: Layer,
        matrix: &Matrix,
        draw: impl FnOnce(&mut DrawState) -> R,
    ) -> R {
        self.with_layers([(layer, matrix)], draw)
    }

    pub(crate) fn tinted_model<R>(
        &mut self,
        model: &Matrix,
        tint: &Matrix,
        draw: impl FnOnce(&mut DrawState) -> R,
    ) -> R {
        self.with_layers([(Layer::Model, model), (Layer::Color, tint)], draw)
    }

    fn with_layers<const N: usize, R>(
        &mut self,
        layers: [(Layer, &Matrix); N],
        draw: impl FnOnce(&mut DrawState) -> R,
    ) -> R {
        push(&mut self.layers, layers).send(self);
        let scope = Scope {
            window: self,
            layers: layers.map(|(layer, _)| layer),
        };
        draw(scope.window)
    }
}

impl DrawState {
    pub(crate) fn alpha<R>(&mut self, alpha: f32, draw: impl FnOnce(&mut DrawState) -> R) -> R {
        self.transformed(
            Layer::Color,
            &crate::display::diagonal(alpha, alpha, alpha, alpha),
            draw,
        )
    }

    pub(crate) fn tinted<R>(
        &mut self,
        color: crate::vocals::types::StarColor,
        draw: impl FnOnce(&mut DrawState) -> R,
    ) -> R {
        let a = color.a;
        let tint = crate::display::diagonal(a * color.r, a * color.g, a * color.b, a);
        self.transformed(Layer::Color, &tint, draw)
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
            push(&mut combined, [(Layer::Model, model), (Layer::Color, color)]),
            Upload::All
        );
        same(&combined, &separate);
    }
    for _ in 0..2 {
        separate.pop(Layer::Color);
        separate.pop(Layer::Model);
        assert_eq!(pop(&mut combined, [Layer::Model, Layer::Color]), Upload::All);
        same(&combined, &separate);
    }
    let identity = combined.current.color;
    for (color, expected) in [(&tint, Upload::Color), (&identity, Upload::None)] {
        assert_eq!(
            push(&mut combined, [(Layer::Model, &identity), (Layer::Color, color)]),
            expected
        );
        assert_eq!(pop(&mut combined, [Layer::Model, Layer::Color]), expected);
        same(&combined, &separate);
    }
}
