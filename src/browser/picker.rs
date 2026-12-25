//! The song screen keeps its search and carousel across visits. Replace an
//! expired preview before collecting the cover, progress and score data.
use super::{
    BrowserArt, Screen,
    types::{DrawState, Frame, Painter, PanelHost, ScreenInput, Shortcut},
};
use crate::{graph::AssetResult, input::types::Action};

pub(crate) struct Picker {
    screen: Screen,
    pub(crate) art: BrowserArt,
}

impl PanelHost<'_> {
    pub(crate) fn rescan(&mut self) -> AssetResult<()> {
        self.library
            .loader
            .reload_configured(self.painter.settings())
    }
}

impl Picker {
    pub(crate) fn new() -> Box<Self> {
        Box::new(Self {
            screen: Screen::new(),
            art: BrowserArt::default(),
        })
    }

    pub(crate) fn enter(&mut self, host: &mut PanelHost<'_>, painter: &Painter) -> AssetResult<()> {
        let mut f = host.browse();
        f.list.search(self.screen.search())?;
        self.screen
            .open(&f.performance.audio, painter, &mut self.art)
    }

    pub(crate) fn close(&mut self) {
        self.art.close(&mut self.screen);
    }

    pub(crate) fn key(
        &mut self,
        host: &mut PanelHost<'_>,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        let shortcut = self.screen.key_action(event);
        if shortcut == Shortcut::GenerateOffVocal {
            let output = host.performance.audio.output();
            if let Some(message) = host.library.view.generate_off_vocal(output) {
                host.banners.notice_text(&message);
            }
            return Ok(());
        }
        if shortcut == Shortcut::Reload {
            host.rescan()?;
        }
        let f = host.browse();
        if f.list
            .songs
            .key_input(&mut self.screen, &f.list.access(), shortcut)?
        {
            host.save_config(false)?;
        }
        Ok(())
    }

    pub(crate) fn navigate(&mut self, host: &mut PanelHost<'_>, event: &Action) -> AssetResult<()> {
        let frame = host.browse();
        let command = frame.list.songs.control(
            &mut self.screen,
            &frame.list.access(),
            event.button,
            event.menu,
            frame.queue.empty(),
        )?;
        let selected = match command.action {
            super::types::Action::Play
            | super::types::Action::Queue
            | super::types::Action::PlayQueue => frame.list.songs.selection().cloned(),
            _ => None,
        };
        // Release the browser before a settings save or screen callback.
        self.screen.apply(host, command, selected)
    }

    pub(crate) fn draw(
        &mut self,
        host: &mut PanelHost<'_>,
        painter: &Painter,
        window: &mut DrawState,
    ) -> AssetResult<()> {
        host.banners.show_logo(!self.screen.jukebox());
        let f = host.browse();
        let output = f.performance.audio.output();
        let access = f.list.access();
        if f.list
            .songs
            .update_player(&mut self.screen, &access, output, &mut self.art)?
        {
            self.art.show_preview(painter)?;
        }
        let frame = Frame {
            songs: f.list.songs,
            output,
            queue: f.queue,
            book: access.book,
            locale: access.charts,
        };
        self.screen.paint(&frame, painter, window, &mut self.art)
    }
}
