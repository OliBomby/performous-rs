//! Main menu and configuration. Width follows the visible titles from the
//! previous frame. A selected value does not contribute to the width.
use super::{
    Intro, rotation,
    types::{Item, ItemKind, Layout, Row},
};
use crate::graph::Image;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

enum Title<'a> {
    Key(&'a str),
    Value(&'a Item),
}

struct Choice<'a> {
    title: Title<'a>,
    opacity: f32,
    value: Option<&'a Item>,
}

trait View {
    fn header(
        &mut self,
        picture: Option<usize>,
        comment: &str,
        help: bool,
        width: f32,
    ) -> Result<()>;
    fn row(&mut self, list: &Layout, row: &Row, choice: Choice<'_>) -> Result<f32>;
}

impl Intro {
    fn visit(&self, view: &mut impl View) -> Result<f32> {
        let items = self.items();
        let current = items.get(self.selected()).ok_or("Missing intro item")?;
        let setting = |row: &super::types::IntroItem| {
            (row.kind == ItemKind::Setting)
                .then(|| {
                    self.bindings
                        .get(row.binding)
                        .map(|(_, value)| value.get())
                        .ok_or("Missing intro setting")
                })
                .transpose()
        };
        match setting(current)? {
            Some(item) => view.header(None, &item.long_desc, self.level() > 0, self.width)?,
            None => view.header(
                Some(current.image),
                &current.caption.comment,
                self.level() > 0,
                self.width,
            )?,
        }
        let list = self.list();
        let mut width = 0_f32;
        for row in &list.rows[..list.count] {
            let item = &items[row.index];
            let binding = setting(item)?;
            let value = binding.as_deref();
            let active = item.enabled && value.is_none_or(|v| v.adjustable());
            let title = match value {
                Some(v) if v.short_desc.is_empty() => Title::Value(v),
                Some(v) => Title::Key(&v.short_desc),
                None => Title::Key(&item.caption.name),
            };
            let measured = view.row(
                &list,
                row,
                Choice {
                    title,
                    opacity: if active { 1. } else { 0.5 },
                    value: value.filter(|_| row.selected),
                },
            )?;
            width = width.max(measured + 2. * list.margin);
        }
        Ok(width)
    }
}

use super::types::{DrawState, Labels, Painter};
use crate::graph::IntroTheme;
use crate::{
    display::{self, types::Layer},
    textures::layout,
};

#[cfg(feature = "webserver")]
fn qr_texture(painter: &Painter, url: &str) -> Result<Option<crate::textures::Texture>> {
    use qrcodegen::{QrCode, QrCodeEcc};

    let Ok(code) = QrCode::encode_text(url, QrCodeEcc::Medium) else {
        // A URL over the encoder's capacity can still be displayed as text.
        return Ok(None);
    };
    // get_module returns white outside the code. Leave a four-module
    // quiet zone on every side, independent of the menu background.
    // Give each module several texels so filtering cannot blur it away.
    const SCALE: i32 = 6;
    let side = (code.size() + 8) * SCALE;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let value = if code.get_module(x / SCALE - 4, y / SCALE - 4) {
                0
            } else {
                255
            };
            pixels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let raster = crate::textures::types::Raster {
        pixels,
        width: side as u32,
        height: side as u32,
        aspect: 1.,
        ..Default::default()
    };
    let texture = painter.blank_texture();
    Ok(texture.upload(&raster, false, 0)?.then_some(texture))
}

struct MenuView<'a> {
    painter: &'a Painter,
    window: &'a mut DrawState,
    labels: &'a Labels,
    images: &'a [Image; 4],
    theme: &'a mut IntroTheme,
    highlight: crate::textures::types::Layout,
}

impl Intro {
    pub fn open(&mut self, audio: &crate::devices::Session, painter: &Painter) -> Result<bool> {
        let settings = painter.settings();
        audio.menu_music(settings)?;
        let warn = self.start(audio.inputs().playback());
        self.load_pictures(painter)?;
        self.bind(super::intro::root_captions(), settings.menus(), settings);
        Ok(warn)
    }

    fn load_pictures(&mut self, painter: &Painter) -> Result<()> {
        self.images = Some([
            painter.image("intro_sing.svg")?,
            painter.image("intro_practice.svg")?,
            painter.image("intro_configure.svg")?,
            painter.image("intro_quit.svg")?,
        ]);
        Ok(())
    }

    pub(crate) fn reload(&mut self, painter: &Painter) -> Result<()> {
        self.theme = Some(Box::new(crate::graph::intro_theme(painter)?));
        Ok(())
    }

    #[cfg(feature = "webserver")]
    pub(crate) fn draw_notice(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        text: &[u8],
        url: Option<&str>,
    ) -> Result<()> {
        let main_menu = self.level() == 0;
        let theme = self.theme.as_mut().ok_or("Missing intro theme")?;
        let label = &mut theme.notice;
        let Some(url) = url.filter(|_| main_menu) else {
            return Ok(label.draw_bytes(painter, window, text)?);
        };
        if theme.notice_url != url {
            theme.notice_qr = qr_texture(painter, url)?;
            url.clone_into(&mut theme.notice_url);
        }
        let Some(qr) = &theme.notice_qr else {
            return Ok(label.draw_bytes(painter, window, text)?);
        };

        // Keep the theme's text anchor where possible. Reserve room for
        // the code on the right and the menu description at the bottom.
        const SIZE: f32 = 0.12;
        const GAP: f32 = 0.015;
        let height = painter.screen_height();
        let y = label
            .dimensions
            .top(height)
            .min(height * 0.5 - 0.055 - SIZE * 0.5);
        label.text.prepare(painter, text)?;
        let area = label.text.area().fit_inside(0.34, 0.06);
        let x = label.dimensions.left().clamp(
            -0.48 + GAP + area.width * 0.5,
            0.48 - SIZE - GAP - area.width * 0.5,
        );
        area.centered(x, y);
        let mut code = layout(1.);
        code.fixed_width(SIZE)
            .left_at(area.right_edge() + GAP)
            .center(y);
        let mut backdrop = crate::textures::solid(
            area.left() - GAP,
            y - SIZE * 0.5,
            code.left(),
            y + SIZE * 0.5,
        );
        for vertex in &mut backdrop.vertices {
            vertex.color = [0., 0., 0., 0.55];
        }
        painter.blend(window, crate::textures::types::Blend::Alpha);
        painter.solid_strip(window, &backdrop.vertices)?;
        label.text.draw_simple(painter, window)?;
        painter.image_at(window, qr, &code)?;
        Ok(())
    }

    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        labels: &Labels,
        ticks: u32,
    ) -> Result<()> {
        // Keep the theme across failed draws as well as successful ones.
        let mut theme = self.theme.take().ok_or("Missing intro theme")?;
        let result = self.paint_page(painter, window, &mut theme, labels, ticks);
        self.theme = Some(theme);
        result
    }

    fn paint_page(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        theme: &mut IntroTheme,
        labels: &Labels,
        ticks: u32,
    ) -> Result<()> {
        let hue = display::hue_rotation(rotation(ticks));
        painter.transformed(window, Layer::Color, &hue, |window| {
            painter.image_at(window, &theme.bg, &painter.area(&theme.bg))
        })?;
        let images = self.images.as_ref().ok_or("Missing intro pictures")?;
        self.width = self.visit(&mut MenuView {
            painter,
            window,
            labels,
            images,
            highlight: painter.area(&theme.back_h),
            theme,
        })?;
        Ok(())
    }
}

impl View for MenuView<'_> {
    fn header(
        &mut self,
        picture: Option<usize>,
        comment: &str,
        help: bool,
        width: f32,
    ) -> Result<()> {
        let painter = self.painter;
        let theme = &mut self.theme;
        if let Some(index) = picture {
            let image = self.images.get(index).ok_or("Missing intro picture")?;
            painter.image_at(self.window, image, &painter.area(image))?;
        }
        let mut area = painter.area(&theme.comment_bg);
        area.center(0.).screen_bottom(-0.01);
        painter.image_at(self.window, &theme.comment_bg, &area)?;
        theme
            .comment
            .dimensions
            .left_at(-0.48)
            .screen_bottom(-0.028);
        theme
            .comment
            .draw_bytes(painter, self.window, painter.translate(comment)?.as_bytes())?;
        if help {
            // The help panel also uses the previous frame's text extent.
            let mut area = painter.area(&theme.short_comment_bg);
            area.stretch(theme.short_comment.size.width + 0.065, 0.025)
                .left_at(-0.54)
                .screen_bottom(-0.054);
            painter.image_at(self.window, &theme.short_comment_bg, &area)?;
            theme
                .short_comment
                .dimensions
                .left_at(-0.48)
                .screen_bottom(-0.067);
            let text = painter.translate("Ctrl + S to save, Ctrl + R to reset defaults")?;
            theme
                .short_comment
                .draw_bytes(painter, self.window, text.as_bytes())?;
        }
        self.highlight.stretch(width, 0.038);
        Ok(())
    }

    fn row(&mut self, list: &Layout, row: &Row, choice: Choice<'_>) -> Result<f32> {
        let painter = self.painter;
        let theme = &mut self.theme;
        painter.alpha(self.window, list.alpha, |window| {
            if row.selected {
                let mut area = self.highlight;
                area.left_at(list.x - list.margin).center(list.highlight);
                painter.image_at(window, &theme.back_h, &area)?;
            }
            let width = painter.alpha(window, choice.opacity, |window| -> Result<f32> {
                let title = match choice.title {
                    Title::Key(key) => painter.translate(key)?.into_bytes(),
                    Title::Value(item) => item.menu_label(self.labels)?,
                };
                if row.selected {
                    theme
                        .option_selected
                        .dimensions
                        .left_at(list.x)
                        .center(row.y);
                    theme.option_selected.draw_bytes(painter, window, &title)?;
                    Ok(theme.option_selected.size.width)
                } else {
                    let mut area = layout(0.);
                    area.left_at(list.x).center(row.y);
                    Ok(theme.options.draw_option(
                        painter,
                        window,
                        &title,
                        &area,
                        painter.screen_height(),
                    )?)
                }
            })?;
            if let Some(item) = choice.value {
                theme
                    .option_selected
                    .dimensions
                    .left_at(list.x + list.margin)
                    .center(list.value_y);
                let mut value = item.menu_label(self.labels)?;
                value.splice(..0, *b"<  ");
                value.extend_from_slice(b"  >");
                theme.option_selected.draw_bytes(painter, window, &value)?;
            }
            Ok(width)
        })
    }
}

#[test]
fn previous_title_widths_and_disabled_settings() {
    use super::types::NavButton as B;
    use crate::settings::Binding;
    use crate::settings::types::Menu;

    #[derive(Default)]
    struct Capture {
        widths: Vec<f32>,
        pictures: usize,
        hints: usize,
        highlights: usize,
        values: usize,
    }
    impl View for Capture {
        fn header(
            &mut self,
            picture: Option<usize>,
            comment: &str,
            help: bool,
            width: f32,
        ) -> Result<()> {
            self.widths.push(width);
            self.pictures += usize::from(picture.is_some());
            self.hints += usize::from(help);
            if self.hints == 2 {
                assert_eq!(comment, "Audio output");
            }
            Ok(())
        }
        fn row(&mut self, list: &Layout, row: &Row, choice: Choice<'_>) -> Result<f32> {
            self.highlights += usize::from(row.selected);
            if self.hints == 2 {
                let disabled = row.index == 0;
                match choice.title {
                    Title::Key(title) => assert_eq!(title, "Backend"),
                    Title::Value(item) => assert_eq!(item.name, "game/language"),
                }
                assert_eq!(choice.opacity, if disabled { 0.5 } else { 1. });
            }
            if let Some(item) = choice.value {
                assert!(row.selected);
                assert_eq!(item.name, "audio/backend");
                assert!((list.x + list.margin + 0.32).abs() < 1e-6);
                self.values += 1;
            }
            Ok(if row.selected { 0.1 } else { 0.3 })
        }
    }

    let mut intro = super::intro();
    let mut backend = crate::settings::blank_item("option_list");
    backend.name = "audio/backend".into();
    backend.short_desc = "Backend".into();
    backend.long_desc = "Audio output".into();
    let language = Item {
        name: "game/language".into(),
        ..Default::default()
    };
    let section = Menu {
        items: vec![backend.name.clone(), language.name.clone()],
        ..Default::default()
    };
    let keys = intro.configure(Default::default(), &[section]);
    intro.bindings = keys
        .into_iter()
        .zip([Binding::new(backend), Binding::new(language)])
        .collect();

    let mut capture = Capture::default();
    intro.width = intro.visit(&mut capture).unwrap();
    intro.handle(B::Down);
    intro.handle(B::Down);
    intro.handle(B::Start);
    intro.width = intro.visit(&mut capture).unwrap();
    intro.handle(B::Start);
    intro.width = intro.visit(&mut capture).unwrap();
    assert_eq!(capture.widths, [0., 0.36, 0.16]);
    assert_eq!(
        (
            capture.pictures,
            capture.hints,
            capture.highlights,
            capture.values
        ),
        (2, 2, 3, 1)
    );
}
