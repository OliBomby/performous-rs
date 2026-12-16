//! Headless launch tests supply scripted screen and window callbacks.
//! Their driver is never part of a retail frame.
use super::{
    Desktop,
    ffi::{Feedback, FrameHost, InputBatch, Layer},
    frames::Frame,
};
use crate::{graph::AssetResult, library::Progress, menu::ffi::PanelHost};

impl Frame for cxx::UniquePtr<FrameHost> {
    fn views(&self) -> &Desktop {
        (**self).views()
    }
    fn runtime(&mut self) -> &mut Desktop {
        self.pin_mut().runtime()
    }
    fn feedback(&mut self) -> Feedback<'_> {
        self.pin_mut().feedback()
    }
    fn input_batch(&mut self) -> InputBatch<'_> {
        self.pin_mut().input_batch()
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
        if !self.pin_mut().scripted_draw(layer)? {
            return Err("Missing scripted draw".into());
        }
        Ok(())
    }
    fn screenshot(&mut self) -> AssetResult<()> {
        Ok(self.pin_mut().screenshot()?)
    }
    fn resize(&mut self) -> AssetResult<()> {
        Ok(self.pin_mut().resize()?)
    }
    fn swap(&mut self) {
        self.pin_mut().swap();
    }
    fn sync_gpu(&mut self) {
        self.pin_mut().sync_gpu();
    }
    fn ready(&mut self) -> Progress {
        self.pin_mut().ready();
        (**self).library_progress().clone()
    }
    fn stop(&mut self) {
        self.pin_mut().stop();
    }
    fn begin_frame(&mut self) {
        self.pin_mut().begin_frame();
    }
}
