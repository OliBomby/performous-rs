//! Theme colors use linear RGB with a separate, unmodified alpha channel.
#[derive(Clone, Copy, Debug)]
pub struct Color {
    pub channels: [f32; 4],
    pub known: bool,
}

impl Color {
    pub const fn rgb(red: f32, green: f32, blue: f32) -> Self {
        Self::rgba(red, green, blue, 1.)
    }

    pub const fn rgba(red: f32, green: f32, blue: f32, alpha: f32) -> Self {
        Self {
            channels: [red, green, blue, alpha],
            known: true,
        }
    }

    pub const fn alpha(alpha: f32) -> Self {
        Self::rgba(1., 1., 1., alpha)
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::alpha(1.)
    }
}

impl PartialEq for Color {
    // An unknown name renders identically to an explicit magenta.
    fn eq(&self, other: &Self) -> bool {
        self.channels == other.channels
    }
}

fn linear(component: u8) -> f32 {
    let c = f32::from(component) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn hex(mut text: &str) -> Option<[u8; 4]> {
    let mut rgba = [0, 0, 0, 255];
    for (i, c) in rgba.iter_mut().enumerate() {
        text = text.trim_ascii_start();
        let count = text.bytes().take(2).take_while(u8::is_ascii_hexdigit).count();
        if count == 0 {
            if i == 3 {
                break;
            }
            return None;
        }
        *c = u8::from_str_radix(&text[..count], 16).ok()?;
        text = &text[count..];
    }
    Some(rgba)
}

pub fn color(name: &str) -> Color {
    let value: u32 = match name {
        "maroon" => 0x800000ff,
        "red" => 0xff0000ff,
        "green" => 0x008000ff,
        "lime" => 0x00ff00ff,
        "navy" => 0x000080ff,
        "blue" => 0x0000ffff,
        "purple" => 0x800080ff,
        "fuchsia" => 0xff00ffff,
        "olive" => 0x808000ff,
        "yellow" => 0xffff00ff,
        "teal" => 0x008080ff,
        "aqua" => 0x00ffffff,
        "white" => 0xffffffff,
        "none" => 0,
        "black" => 0x000000ff,
        "gray" => 0x808080ff,
        "silver" => 0xc0c0c0ff,
        _ => match name.strip_prefix('#').and_then(hex) {
            Some(bytes) => u32::from_be_bytes(bytes),
            None => {
                return Color {
                    known: false,
                    ..Color::rgb(1., 0., 1.)
                };
            }
        },
    };
    let [r, g, b, a] = value.to_be_bytes();
    Color::rgba(linear(r), linear(g), linear(b), f32::from(a) / 255.0)
}
