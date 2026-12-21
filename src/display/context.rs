//! SDL2 context requests, window creation and full-resolution anaglyph passes.
//! Attribute and flag values are checked against the SDL2 bindings.
use super::{Eye, channels, ffi::*, place};
use crate::textures::ffi::{Anchor, Layout, Uv};

#[cfg(feature = "desktop-sdl")]
const _: () = {
    use sdl2::sys::{
        SDL_GLattr::*, SDL_GLcontextReleaseFlag::*, SDL_GLprofile::*, SDL_WINDOWPOS_UNDEFINED_MASK,
        SDL_WindowFlags::*,
    };
    assert!(SDL_GL_ACCELERATED_VISUAL as u32 == 15);
    assert!(SDL_GL_CONTEXT_MAJOR_VERSION as u32 == 17 && SDL_GL_CONTEXT_MINOR_VERSION as u32 == 18);
    assert!(SDL_GL_CONTEXT_PROFILE_MASK as u32 == 21 && SDL_GL_CONTEXT_PROFILE_CORE as u32 == 1);
    assert!(
        SDL_GL_CONTEXT_RELEASE_BEHAVIOR as u32 == 24
            && SDL_GL_CONTEXT_RELEASE_BEHAVIOR_FLUSH as u32 == 1
    );
    assert!(SDL_GL_RED_SIZE as u32 == 0 && SDL_GL_GREEN_SIZE as u32 == 1);
    assert!(SDL_GL_BLUE_SIZE as u32 == 2 && SDL_GL_ALPHA_SIZE as u32 == 3);
    assert!(
        SDL_GL_BUFFER_SIZE as u32 == 4
            && SDL_GL_DOUBLEBUFFER as u32 == 5
            && SDL_GL_DEPTH_SIZE as u32 == 6
    );
    assert!(
        SDL_WINDOW_OPENGL as u32 == 2
            && SDL_WINDOW_HIDDEN as u32 == 8
            && SDL_WINDOW_RESIZABLE as u32 == 32
    );
    assert!(
        SDL_WINDOW_ALLOW_HIGHDPI as u32 == 0x2000 && SDL_WINDOWPOS_UNDEFINED_MASK == 0x1fff0000
    );
};

#[derive(Debug, Copy, Clone)]
pub struct GlAttribute {
    pub id: u32,
    pub value: i32,
    pub label: &'static str,
}

pub struct Context {
    pub attributes: &'static [GlAttribute; 12],
    pub flags: u32,
    pub min_width: i32,
    pub min_height: i32,
    pub version: i32,
}

const fn request(id: u32, value: i32, label: &'static str) -> GlAttribute {
    GlAttribute { id, value, label }
}

pub fn context(high_dpi: bool) -> Context {
    const OPENGL: u32 = 0x02;
    const HIDDEN: u32 = 0x08;
    const RESIZABLE: u32 = 0x20;
    const HIGH_DPI: u32 = 0x2000;
    const ATTRIBUTES: [GlAttribute; 12] = [
        request(15, 1, "SDL_GL_ACCELERATED_VISUAL"),
        request(17, 3, "SDL_GL_CONTEXT_MAJOR_VERSION"),
        request(18, 3, "SDL_GL_CONTEXT_MINOR_VERSION"),
        request(21, 1, "SDL_GL_CONTEXT_PROFILE_MASK"),
        request(24, 1, "SDL_GL_CONTEXT_RELEASE_BEHAVIOR"),
        request(0, 8, "SDL_GL_RED_SIZE"),
        request(1, 8, "SDL_GL_GREEN_SIZE"),
        request(2, 8, "SDL_GL_BLUE_SIZE"),
        request(3, 8, "SDL_GL_ALPHA_SIZE"),
        request(4, 32, "SDL_GL_BUFFER_SIZE"),
        request(6, 24, "SDL_GL_DEPTH_SIZE"),
        request(5, 1, "SDL_GL_DOUBLEBUFFER"),
    ];
    Context {
        attributes: &ATTRIBUTES,
        flags: HIDDEN | RESIZABLE | OPENGL | if high_dpi { HIGH_DPI } else { 0 },
        min_width: 640,
        min_height: 360,
        version: 33,
    }
}

pub fn window_placement(monitors: &[Rect], requested: Rect) -> Result<Placement, &'static str> {
    const UNDEFINED: i32 = 0x1fff0000;
    let mut placed = place(monitors, requested)?;
    // Zero after fitting selects SDL's default on that axis only.
    for axis in [&mut placed.window.x, &mut placed.window.y] {
        if *axis == 0 {
            *axis = UNDEFINED;
        }
    }
    Ok(placed)
}

pub fn composite_eye(mode: u32, right: bool, buffer: Extent) -> Eye {
    // Match fixedWidth(1) rounding before offsetting the two halves.
    let aspect = buffer.width / buffer.height;
    let height = 1. / aspect;
    let layout = Layout {
        aspect,
        x: 0.,
        y: if right { -0.25 } else { 0.25 } * height,
        width: 1.,
        height,
        horizontal: Anchor::Center,
        vertical: Anchor::Center,
        screen: Anchor::Center,
    };
    let flipped = Uv {
        left: 0.,
        top: 1.,
        right: 1.,
        bottom: 0.,
    };
    Eye {
        matrix: channels(mode, right),
        quad: layout.quad(0., flipped, false, &[]),
        additive: right,
    }
}
