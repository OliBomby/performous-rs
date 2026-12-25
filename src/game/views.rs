//! Panel state survives a visit to another screen. Each callback gets the
//! frame host’s current resources and can still queue another transition.
use super::{Action, ScreenId, types::*};
use crate::menu::types::PanelHost;
use crate::{graph::AssetResult, menu::PanelScreen, sing};

pub(super) enum View {
    Panel(PanelScreen),
    Stage(Box<sing::Stage>),
}

impl View {
    pub(super) fn new(screen: ScreenId) -> Self {
        use crate::{audio, browser::Picker, devices, menu, playlist, profiles::PlayerScreen};
        use PanelScreen as Panel;
        Self::Panel(match screen {
            ScreenId::Intro => Panel::Intro(menu::intro()),
            ScreenId::Songs => Panel::Songs(Picker::new()),
            ScreenId::Sing => return Self::Stage(sing::stage()),
            ScreenId::Practice => Panel::Practice(audio::practice_panel()),
            ScreenId::AudioDevices => Panel::Audio(devices::device_screen()),
            ScreenId::Paths => Panel::Folders(menu::folder_picker()),
            ScreenId::Players => Panel::Players(Box::new(PlayerScreen::new())),
            ScreenId::Playlist => Panel::Playlist {
                list: playlist::list(),
                art: playlist::art(),
            },
        })
    }
}

enum Request<'a> {
    Enter,
    Leave,
    Prepare,
    Draw,
    Input(&'a ScreenInput<'a>),
    Navigate(&'a Action),
}

impl Request<'_> {
    fn panel(self, screen: &mut PanelScreen, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Enter => screen.enter(host),
            Self::Leave => screen.leave(host),
            Self::Prepare => screen.prepare(&host.performance.audio, host.painter),
            Self::Draw => screen.draw(host),
            Self::Input(event) => screen.key(host, event),
            Self::Navigate(event) => screen.navigate(host, event),
        }
    }

    fn stage(self, stage: &mut sing::Stage, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Enter => sing::load_stage(stage, host, sing::Start::Enter),
            Self::Leave => sing::leave_stage(stage, host),
            Self::Prepare => sing::prepare_stage(stage, host),
            Self::Draw => sing::render_stage(stage, host),
            Self::Input(event) => sing::stage_input(stage, host, event),
            Self::Navigate(event) => sing::stage_event(stage, host, event),
        }
    }
}

impl PanelHost<'_> {
    fn dispatch(&mut self, screen: Option<ScreenId>, request: Request<'_>) -> AssetResult<()> {
        let Some(view) = screen.and_then(|id| self.desktop.screens[id as usize].as_ref()) else {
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
        // Restarting the stage keeps the same request and its elapsed airtime.
        let restarting = desktop.pending.get() == Some(ScreenId::Sing);
        desktop.transition(|_, change| match change {
            super::Transition::Leave(index) => {
                if index == ScreenId::Sing && !restarting {
                    self.queue.finish();
                }
                self.dispatch(Some(index), Request::Leave)
            }
            super::Transition::Enter(index) => self.dispatch(Some(index), Request::Enter),
        })
    }

    pub(super) fn close_screen(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Leave)
    }

    pub(super) fn prepare(&mut self) -> AssetResult<()> {
        if let Some((message, created)) = self.performance.audio.output().off_vocal_notice() {
            if created {
                self.rescan()?;
            }
            self.banners.notice_text(&self.painter.translate(message)?);
        }
        self.dispatch(self.desktop.active.get(), Request::Prepare)
    }

    pub(crate) fn draw(&mut self) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Draw)
    }

    pub(super) fn input(&mut self, event: &ScreenInput<'_>) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Input(event))
    }

    pub(super) fn navigate(&mut self, event: &Action) -> AssetResult<()> {
        self.dispatch(self.desktop.active.get(), Request::Navigate(event))
    }
}
