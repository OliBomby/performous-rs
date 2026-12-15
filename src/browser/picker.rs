//! The song screen keeps its search and carousel across visits. Replace an
//! expired preview before collecting the cover, progress and score data.
use super::{
    BrowserArt, Screen, browser_art,
    ffi::{Frame, Painter, PickerHost, ScreenInput, Window},
    screen,
};
use crate::{graph::AssetResult, input::ffi::Action};
use std::pin::Pin;

pub(crate) struct Picker {
    screen: Box<Screen>,
    pub(crate) art: Box<BrowserArt>,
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
        host: Pin<&mut PickerHost>,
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
        host: Pin<&mut PickerHost>,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        let f = host.browse()?;
        if f.songs.key_input(&mut self.screen, f.access, event)? {
            f.controls.save_config(false)?;
        }
        Ok(())
    }

    pub(crate) fn navigate(
        &mut self,
        host: Pin<&mut PickerHost>,
        event: &Action,
    ) -> AssetResult<()> {
        let f = host.browse()?;
        f.songs.dispatch(
            &mut self.screen,
            f.access,
            f.controls,
            f.audio.output(),
            event.button,
            event.menu,
        )
    }

    pub(crate) fn draw(
        &mut self,
        host: Pin<&mut PickerHost>,
        painter: &Painter,
        window: Pin<&mut Window>,
    ) -> AssetResult<()> {
        let mut f = host.browse()?;
        let output = f.audio.output();
        f.songs.update_player(
            &mut self.screen,
            f.access.as_mut(),
            f.controls.as_mut(),
            output,
            f.locale,
            &mut self.art,
        )?;
        let frame = Frame {
            songs: f.songs,
            output,
            queue: f.controls.queue(),
            book: f.access.score_book(),
            locale: f.locale.locale(),
            resources: f.resources,
        };
        self.screen.paint(&frame, painter, window, &mut self.art)
    }
}
