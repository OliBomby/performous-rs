//! The song screen keeps its search and carousel across visits. Replace an
//! expired preview before collecting the cover, progress and score data.
use super::{
    BrowserArt, Screen, browser_art,
    ffi::{Frame, Painter, PanelHost, ScreenInput, Shortcut, Window},
    screen,
};
use crate::{graph::AssetResult, input::ffi::Action};
use std::pin::Pin;

pub(crate) struct Picker {
    screen: Box<Screen>,
    pub(crate) art: Box<BrowserArt>,
}

impl PanelHost {
    pub(crate) fn rescan(&self) -> AssetResult<()> {
        self.loader().reload_configured(self.painter().settings())
    }
}

impl Picker {
    pub(crate) fn new() -> Self {
        Self {
            screen: screen(),
            art: browser_art(),
        }
    }

    pub(crate) fn enter(
        &mut self,
        host: Pin<&mut PanelHost>,
        painter: &Painter,
    ) -> AssetResult<()> {
        let f = host.browse()?;
        f.songs.search(f.access, self.screen.search())?;
        self.screen.open(f.audio, painter, &mut self.art)
    }

    pub(crate) fn close(&mut self) {
        self.art.close(&mut self.screen);
    }

    pub(crate) fn key(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        let shortcut = self.screen.key_action(event);
        if shortcut == Shortcut::Reload {
            host.rescan()?;
        }
        let f = host.as_mut().browse()?;
        if f.songs.key_input(&mut self.screen, f.access, shortcut)? {
            host.save_config(false)?;
        }
        Ok(())
    }

    pub(crate) fn navigate(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        event: &Action,
    ) -> AssetResult<()> {
        let frame = host.as_mut().browse()?;
        let command = frame.songs.control(
            &mut self.screen,
            frame.access,
            event.button,
            event.menu,
            frame.queue.empty(),
        )?;
        let selected = match command.action {
            super::ffi::Action::Play
            | super::ffi::Action::Queue
            | super::ffi::Action::PlayQueue => frame.songs.selected(),
            _ => cxx::SharedPtr::null(),
        };
        // Release the browser before a settings save or screen callback.
        self.screen.apply(&mut host, command, selected)
    }

    pub(crate) fn draw(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        painter: &Painter,
        window: Pin<&mut Window>,
    ) -> AssetResult<()> {
        host.as_mut().banners().show_logo(!self.screen.jukebox());
        let mut f = host.browse()?;
        let output = f.audio.output();
        if f.songs.update_player(
            &mut self.screen,
            f.access.as_mut(),
            output,
            f.locale,
            &mut self.art,
        )? {
            self.art.show_preview(painter)?;
        }
        let frame = Frame {
            songs: f.songs,
            output,
            queue: f.queue,
            book: f.access.score_book(),
            locale: f.locale.locale(),
            resources: f.resources,
        };
        self.screen.paint(&frame, painter, window, &mut self.art)
    }
}
