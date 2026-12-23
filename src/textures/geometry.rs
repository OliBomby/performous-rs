//! Layout in virtual screen units and the four vertices uploaded for each
//! textured triangle strip. Preserve the order of the original f32 operations.
use super::types::{Vertex, Wrap};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Anchor {
    Center,
    Start,
    End,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Sizing {
    Width,
    Height,
    Inside,
    Outside,
    Stretch,
}
#[derive(Debug, Copy, Clone)]
pub struct Layout {
    pub aspect: f32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub horizontal: Anchor,
    pub vertical: Anchor,
    pub screen: Anchor,
}
#[derive(Debug, Copy, Clone)]
pub struct Uv {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Direction {
    Horizontal,
    Vertical,
    Circular,
}
#[derive(Debug, Copy, Clone)]
pub struct Gauge {
    pub direction: Direction,
    pub begin: f32,
    pub end: f32,
    pub sliding: bool,
}
pub struct Fill {
    pub x: f32,
    pub y: f32,
    pub uv: Uv,
}
#[derive(Debug)]
pub struct Quad {
    pub vertices: [Vertex; 4],
    pub wrap: Wrap,
}

impl Uv {
    pub(crate) const FULL: Self = Self {
        left: 0.,
        top: 0.,
        right: 1.,
        bottom: 1.,
    };
}

/// Expand independent four-vertex strips into one triangle list. The second
/// triangle reverses the shared edge and keeps the final provoking vertex.
pub(crate) fn append_quad(out: &mut Vec<Vertex>, [a, b, c, d]: [Vertex; 4]) {
    out.extend_from_slice(&[a, b, c, c, b, d]);
}

impl Vertex {
    pub(crate) fn flat(x: f32, y: f32, u: f32, v: f32) -> Self {
        Self {
            position: [x, y, 0.],
            uv: [u, v],
            normal: [0.; 3],
            color: [1.; 4],
        }
    }
}

/// Solid fills sample a single texel. The loading bar passes its lower
/// edge first, which also preserves the winding of the original strip.
pub fn solid(left: f32, top: f32, right: f32, bottom: f32) -> Quad {
    Quad {
        vertices: [
            Vertex::flat(left, top, 0., 0.),
            Vertex::flat(right, top, 0., 0.),
            Vertex::flat(left, bottom, 0., 0.),
            Vertex::flat(right, bottom, 0., 0.),
        ],
        wrap: Wrap::Clamp,
    }
}

/// The eight song icons share a horizontal atlas and use column-first strips.
pub fn song_icon(sprite: u8, left: f32, top: f32, right: f32, bottom: f32) -> Quad {
    let u = (f32::from(sprite) - 1.) / 8.;
    let end = f32::from(sprite) / 8.;
    Quad {
        vertices: [
            Vertex::flat(left, top, u, 0.),
            Vertex::flat(left, bottom, u, 1.),
            Vertex::flat(right, top, end, 0.),
            Vertex::flat(right, bottom, end, 1.),
        ],
        wrap: Wrap::Clamp,
    }
}

impl Default for Layout {
    fn default() -> Self {
        layout(0.)
    }
}

pub fn layout(aspect: f32) -> Layout {
    Layout {
        aspect,
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
        horizontal: Anchor::Center,
        vertical: Anchor::Center,
        screen: Anchor::Center,
    }
}

/// A fresh, centered strip for one lyric fragment or staff element.
pub(crate) fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Layout {
    Layout {
        x,
        y,
        width,
        height,
        ..layout(width / height)
    }
}

impl Layout {
    // Changing the local vertical alignment preserves the screen anchor.
    // Only the screen_* operations select a different coordinate origin.
    pub fn left_at(&mut self, x: f32) -> &mut Self {
        self.x = x;
        self.horizontal = Anchor::Start;
        self
    }

    pub fn middle(&mut self, x: f32) -> &mut Self {
        self.x = x;
        self.horizontal = Anchor::Center;
        self
    }

    pub fn right_at(&mut self, x: f32) -> &mut Self {
        self.x = x;
        self.horizontal = Anchor::End;
        self
    }

    pub fn top_at(&mut self, y: f32) -> &mut Self {
        self.y = y;
        self.vertical = Anchor::Start;
        self
    }

    pub fn center(&mut self, y: f32) -> &mut Self {
        self.y = y;
        self.vertical = Anchor::Center;
        self
    }

    pub fn bottom_at(&mut self, y: f32) -> &mut Self {
        self.y = y;
        self.vertical = Anchor::End;
        self
    }

    pub fn screen_top(&mut self, y: f32) -> &mut Self {
        self.screen = Anchor::Start;
        self.top_at(y);
        self
    }

    pub fn screen_center(&mut self, y: f32) -> &mut Self {
        self.screen = Anchor::Center;
        self.center(y);
        self
    }

    pub fn screen_bottom(&mut self, y: f32) -> &mut Self {
        self.screen = Anchor::End;
        self.bottom_at(y);
        self
    }

    pub fn centered(&mut self, x: f32, y: f32) -> &mut Self {
        self.middle(x).center(y);
        self
    }

    pub fn shift(&mut self, x: f32, y: f32) -> &mut Self {
        self.x += x;
        self.y += y;
        self
    }

    pub fn fixed_width(&mut self, width: f32) -> &mut Self {
        self.resize(Sizing::Width, width, 0.);
        self
    }

    pub fn fixed_height(&mut self, height: f32) -> &mut Self {
        self.resize(Sizing::Height, 0., height);
        self
    }

    pub fn stretch(&mut self, width: f32, height: f32) -> &mut Self {
        self.resize(Sizing::Stretch, width, height);
        self
    }

    pub fn fit_inside(&mut self, width: f32, height: f32) -> &mut Self {
        self.resize(Sizing::Inside, width, height);
        self
    }

    pub(crate) fn right_edge(&self) -> f32 {
        self.left() + self.width
    }

    pub fn center_x(&self) -> f32 {
        self.left() + 0.5 * self.width
    }

    pub(crate) fn bottom_edge(&self, virtual_height: f32) -> f32 {
        self.top(virtual_height) + self.height
    }

    pub fn center_y(&self, virtual_height: f32) -> f32 {
        self.top(virtual_height) + 0.5 * self.height
    }

    pub fn resize(&mut self, sizing: Sizing, width: f32, height: f32) {
        let by_height = match sizing {
            Sizing::Height => true,
            Sizing::Inside => width / height > self.aspect,
            Sizing::Outside => {
                (width / height).partial_cmp(&self.aspect) != Some(std::cmp::Ordering::Greater)
            }
            Sizing::Stretch => {
                self.aspect = width / height;
                self.width = width;
                self.height = height;
                return;
            }
            Sizing::Width => false,
        };
        if by_height {
            self.width = height * self.aspect;
            self.height = height;
        } else {
            self.width = width;
            self.height = width / self.aspect;
        }
    }

    pub fn left(&self) -> f32 {
        match self.horizontal {
            Anchor::Start => self.x,
            Anchor::End => self.x - self.width,
            Anchor::Center => self.x - 0.5 * self.width,
        }
    }

    pub fn top(&self, virtual_height: f32) -> f32 {
        let screen = match self.screen {
            Anchor::Start => -0.5 * virtual_height,
            Anchor::End => 0.5 * virtual_height,
            Anchor::Center => 0.,
        };
        let y = screen + self.y;
        match self.vertical {
            Anchor::Start => y,
            Anchor::End => y - self.height,
            Anchor::Center => y - 0.5 * self.height,
        }
    }

    pub fn quad(&self, virtual_height: f32, uv: Uv, cropped: bool, matrix: &[f32]) -> Quad {
        let mut x = self.left();
        let mut y = self.top(virtual_height);
        let mut width = self.width;
        let mut height = self.height;
        if cropped {
            x += uv.left * width;
            y += uv.top * height;
            width *= uv.right - uv.left;
            height *= uv.bottom - uv.top;
        }
        let vertex = |x: f32, y: f32, u: f32, v: f32| {
            let position = if let [a, b, c, d, e, f, g, h, i] = matrix {
                [a * x + d * y + g, b * x + e * y + h, c * x + f * y + i]
            } else {
                [x, y, 0.]
            };
            Vertex {
                position,
                uv: [u, v],
                normal: [0.; 3],
                color: [1.; 4],
            }
        };
        let right = x + width;
        let bottom = y + height;
        Quad {
            vertices: [
                vertex(x, y, uv.left, uv.top),
                vertex(right, y, uv.right, uv.top),
                vertex(x, bottom, uv.left, uv.bottom),
                vertex(right, bottom, uv.right, uv.bottom),
            ],
            wrap: if [uv.left, uv.top, uv.right, uv.bottom]
                .iter()
                .any(|&v| v < 0. || v > 1.)
            {
                Wrap::Repeat
            } else {
                Wrap::Clamp
            },
        }
    }
}

impl Gauge {
    pub fn fill(&self, value: f32, width: f32, height: f32) -> Result<Fill, &'static str> {
        let value = value.clamp(0.0, 1.0);
        let scale = 1.0 - self.begin - self.end;
        let offset = (1.0 - value) * scale;
        let mut fill = Fill {
            x: 0.,
            y: 0.,
            uv: Uv {
                left: 0.,
                top: 0.,
                right: 1.,
                bottom: 1.,
            },
        };
        match self.direction {
            Direction::Horizontal if self.sliding => {
                fill.x = -offset * width;
                fill.uv.left = self.begin + offset;
            }
            Direction::Horizontal => {
                fill.uv.left = self.begin;
                fill.uv.right = self.begin + value * scale;
            }
            Direction::Vertical if self.sliding => {
                fill.y = offset * height;
                fill.uv.bottom = 1.0 - self.begin - offset;
            }
            Direction::Vertical => {
                fill.uv.bottom = 1.0 - self.begin;
                fill.uv.top = fill.uv.bottom - value * scale;
            }
            Direction::Circular => return Err("ProgressBar::draw(): CIRCULAR not implemented yet"),
        }
        Ok(fill)
    }
}
