//! Panel state survives a visit to another screen. Each callback gets the
//! frame host’s current resources and can still queue another transition.
use super::{Action, Desktop, types::*};
use crate::menu::types::PanelHost;
use crate::{graph::AssetResult, menu::PanelScreen, sing};

pub(super) enum View {
    Panel(PanelScreen),
    Stage(Box<sing::Stage>),
}

enum Request<'a> {
    Enter,
    Reload,
    Leave,
    Prepare,
    Draw,
    Input(&'a ScreenInput<'a>),
    Navigate(&'a Action),
}

impl Request<'_> {
    fn panel(self, screen: &mut PanelScreen, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Enter | Self::Reload => screen.enter(host, matches!(self, Self::Reload)),
            Self::Leave => screen.leave(host),
            Self::Prepare => screen.prepare(host.audio(), host.painter()),
            Self::Draw => screen.draw(host),
            Self::Input(event) => screen.key(host, event),
            Self::Navigate(event) => screen.navigate(host, event),
        }
    }

    fn stage(self, stage: &mut sing::Stage, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Enter => sing::load_stage(stage, host, false),
            Self::Reload => sing::Host::update(host, stage, &sing::StageUpdate::Graphics),
            Self::Leave => sing::leave_stage(stage, host),
            Self::Prepare => sing::prepare_stage(stage, host),
            Self::Draw => sing::render_stage(stage, host),
            Self::Input(event) => sing::stage_input(stage, host, event),
            Self::Navigate(event) => sing::stage_event(stage, host, event),
        }
    }
}

impl Desktop {
    pub fn is_intro(&self) -> bool {
        self.current_screen()
            .and_then(|slot| slot.view.as_ref())
            .and_then(|view| view.try_borrow().ok())
            .is_some_and(|view| matches!(&*view, View::Panel(screen) if screen.is_intro()))
    }
}

impl PanelHost<'_> {
    fn dispatch(&mut self, index: Option<usize>, request: Request<'_>) -> AssetResult<()> {
        let desktop = self.desktop;
        let Some(view) = index
            .and_then(|i| desktop.screen(i))
            .and_then(|screen| screen.view.as_ref())
        else {
            return Ok(());
        };
        match &mut *view.try_borrow_mut()? {
            View::Stage(stage) if matches!(request, Request::Leave) => request.stage(stage, self),
            View::Stage(stage) => {
                sing::run_stage(stage, self, |stage, host| request.stage(stage, host))
            }
            View::Panel(screen) => request.panel(screen, self),
        }
    }

    pub(super) fn update_screen(&mut self) -> AssetResult<()> {
        let desktop = self.desktop;
        desktop.transition(|_, change| match change {
            super::Transition::Leave(index) => self.dispatch(Some(index), Request::Leave),
            super::Transition::Enter(index) => self.dispatch(Some(index), Request::Enter),
        })
    }

    pub(super) fn close_screen(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Leave)
    }

    pub fn reload_screen(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Reload)
    }

    pub(super) fn prepare(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Prepare)
    }

    pub fn draw(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Draw)
    }

    pub(super) fn input(&mut self, event: &ScreenInput<'_>) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Input(event))
    }

    pub(super) fn navigate(&mut self, event: &Action) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Navigate(event))
    }
}
