//! The active uniform block and each stack belong to the rendering window.
//! Nested views can replace the projection or multiply it in eye space.
use super::types::{Matrices, Matrix};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Layer {
    Model,
    Projection,
    Frustum,
    Color,
}

pub struct Transforms {
    pub current: Matrices,
    pub(super) projections: Vec<Matrix>,
    pub(super) models: Vec<Matrix>,
    pub(super) colors: Vec<Matrix>,
}

impl Matrix {
    fn diagonal(values: [f32; 4]) -> Self {
        let mut matrix = Self::default();
        for (i, value) in values.into_iter().enumerate() {
            matrix.values[i * 5] = value;
        }
        matrix
    }

    pub(super) fn product(&self, rhs: &Self) -> Self {
        let mut result = Self::default();
        let a = &self.values;
        let (columns, _) = result.values.as_chunks_mut::<4>();
        let (right, _) = rhs.values.as_chunks::<4>();
        for (column, b) in columns.iter_mut().zip(right) {
            for row in 0..4 {
                // Keep GLM's left-to-right additions, including the zero terms.
                column[row] =
                    a[row] * b[0] + a[row + 4] * b[1] + a[row + 8] * b[2] + a[row + 12] * b[3];
            }
        }
        result
    }
}

pub(crate) fn translation(x: f32, y: f32, z: f32) -> Matrix {
    let mut matrix = Matrix::diagonal([1.; 4]);
    // Adding the identity column in the original translation clears negative zero.
    matrix.values[12..15].copy_from_slice(&[x + 0., y + 0., z + 0.]);
    matrix
}

pub fn scale(x: f32, y: f32, z: f32) -> Matrix {
    let mut matrix = Matrix::diagonal([1.; 4]);
    let (columns, _) = matrix.values.as_chunks_mut::<4>();
    for (column, factor) in columns.iter_mut().zip([x, y, z]) {
        for value in column {
            *value *= factor;
        }
    }
    matrix
}

pub fn diagonal(r: f32, g: f32, b: f32, a: f32) -> Matrix {
    Matrix::diagonal([r, g, b, a])
}

pub(crate) fn positioned(x: f32, y: f32, z: f32, size: f32) -> Matrix {
    translation(x, y, z).product(&scale(size, size, size))
}

fn rotation(angle: f32, [x, y, z]: [f32; 3]) -> Matrix {
    let (sin, cos) = angle.sin_cos();
    let [u, v, w] = [x, y, z].map(|v| (1. - cos) * v);
    let columns = [
        [cos + u * x, u * y + sin * z, u * z - sin * y],
        [v * x - sin * z, cos + v * y, v * z + sin * x],
        [w * x + sin * y, w * y - sin * x, cos + w * z],
    ];
    // Rotate the identity in the same order as the original three-column product.
    let identity = Matrix::diagonal([1.; 4]);
    let mut matrix = identity;
    let (result, _) = matrix.values.as_chunks_mut::<4>();
    let m = identity.values;
    for (column, [a, b, c]) in result.iter_mut().zip(columns) {
        for row in 0..4 {
            column[row] = m[row] * a + m[row + 4] * b + m[row + 8] * c;
        }
    }
    matrix
}

pub(crate) fn cover_transform(x: f32, y: f32, z: f32, angle: f32) -> Matrix {
    translation(x, y, z).product(&rotation(angle, [0., 1., 0.]))
}

pub(crate) fn star_transform(x: f32, y: f32, angle: f32) -> Matrix {
    translation(x, y, 0.).product(&rotation(angle, [0., 0., 1.]))
}

pub(crate) fn hue_rotation(angle: f32) -> Matrix {
    // The menu normalized the RGB diagonal before passing it to GLM, which
    // normalized it again. The second rounding is visible in the shader.
    let component = 1. / 3_f32.sqrt();
    let square = component * component;
    let unit = component * (1. / (square + square + square).sqrt());
    rotation(angle, [unit; 3])
}

pub(crate) fn neck_transform(height: f32, angle: f32, width: f32, jump: f32) -> Matrix {
    let s = width / 5.;
    let neck = translation(0., 0.5 * height, 0.)
        .product(&rotation(angle, [1., 0., 0.]))
        .product(&scale(s, s, s));
    if jump != 0. {
        translation(0., jump, 0.).product(&neck)
    } else {
        neck
    }
}

pub(crate) fn transforms() -> Transforms {
    let identity = Matrix::diagonal([1.; 4]);
    Transforms {
        current: Matrices {
            projection: identity,
            model_view: identity,
            normal: identity,
            color: identity,
        },
        projections: Vec::new(),
        models: Vec::new(),
        colors: Vec::new(),
    }
}

impl Matrix {
    // Match the exact bytes seen by the shader, including signed zeros.
    fn replace(&mut self, next: Self) -> bool {
        let changed = self.values.map(f32::to_bits) != next.values.map(f32::to_bits);
        *self = next;
        changed
    }
}

impl Transforms {
    /// Each operation still owns a stack level. The return value tells the
    /// driver whether that operation changed the contents of the uniform.
    pub fn push(&mut self, layer: Layer, transform: &Matrix) -> bool {
        let current = &mut self.current;
        match layer {
            Layer::Color => {
                self.colors.push(current.color);
                current.color.replace(current.color.product(transform))
            }
            Layer::Projection | Layer::Frustum => {
                self.projections.push(current.projection);
                current.projection.replace(if layer == Layer::Frustum {
                    *transform
                } else {
                    current.projection.product(transform)
                })
            }
            Layer::Model => {
                self.models.push(current.model_view);
                let next = current.model_view.product(transform);
                current.normal = next;
                current.model_view.replace(next)
            }
        }
    }

    #[cfg(test)]
    fn tint(&mut self, r: f32, g: f32, b: f32, a: f32) -> bool {
        self.push(Layer::Color, &Matrix::diagonal([a * r, a * g, a * b, a]))
    }

    pub fn pop(&mut self, layer: Layer) -> bool {
        let current = &mut self.current;
        match layer {
            Layer::Color => self.colors.pop().is_some_and(|m| current.color.replace(m)),
            Layer::Projection | Layer::Frustum => self
                .projections
                .pop()
                .is_some_and(|m| current.projection.replace(m)),
            Layer::Model => self.models.pop().is_some_and(|m| {
                current.normal = m;
                current.model_view.replace(m)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::projection;

    #[test]
    fn upload_only_changed_uniforms_and_preserve_every_stack_level() {
        let mut scene = transforms();
        let identity = scene.current.color;
        assert!(!scene.tint(1., 1., 1., 1.));
        assert!(scene.tint(1., 1., 1., 0.5));
        assert!(!scene.push(Layer::Color, &identity));
        assert!(!scene.pop(Layer::Color));
        assert_eq!(scene.current.color.values[15], 0.5);
        assert!(scene.pop(Layer::Color));
        assert!(!scene.pop(Layer::Color));
        assert!(scene.colors.is_empty());
        for layer in [Layer::Model, Layer::Projection] {
            assert!(scene.push(layer, &translation(0.1, 0.2, 0.)));
            assert!(!scene.push(layer, &identity));
            assert!(!scene.pop(layer));
            assert!(scene.pop(layer));
            assert!(!scene.pop(layer));
        }
    }

    #[test]
    fn frustum_upload_uses_shader_bits_including_signed_zero_and_nan_payloads() {
        let mut scene = transforms();
        let mut view = scene.current.projection;
        view.values[12] = -0.;
        assert!(scene.push(Layer::Frustum, &view));
        view.values[12] = f32::from_bits(0x7fc00001);
        assert!(scene.push(Layer::Frustum, &view));
        assert!(!scene.push(Layer::Frustum, &view));
        view.values[12] = f32::from_bits(0x7fc00002);
        assert!(scene.push(Layer::Frustum, &view));
        assert!(scene.pop(Layer::Projection));
        assert!(!scene.pop(Layer::Projection));
        assert!(scene.pop(Layer::Frustum));
        assert!(scene.pop(Layer::Projection));
    }

    #[test]
    fn scene_transforms_keep_scaling_local_and_apply_drum_jump_last() {
        let placed = positioned(1., -2., 3., 0.25);
        assert_eq!(&placed.values[12..], &[1., -2., 3., 1.]);
        assert_eq!(placed.values[0], 0.25);
        let neck = neck_transform(0.75, 0., 0.5, 0.125);
        assert_eq!(neck.values[5], 0.1);
        assert_eq!(neck.values[13], 0.5);
        let star = star_transform(0.25, 0.5, std::f32::consts::FRAC_PI_2);
        let cover = cover_transform(0.25, 0.5, 0., std::f32::consts::FRAC_PI_2);
        assert_eq!(star.values[1], 1.);
        assert_eq!(cover.values[2], -1.);
        for matrix in [star, cover] {
            assert_eq!(&matrix.values[12..], &[0.25, 0.5, 0., 1.]);
        }
        let hue = hue_rotation(1.);
        assert_eq!(hue.values[0], hue.values[5]);
        assert_eq!(hue.values[1], hue.values[6]);
        assert_eq!(hue.values[2], hue.values[4]);
    }

    #[test]
    fn centered_frustum_matches_the_signed_zero_in_the_shader_buffer() {
        let centered = projection(0.75, 0., 0., 1.);
        assert_eq!(centered.values[9].to_bits(), 0);
    }

    #[test]
    fn interleaved_transforms_preserve_column_order_and_restore_independent_stacks() {
        let mut scene = transforms();
        let identity = scene.current.model_view.values;
        let mut translate = scene.current.model_view;
        translate.values[12] = 2.;
        translate.values[13] = -3.;
        let scale = Matrix::diagonal([2., 3., 1., 1.]);
        scene.push(Layer::Model, &scale);
        scene.push(Layer::Model, &translate);
        scene.tint(0.5, 0.25, 1., 0.5);
        let view = projection(0.75, 0.25, 0.1, 0.5);
        scene.push(Layer::Frustum, &view);
        scene.push(Layer::Projection, &translate);
        let nested = scene.current.projection;
        scene.push(Layer::Frustum, &scale);
        assert_eq!(scene.current.projection.values, scale.values);
        assert_eq!(&scene.current.model_view.values[12..], &[4., -9., 0., 1.]);
        assert_eq!(scene.current.normal.values, scene.current.model_view.values);
        assert_eq!(
            scene.current.color.values,
            Matrix::diagonal([0.25, 0.125, 0.5, 0.5]).values
        );
        scene.pop(Layer::Model);
        scene.pop(Layer::Color);
        assert_eq!(scene.current.model_view.values, scale.values);
        scene.pop(Layer::Frustum);
        assert_eq!(scene.current.projection.values, nested.values);
        scene.pop(Layer::Projection);
        assert_eq!(scene.current.projection.values, view.values);
        scene.pop(Layer::Frustum);
        scene.pop(Layer::Model);
        for matrix in [
            scene.current.projection,
            scene.current.model_view,
            scene.current.normal,
            scene.current.color,
        ] {
            assert_eq!(matrix.values, identity);
        }
    }
}
