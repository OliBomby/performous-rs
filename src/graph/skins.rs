//! Construct each display theme in native resource order. The empty image
//! allocates a texture ID without queuing a file, as on the singing screen.
use super::{AssetResult, Text, ffi::*};
use crate::textures::Ticket;
use cxx::SharedPtr;
use std::pin::Pin;

/// A screen image owns its pending request. Cancel the queued work before
/// releasing the last strong reference to the GL upload target.
pub struct Image {
    _load: Option<Ticket>,
    texture: SharedPtr<Texture>,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            _load: None,
            texture: SharedPtr::null(),
        }
    }
}

impl Image {
    pub(crate) fn as_ref(&self) -> Option<&Texture> {
        self.texture.as_ref()
    }

    pub(crate) fn is_null(&self) -> bool {
        self.texture.is_null()
    }

    pub(crate) fn set_area(&self, painter: &Painter, area: &Layout) -> Result<(), cxx::Exception> {
        painter.set_area(&self.texture, area)
    }
}

impl std::ops::Deref for Image {
    type Target = Texture;
    fn deref(&self) -> &Self::Target {
        &self.texture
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
    pub(crate) fn settings(&self) -> &'static crate::settings::Registry {
        crate::settings::desktop_settings()
    }

    pub(crate) fn theme_path(&self, name: &str) -> AssetResult<Vec<u8>> {
        Ok(self.settings().theme_path(name)?)
    }

    pub(crate) fn image(&self, name: &str) -> AssetResult<Image> {
        if name.is_empty() {
            return Ok(Image {
                texture: self.blank_texture()?,
                _load: None,
            });
        }
        self.open_image(&self.theme_path(name)?)
    }

    pub(crate) fn open_image(&self, path: &[u8]) -> AssetResult<Image> {
        let texture = self.blank_texture()?;
        let ticket = Ticket::start(path, &self.upload_target(&texture))?;
        Ok(Image {
            _load: Some(ticket),
            texture,
        })
    }

    pub(crate) fn text_lod(&self) -> Result<f32, String> {
        self.settings()
            .read("graphic/text_lod", crate::settings::ffi::Item::decimal)
    }

    pub(crate) fn style(&self, name: &str) -> AssetResult<TextTheme> {
        use crate::logging::{
            ffi::{Level, System},
            record,
        };
        let path = self.theme_path(name)?;
        let style = crate::xml::read_document(&path, self.codecs())
            .and_then(|xml| super::text_theme(&xml))
            .map_err(|error| format!("{error} in {}", String::from_utf8_lossy(&path)))?;
        for color in &style.unknown_colors {
            record(
                System::IMAGE,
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
    ) -> Result<crate::menu::ffi::Caption, cxx::Exception> {
        Ok(crate::menu::ffi::Caption {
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

pub(super) struct SingerLabels {
    pub scores: [Box<Text>; 4],
    pub ranks: [Box<Text>; 4],
}

pub(super) fn singer_labels(painter: &Painter) -> AssetResult<SingerLabels> {
    // All four score textures precede all four rank textures. Players
    // reuse slots in microphone order when more than four are active.
    let group = || -> AssetResult<_> {
        Ok([
            score_text(painter)?,
            score_text(painter)?,
            score_text(painter)?,
            score_text(painter)?,
        ])
    };
    Ok(SingerLabels {
        scores: group()?,
        ranks: group()?,
    })
}

pub(crate) fn counters(painter: &Painter) -> AssetResult<Counters> {
    Ok(Counters {
        score: score_text(painter)?,
        streak: score_text(painter)?,
    })
}

pub(crate) fn popup_text(painter: &Painter) -> AssetResult<Box<Text>> {
    let factor = painter.text_lod()?;
    Ok(super::text(painter.style("sing_popup_text.svg")?, factor))
}

pub(crate) fn result_text(painter: &Painter) -> AssetResult<Box<Text>> {
    Ok(super::text(painter.style("score_txt.svg")?, 1.))
}

impl Label {
    pub fn draw_bytes(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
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

    pub fn draw_lyrics(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        track: &VocalLine,
        line: &Line,
    ) -> Result<(), String> {
        self.size = self.text.song_line(
            painter,
            window,
            track,
            line,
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
    pub bg: Image,
    pub back_h: Image,
    pub options: Box<super::MenuLabels>,
    pub option_selected: Label,
    pub comment: Label,
    pub short_comment: Label,
    pub notice: Label,
    pub comment_bg: Image,
    pub short_comment_bg: Image,
}

pub(crate) fn intro_theme(painter: &Painter) -> AssetResult<IntroTheme> {
    Ok(IntroTheme {
        bg: painter.image("intro_bg.svg")?,
        back_h: painter.image("mainmenu_back_highlight.svg")?,
        options: super::menu_labels(false),
        option_selected: painter.themed("mainmenu_option_selected.svg")?,
        comment: painter.themed("mainmenu_comment.svg")?,
        short_comment: painter.themed("mainmenu_short_comment.svg")?,
        notice: painter.themed("intro_webserver_notice.svg")?,
        comment_bg: painter.image("mainmenu_comment_bg.svg")?,
        short_comment_bg: painter.image("mainmenu_scomment_bg.svg")?,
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
        comment: painter.themed("mainmenu_comment.svg")?,
        short_comment: painter.themed("mainmenu_short_comment.svg")?,
        comment_bg: painter.image("mainmenu_comment_bg.svg")?,
        short_comment_bg: painter.image("mainmenu_scomment_bg.svg")?,
    })
}
