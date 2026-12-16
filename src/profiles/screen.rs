//! Score entry uses the same cached portrait for its front and reflection.
use super::{
    Action, NavButton, ScoreEntry,
    ffi::{EntryFrame, Painter, PanelHost, VocalParts, Window},
};
use std::pin::Pin;

#[derive(Copy, Clone, Default, Debug)]
pub struct Avatar {
    pub index: isize,
    pub x: f32,
    pub bottom: f32,
    pub top: f32,
    pub size: f32,
}

#[derive(Default, Debug)]
pub struct Avatars {
    pub count: usize,
    pub items: [Avatar; 7],
}

#[derive(Default)]
pub(super) struct EntryView {
    pub song: String,
    pub order: String,
    pub avatars: Avatars,
}

pub(crate) struct PlayerScreen {
    entry: Box<ScoreEntry>,
    art: Option<Box<PlayerArt>>,
}

impl PlayerScreen {
    pub(crate) fn new() -> Self {
        Self {
            entry: super::score_entry(),
            art: None,
        }
    }

    pub(crate) fn enter(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        painter: &Painter,
    ) -> DrawResult<()> {
        use crate::settings::ffi::Item;
        let settings = painter.settings();
        let mode = settings.read("game/notegraphscalingmode", Item::count)?;
        let frame = host.as_mut().entry_frame()?;
        self.art = Some(player_art(painter, frame.parts, mode.into())?);
        frame.audio.fade_music(settings)?;
        self.entry.localize(super::ffi::Labels {
            empty: painter.translate("No Players found!")?,
            hint: painter.translate("Enter a name to create a new player.")?,
            create: painter.translate("Press enter to create player!")?,
            no_score: painter.translate("No players worth mentioning!")?,
            change: painter.translate("Change player with arrow keys.")?,
            name: painter.translate("Name:")?,
            type_hint: painter.translate("Type text to filter or create a new player.")?,
            query: painter.translate("Search Text:")?,
        });
        let timeout = settings.read("game/highscore_timeout", Item::count)?;
        self.entry.start(timeout.into(), frame.store.players());
        if !host.as_mut().song_scores().qualifies()? {
            host.views().activate("Playlist")?;
        }
        Ok(())
    }

    pub(crate) fn leave(&mut self, host: Pin<&mut PanelHost>) {
        self.art = None;
        host.song_scores().store.save();
    }

    pub(crate) fn key(
        &mut self,
        host: Pin<&mut PanelHost>,
        input: &crate::game::ffi::ScreenInput<'_>,
    ) -> Result<(), cxx::Exception> {
        let frame = host.entry_frame()?;
        self.entry.type_name(
            frame.store.players(),
            frame.locale,
            input.text,
            input.backspace,
        );
        Ok(())
    }

    pub(crate) fn navigate(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        button: NavButton,
    ) -> DrawResult<()> {
        let frame = host.as_mut().entry_frame()?;
        let has_scores = !frame.store.scores().rows().is_empty();
        let action = self
            .entry
            .control(button, frame.store.players(), frame.locale, has_scores);
        match action {
            Action::Songs => host.views().activate("Songs")?,
            Action::Pause => host.audio().toggle_pause(),
            Action::Create | Action::Save
                if !host.as_mut().song_scores().submit(&mut self.entry)? =>
            {
                host.views().activate("Playlist")?;
            }
            _ => (),
        }
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        painter: &Painter,
        window: Pin<&mut Window>,
    ) -> DrawResult<()> {
        let art = self.art.as_mut().ok_or("Missing player theme")?;
        if art.draw(
            painter,
            window,
            &mut self.entry,
            host.as_mut().entry_frame()?,
        )? {
            host.views().activate("Playlist")?;
        }
        Ok(())
    }
}

use crate::{
    browser::CoverCache,
    graph::{
        self,
        ffi::{SongsTheme, Texture},
    },
    sing::{self, PlayerScore},
};
type DrawResult<T> = Result<T, Box<dyn std::error::Error>>;

pub struct PlayerArt {
    score: Box<PlayerScore>,
    portraits: CoverCache,
    empty: cxx::SharedPtr<Texture>,
    theme: SongsTheme,
}

pub fn player_art(
    painter: &Painter,
    parts: &mut VocalParts,
    mode: u32,
) -> DrawResult<Box<PlayerArt>> {
    let score = sing::player_score(painter, parts, mode)?;
    let theme = graph::songs_theme(painter)?;
    let empty = painter.image("no_player_image.svg")?;
    Ok(Box::new(PlayerArt {
        score,
        portraits: CoverCache::default(),
        empty,
        theme,
    }))
}

impl PlayerArt {
    /// Return true when the timeout takes the player back to the playlist.
    pub fn draw(
        &mut self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        entry: &mut ScoreEntry,
        frame: EntryFrame<'_>,
    ) -> DrawResult<bool> {
        let theme = &mut self.theme;
        painter.image_at(window.as_mut(), &theme.bg, &painter.area(&theme.bg))?;
        let view = entry.view(
            frame.store.history().profiles(),
            frame.store.scores().rows().first(),
            |score| {
                frame
                    .translator
                    .count_message("You reached {0} points!", score as usize)
            },
        )?;
        for avatar in &view.avatars.items[..view.avatars.count] {
            let path = frame.store.players().picture(avatar.index);
            let image = if path.is_empty() {
                &self.empty
            } else {
                self.portraits.load(painter, path)?
            };
            let storage = painter.storage(image);
            if storage.empty() {
                continue;
            }
            let mut area = storage.area;
            avatar.place(&mut area);
            painter.image_at(window.as_mut(), image, &area)?;
            let uv = avatar.reflect(&mut area);
            // The front draw established the blend mode for this image.
            let quad = area.quad(painter.screen_height(), uv, false, &[]);
            painter.alpha(window.as_mut(), 0.4, |window| {
                painter.paint_quad(window, image, &quad)
            })?;
        }
        theme
            .song
            .draw_bytes(painter, window.as_mut(), view.song.as_bytes())?;
        theme
            .order
            .draw_bytes(painter, window.as_mut(), view.order.as_bytes())?;
        if entry.expired() {
            return Ok(true);
        }
        self.score
            .draw(painter, window, frame.store.singers(), frame.parts)?;
        Ok(false)
    }
}
