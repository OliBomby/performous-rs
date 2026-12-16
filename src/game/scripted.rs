//! Headless launch tests supply scripted screen and window callbacks.
//! Their driver is never part of a retail frame.
use super::{
    Desktop,
    events::Batch,
    ffi::{Feedback, FrameHost, Layer},
    frames::Frame,
};
use crate::{graph::AssetResult, library::Progress, menu::ffi::PanelHost};

pub(super) struct Scripted<'a> {
    driver: &'a mut cxx::UniquePtr<FrameHost>,
    controllers: crate::input::ControllerState,
}

impl<'a> Scripted<'a> {
    pub(super) fn new(driver: &'a mut cxx::UniquePtr<FrameHost>) -> Self {
        Self {
            driver,
            controllers: Default::default(),
        }
    }
}

impl Frame for Scripted<'_> {
    fn views(&self) -> &Desktop {
        self.driver.views()
    }
    fn runtime(&mut self) -> &mut Desktop {
        self.driver.pin_mut().runtime()
    }
    fn feedback(&mut self) -> Feedback<'_> {
        self.driver.pin_mut().feedback()
    }
    fn input_batch(&mut self) -> Batch<'_> {
        let input = self.driver.pin_mut().input_batch();
        Batch {
            events: input.events,
            controllers: &mut self.controllers,
            settings: input.settings,
            desktop: input.desktop,
        }
    }
    fn panel<T>(
        &mut self,
        _action: impl FnOnce(&mut PanelHost<'_>) -> AssetResult<T>,
    ) -> AssetResult<Option<T>> {
        Ok(None)
    }
    fn update_screen(&mut self) -> AssetResult<()> {
        self.views().update_screen()
    }
    fn render(&mut self, layer: Layer) -> AssetResult<()> {
        if !self.driver.pin_mut().scripted_draw(layer)? {
            return Err("Missing scripted draw".into());
        }
        Ok(())
    }
    fn screenshot(&mut self) -> AssetResult<()> {
        Ok(self.driver.pin_mut().screenshot()?)
    }
    fn resize(&mut self) -> AssetResult<()> {
        Ok(self.driver.pin_mut().resize()?)
    }
    fn swap(&mut self) {
        self.driver.pin_mut().swap();
    }
    fn sync_gpu(&mut self) {
        self.driver.pin_mut().sync_gpu();
    }
    fn ready(&mut self) -> Progress {
        self.driver.pin_mut().ready();
        self.driver.library_progress().clone()
    }
    fn stop(&mut self) {
        self.driver.pin_mut().stop();
    }
    fn begin_frame(&mut self) {
        self.driver.pin_mut().begin_frame();
    }
}
