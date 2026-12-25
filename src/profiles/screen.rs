//! Score entry uses the same cached portrait for its front and reflection.
use super::{
    Action, NavButton, ScoreEntry,
    types::{DrawState, Painter, SongScores},
};
use crate::charts::types::VocalParts;
use crate::game::ScreenId;
use crate::graph::Image;
use crate::menu::types::PanelHost;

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
    entry: ScoreEntry,
    art: Option<PlayerArt>,
}

impl PlayerScreen {
    pub(crate) fn new() -> Self {
        Self {
            entry: super::score_entry(),
            art: None,
        }
    }

    pub(crate) fn enter(&mut self, host: &mut PanelHost<'_>, painter: &Painter) -> DrawResult<()> {
        use crate::settings::types::Item;
        let settings = painter.settings();
        let mode = settings.read("game/notegraphscalingmode", Item::count)?;
        let song = host.song_scores().playing.score_chart()?;
        let parts = &song.vocals;
        self.art = Some(player_art(painter, parts, mode.into())?);
        drop(song);
        host.performance.audio.fade_music(settings)?;
        self.entry.localize(super::types::Labels {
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
        let mut scores = host.song_scores();
        self.entry.start(timeout.into(), scores.store.players());
        if !scores.prepare_entry()? {
            Self::finish(host);
        }
        Ok(())
    }

    fn finish(host: &PanelHost<'_>) {
        host.desktop
            .activate(host.performance.playing.after_song(host.queue));
    }

    pub(crate) fn leave(&mut self, host: &mut PanelHost<'_>) {
        self.art = None;
        host.song_scores().store.save();
    }

    pub(crate) fn key(
        &mut self,
        host: &mut PanelHost<'_>,
        input: &crate::game::types::ScreenInput<'_>,
    ) -> DrawResult<()> {
        let frame = host.song_scores();
        drop(frame.playing.score_chart()?);
        self.entry
            .type_name(frame.store.players(), input.text, input.backspace);
        Ok(())
    }

    pub(crate) fn navigate(
        &mut self,
        host: &mut PanelHost<'_>,
        button: NavButton,
    ) -> DrawResult<()> {
        let mut frame = host.song_scores();
        drop(frame.playing.score_chart()?);
        let has_scores = !frame.store.scores().rows().is_empty();
        let action = self
            .entry
            .control(button, frame.store.players(), has_scores);
        match action {
            Action::Songs => host.desktop.activate(ScreenId::Songs),
            Action::Pause => host.performance.audio.toggle_pause(),
            Action::Create | Action::Save if !frame.submit(&mut self.entry)? => {
                Self::finish(host);
            }
            _ => (),
        }
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        host: &mut PanelHost<'_>,
        painter: &Painter,
        window: &mut DrawState,
        labels: &crate::settings::types::Labels,
    ) -> DrawResult<()> {
        let art = self.art.as_mut().ok_or("Missing player theme")?;
        if art.draw(painter, window, &mut self.entry, host.song_scores(), labels)? {
            Self::finish(host);
        }
        Ok(())
    }
}

use crate::{
    browser::CoverCache,
    graph::{self, types::SongsTheme},
    sing::{self, PlayerScore},
};
type DrawResult<T> = Result<T, Box<dyn std::error::Error>>;

pub struct PlayerArt {
    score: PlayerScore,
    portraits: CoverCache,
    empty: Image,
    theme: SongsTheme,
}

pub(crate) fn player_art(
    painter: &Painter,
    parts: &VocalParts,
    mode: u32,
) -> DrawResult<PlayerArt> {
    let score = sing::player_score(painter, parts, mode)?;
    let theme = graph::songs_theme(painter)?;
    let empty = painter.image("no_player_image.svg")?;
    Ok(PlayerArt {
        score,
        portraits: CoverCache::default(),
        empty,
        theme,
    })
}

impl PlayerArt {
    /// Return true when the timeout takes the player back to the playlist.
    pub(crate) fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        entry: &mut ScoreEntry,
        frame: SongScores<'_>,
        labels: &crate::settings::types::Labels,
    ) -> DrawResult<bool> {
        let song = frame.playing.score_chart()?;
        let parts = &song.vocals;
        let theme = &mut self.theme;
        painter.image_at(window, &theme.bg, &painter.area(&theme.bg))?;
        let view = entry.view(
            frame.store.history().profiles(),
            frame.store.scores().rows().first(),
            |score| labels.count_message("You reached {0} points!", score as usize),
        )?;
        for avatar in &view.avatars.items[..view.avatars.count] {
            let path = frame.store.players().picture(avatar.index);
            let image = if path.is_empty() {
                &self.empty
            } else {
                self.portraits.load(painter, path)?
            };
            let storage = image.storage();
            if storage.empty() {
                continue;
            }
            let mut area = storage.area;
            avatar.place(&mut area);
            painter.image_at(window, image, &area)?;
            let uv = avatar.reflect(&mut area);
            // The front draw established the blend mode for this image.
            let quad = area.quad(painter.screen_height(), uv, false, &[]);
            painter.alpha(window, 0.4, |window| {
                painter.paint_quad(window, image, &quad)
            })?;
        }
        theme
            .song
            .draw_bytes(painter, window, view.song.as_bytes())?;
        theme
            .order
            .draw_bytes(painter, window, view.order.as_bytes())?;
        if entry.expired() {
            return Ok(true);
        }
        self.score
            .draw(painter, window, frame.store.singers(), parts)?;
        Ok(false)
    }
}
