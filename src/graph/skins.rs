//! Construct each display theme in native resource order. The empty image
//! allocates a texture ID without queuing a file, as on the singing screen.
use super::{AssetResult, Text, types::*};
use crate::textures::Ticket;
use std::rc::Rc;

/// A screen image owns its pending request. Cancel the queued work before
/// releasing the last strong reference to the GL upload target.
#[derive(Default)]
pub struct Image {
    _load: Option<Ticket>,
    texture: Option<Rc<Texture>>,
}

impl Image {
    pub(crate) fn as_ref(&self) -> Option<&Texture> {
        self.texture.as_deref()
    }

    pub(crate) fn is_null(&self) -> bool {
        self.texture.is_none()
    }
}

impl std::ops::Deref for Image {
    type Target = Texture;
    fn deref(&self) -> &Self::Target {
        self.as_ref().expect("Missing image")
    }
}

pub(crate) fn load_label(painter: &Painter, file: &str, factor: f32) -> AssetResult<Label> {
    let mut text = super::text(painter.style(file)?, factor);
    Ok(Label {
        dimensions: *text.area(),
        text,
        size: TextSize::default(),
    })
}

impl Painter {
    pub(crate) fn translate(&self, key: &str) -> std::io::Result<String> {
        Ok(crate::settings::translate(key))
    }

    pub(crate) fn settings(&self) -> &'static crate::settings::Registry {
        crate::settings::desktop_settings()
    }

    pub(crate) fn theme_path(&self, name: &str) -> AssetResult<Vec<u8>> {
        Ok(self.settings().theme_path(name)?)
    }

    pub(crate) fn blank_texture(&self) -> Texture {
        Texture::new(self.texture_driver())
    }

    pub(crate) fn image(&self, name: &str) -> AssetResult<Image> {
        if name.is_empty() {
            return Ok(Image {
                texture: Some(Rc::new(self.blank_texture())),
                _load: None,
            });
        }
        self.open_image(&self.theme_path(name)?)
    }

    pub(crate) fn open_image(&self, path: &[u8]) -> AssetResult<Image> {
        self.queue_image(path, None)
    }

    pub(crate) fn theme_image(&self, name: &str, previous: Option<&Image>) -> AssetResult<Image> {
        self.queue_image(&self.theme_path(name)?, previous)
    }

    fn queue_image(&self, path: &[u8], previous: Option<&Image>) -> AssetResult<Image> {
        // Uploads run between frames. Until then either owner can cancel
        // its ticket without affecting the other request or the live pixels.
        let texture = previous
            .and_then(|image| image.texture.clone())
            .unwrap_or_else(|| Rc::new(self.blank_texture()));
        let ticket = Ticket::start(path, &texture)?;
        Ok(Image {
            _load: Some(ticket),
            texture: Some(texture),
        })
    }

    pub(crate) fn text_lod(&self) -> Result<f32, String> {
        self.settings()
            .read("graphic/text_lod", crate::settings::types::Item::decimal)
    }

    pub(crate) fn style(&self, name: &str) -> AssetResult<TextTheme> {
        use crate::logging::{
            record,
            types::{Level, System},
        };
        let path = self.theme_path(name)?;
        let style = crate::xml::read_document(crate::library::native_path(&path)?)
            .and_then(super::theme::label_style)
            .map_err(|error| format!("{error} in {}", String::from_utf8_lossy(&path)))?;
        for color in &style.unknown_colors {
            record(
                System::Image,
                Level::Warning,
                format!("Unknown color: {color}; using magenta to highlight.").as_bytes(),
            );
        }
        Ok(style)
    }

    pub(crate) fn caption(
        &self,
        name: &str,
        comment: &str,
    ) -> std::io::Result<crate::menu::types::Caption> {
        Ok(crate::menu::types::Caption {
            name: self.translate(name)?,
            comment: self.translate(comment)?,
        })
    }

    pub(crate) fn themed(&self, file: &str) -> AssetResult<Label> {
        load_label(self, file, self.text_lod()?)
    }
}

fn score_text(painter: &Painter) -> AssetResult<Box<Text>> {
    let factor = painter.text_lod()?;
    Ok(super::text(painter.style("sing_score_text.svg")?, factor))
}

// Only fixed game captions belong here. Numeric streaks and arbitrary
// popup messages keep their own reusable, single-label texture.
pub(crate) struct FeedbackLabels {
    style: TextTheme,
    factor: f32,
    catalog: usize,
    labels: std::collections::BTreeMap<(&'static str, bool), (String, Box<Text>)>,
}

impl FeedbackLabels {
    pub(super) fn new(style: TextTheme, factor: f32) -> Self {
        Self {
            style,
            factor,
            catalog: crate::settings::message_revision(),
            labels: Default::default(),
        }
    }

    pub(crate) fn new_text(&self) -> Box<Text> {
        super::text(self.style.clone(), self.factor)
    }

    pub(super) fn entry<E>(
        &mut self,
        key: &'static str,
        twice: bool,
        catalog: usize,
        mut translate: impl FnMut(&str) -> Result<String, E>,
    ) -> Result<&mut (String, Box<Text>), E> {
        use std::collections::btree_map::Entry;
        if self.catalog != catalog {
            self.labels.clear();
            self.catalog = catalog;
        }
        Ok(match self.labels.entry((key, twice)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let mut caption = translate(key)?;
                if twice {
                    caption = translate(&caption)?;
                }
                entry.insert((caption, super::text(self.style.clone(), self.factor)))
            }
        })
    }

    pub(crate) fn prepare(
        &mut self,
        painter: &Painter,
        key: &'static str,
        twice: bool,
    ) -> AssetResult<&mut Text> {
        let (caption, label) =
            self.entry(key, twice, crate::settings::message_revision(), |s| {
                painter.translate(s)
            })?;
        // Always call prepare so a failed texture upload can be retried.
        label.prepare(painter, caption.as_bytes())?;
        Ok(label)
    }
}

pub(super) struct SingerLabels {
    scores: Vec<Option<Box<Text>>>,
    pub ranks: FeedbackLabels,
}

pub(super) fn singer_labels(painter: &Painter) -> AssetResult<SingerLabels> {
    let factor = painter.text_lod()?;
    Ok(SingerLabels {
        scores: Vec::new(),
        ranks: FeedbackLabels::new(painter.style("sing_score_text.svg")?, factor),
    })
}

impl SingerLabels {
    pub fn score(&mut self, slot: usize) -> &mut Text {
        if self.scores.len() <= slot {
            self.scores.resize_with(slot + 1, || None);
        }
        self.scores[slot].get_or_insert_with(|| self.ranks.new_text())
    }
}

pub(crate) fn counters(painter: &Painter) -> AssetResult<Counters> {
    Ok(Counters {
        score: score_text(painter)?,
        streak: score_text(painter)?,
    })
}

pub(crate) fn popup_text(painter: &Painter) -> AssetResult<FeedbackLabels> {
    let factor = painter.text_lod()?;
    Ok(FeedbackLabels::new(
        painter.style("sing_popup_text.svg")?,
        factor,
    ))
}

pub(crate) fn result_text(painter: &Painter) -> AssetResult<Box<Text>> {
    Ok(super::text(painter.style("score_txt.svg")?, 1.))
}

impl Label {
    pub(crate) fn draw_bytes(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        bytes: &[u8],
    ) -> Result<(), String> {
        self.size = self.text.label(
            painter,
            window,
            bytes,
            &self.dimensions,
            painter.screen_height(),
        )?;
        Ok(())
    }
}

pub(crate) fn songs_theme(painter: &Painter) -> AssetResult<SongsTheme> {
    let mut theme = SongsTheme {
        bg: painter.image("songs_bg.svg")?,
        song: painter.themed("songs_song.svg")?,
        order: painter.themed("songs_order.svg")?,
        has_hiscore: painter.themed("songs_has_hiscore.svg")?,
        hiscores: painter.themed("songs_hiscores.svg")?,
    };
    theme.order.dimensions.screen_bottom(-0.03);
    Ok(theme)
}

pub(crate) fn sing_theme(painter: &Painter) -> AssetResult<SingTheme> {
    let mut theme = SingTheme {
        bg: painter.image("")?,
        bg_top: painter.image("sing_bg_top.svg")?,
        bg_bottom: painter.image("sing_bg_bottom.svg")?,
        lyrics_now: painter.themed("sing_lyricscurrent.svg")?,
        lyrics_next: painter.themed("sing_lyricsnext.svg")?,
        timer: painter.themed("sing_timetxt.svg")?,
        songinfo: painter.themed("sing-songinfo.svg")?,
    };
    theme
        .lyrics_now
        .text
        .highlight(&painter.style("sing_lyricshighlight.svg")?);
    Ok(theme)
}

pub(crate) fn audio_devices_theme(painter: &Painter) -> AssetResult<AudioDevicesTheme> {
    Ok(AudioDevicesTheme {
        bg: painter.image("audiodevices_bg.svg")?,
        device: painter.themed("mainmenu_comment.svg")?,
        device_bg: painter.image("audiodevices_dev_bg.svg")?,
        comment: painter.themed("mainmenu_comment.svg")?,
        comment_bg: painter.image("mainmenu_comment_bg.svg")?,
        back_h: painter.image("")?,
    })
}

pub(crate) struct IntroTheme {
    pub images: [Image; 4],
    pub bg: Image,
    pub back_h: Image,
    pub options: Box<super::MenuLabels>,
    pub option_selected: Label,
    pub comment: Label,
    pub short_comment: Label,
    #[cfg(feature = "webserver")]
    pub notice: Label,
    #[cfg(feature = "webserver")]
    pub notice_url: String,
    #[cfg(feature = "webserver")]
    pub notice_qr: Option<Texture>,
    pub comment_bg: Image,
    pub short_comment_bg: Image,
}

pub(crate) fn intro_theme(
    painter: &Painter,
    previous: Option<&IntroTheme>,
) -> AssetResult<IntroTheme> {
    let image =
        |name, field: fn(&IntroTheme) -> &Image| painter.theme_image(name, previous.map(field));
    Ok(IntroTheme {
        // Decode the visible settings page before the main menu icons.
        bg: image("intro_bg.svg", |t| &t.bg)?,
        back_h: image("mainmenu_back_highlight.svg", |t| &t.back_h)?,
        comment_bg: image("mainmenu_comment_bg.svg", |t| &t.comment_bg)?,
        short_comment_bg: image("mainmenu_scomment_bg.svg", |t| &t.short_comment_bg)?,
        images: [
            image("intro_sing.svg", |t| &t.images[0])?,
            image("intro_practice.svg", |t| &t.images[1])?,
            image("intro_configure.svg", |t| &t.images[2])?,
            image("intro_quit.svg", |t| &t.images[3])?,
        ],
        options: super::menu_labels(false),
        option_selected: painter.themed("mainmenu_option_selected.svg")?,
        comment: painter.themed("mainmenu_comment.svg")?,
        short_comment: painter.themed("mainmenu_short_comment.svg")?,
        #[cfg(feature = "webserver")]
        notice: painter.themed("intro_webserver_notice.svg")?,
        #[cfg(feature = "webserver")]
        notice_url: String::new(),
        #[cfg(feature = "webserver")]
        notice_qr: None,
    })
}

pub(crate) fn instrument_menu_theme(painter: &Painter) -> AssetResult<InstrumentMenuTheme> {
    let mut theme = InstrumentMenuTheme {
        bg: painter.image("instrumentmenu_bg.svg")?,
        back_h: painter.image("instrumentmenu_back_highlight.svg")?,
        options: super::menu_labels(true),
        option_selected: painter.themed("instrumentmenu_option_selected.svg")?,
        comment: painter.themed("instrumentmenu_comment.svg")?,
    };
    theme.comment.text.set_align(Align::Center);
    Ok(theme)
}

pub(crate) fn playlist_screen_theme(painter: &Painter) -> AssetResult<PlaylistScreenTheme> {
    Ok(PlaylistScreenTheme {
        bg: painter.image("songs_bg.svg")?,
        options: super::menu_labels(false),
        option_selected: painter.themed("mainmenu_option_selected.svg")?,
        time_selected: painter.themed("mainmenu_option_selected.svg")?,
        comment: painter.themed("mainmenu_comment.svg")?,
        short_comment: painter.themed("mainmenu_short_comment.svg")?,
        comment_bg: painter.image("mainmenu_comment_bg.svg")?,
        short_comment_bg: painter.image("mainmenu_scomment_bg.svg")?,
    })
}

#[test]
fn score_labels_are_per_microphone_and_ranks_are_per_caption() {
    let mut labels = SingerLabels {
        scores: Vec::new(),
        ranks: FeedbackLabels::new(TextTheme::default(), 1.),
    };
    for slot in 0..crate::playback::MAX_ANALYZERS {
        labels.score(slot).area().x = slot as f32;
    }
    for slot in 0..crate::playback::MAX_ANALYZERS {
        assert_eq!(labels.score(slot).area().x, slot as f32);
    }
    fn rank<'a>(labels: &'a mut SingerLabels, key: &'static str) -> &'a mut Text {
        &mut labels
            .ranks
            .entry(key, false, 1, |s| Ok::<_, ()>(s.to_owned()))
            .unwrap()
            .1
    }
    rank(&mut labels, "Good").area().x = 0.25;
    rank(&mut labels, "Perfect").area().x = -0.5;
    assert_eq!(rank(&mut labels, "Good").area().x, 0.25);
    assert_eq!(labels.ranks.labels.len(), 2);
}
