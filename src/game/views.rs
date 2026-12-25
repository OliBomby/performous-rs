//! Panel state survives a visit to another screen. Each callback gets the
//! frame host’s current resources and can still queue another transition.
use super::{Action, ScreenId, types::*};
use crate::menu::types::PanelHost;
use crate::{graph::AssetResult, menu::View};

impl PanelHost<'_> {
    fn visit(
        &mut self,
        screen: Option<ScreenId>,
        action: impl FnOnce(&mut View, &mut Self) -> AssetResult<()>,
    ) -> AssetResult<()> {
        let (Some(id), Some(screens)) = (screen, self.desktop.screens.as_ref()) else {
            return Ok(());
        };
        let mut view = screens[id as usize].try_borrow_mut()?;
        action(&mut view, self)
    }

    pub(super) fn update_screen(&mut self) -> AssetResult<()> {
        let desktop = self.desktop;
        // Restarting the stage keeps the same request and its elapsed airtime.
        let restarting = desktop.pending.get() == Some(ScreenId::Sing);
        desktop.transition(|_, change| match change {
            super::Transition::Leave(index) => {
                if index == ScreenId::Sing && !restarting {
                    self.queue.finish();
                }
                self.visit(Some(index), View::leave)
            }
            super::Transition::Enter(index) => self.visit(Some(index), View::enter),
        })
    }

    pub(super) fn close_screen(&mut self) -> AssetResult<()> {
        self.visit(self.desktop.active.get(), View::leave)
    }

    pub(super) fn prepare(&mut self) -> AssetResult<()> {
        if let Some((message, created)) = self.performance.audio.output().off_vocal_notice() {
            if created {
                self.rescan()?;
            }
            self.banners.notice_text(&self.system.painter.translate(message));
        }
        self.visit(self.desktop.active.get(), View::prepare)
    }

    pub(crate) fn draw(&mut self) -> AssetResult<()> {
        self.visit(self.desktop.active.get(), View::draw)
    }

    pub(super) fn input(&mut self, event: &ScreenInput<'_>) -> AssetResult<()> {
        self.visit(self.desktop.active.get(), |view, host| view.key(host, event))
    }

    pub(super) fn navigate(&mut self, event: &Action) -> AssetResult<()> {
        self.visit(self.desktop.active.get(), |view, host| view.navigate(host, event))
    }
}
