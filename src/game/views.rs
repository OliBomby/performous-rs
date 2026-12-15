//! Panel state survives a visit to another screen. The panel adapter is
//! borrowed only while dispatching, so callbacks can still queue transitions.
use super::{Action, Desktop, ffi::*};
use crate::{graph::AssetResult, menu::PanelScreen, sing};
use cxx::UniquePtr;
use std::pin::Pin;

pub(super) enum View {
    Panel(Box<PanelScreen>),
    Stage {
        stage: Box<sing::Stage>,
        host: UniquePtr<StageHost>,
    },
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
    fn panel(self, screen: &mut PanelScreen, host: Pin<&mut PanelHost>) -> AssetResult<()> {
        match self {
            Self::Enter | Self::Reload => {
                let setup = host.panel_setup();
                screen.enter(
                    setup.host,
                    setup.painter,
                    setup.discovery,
                    setup.labels,
                    matches!(self, Self::Reload),
                )
            }
            Self::Leave => screen.leave(host),
            Self::Prepare => screen.prepare(host.audio(), host.painter()),
            Self::Draw => {
                let frame = host.panel_frame();
                screen.draw(frame.host, frame.painter, frame.window, frame.backgrounds)
            }
            Self::Input(event) => screen.key(host, event),
            Self::Navigate(event) => screen.navigate(host, event),
        }
    }

    fn stage(self, stage: &mut sing::Stage, host: Pin<&mut StageHost>) -> AssetResult<()> {
        match self {
            Self::Enter => sing::load_stage(stage, host),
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
    fn dispatch(&self, index: Option<usize>, request: Request<'_>) -> AssetResult<()> {
        let Some(view) = index
            .and_then(|i| self.screen(i))
            .and_then(|screen| screen.view.as_ref())
        else {
            return Ok(());
        };
        match &mut *view.try_borrow_mut()? {
            View::Stage { stage, host } => request.stage(stage, host.pin_mut()),
            View::Panel(screen) => request.panel(screen, self.panels.try_borrow_mut()?.pin_mut()),
        }
    }

    pub fn enter_screen(&self, index: usize) -> AssetResult<()> {
        self.dispatch(Some(index), Request::Enter)
    }

    pub fn leave_screen(&self, index: usize) -> AssetResult<()> {
        self.dispatch(Some(index), Request::Leave)
    }

    pub fn close_screen(&self) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Leave)
    }

    pub fn reload_screen(&self) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Reload)
    }

    pub fn prepare(&self) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Prepare)
    }

    pub fn draw(&self) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Draw)
    }

    pub fn is_intro(&self) -> bool {
        self.current_screen()
            .and_then(|slot| slot.view.as_ref())
            .and_then(|view| view.try_borrow().ok())
            .is_some_and(|view| matches!(&*view, View::Panel(screen) if screen.is_intro()))
    }

    pub fn input(&self, event: &ScreenInput<'_>) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Input(event))
    }

    pub fn navigate(&self, event: &Action) -> AssetResult<()> {
        self.dispatch(self.active.get(), Request::Navigate(event))
    }
}
