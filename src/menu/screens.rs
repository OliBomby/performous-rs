//! Each panel keeps its state between visits. Reloading graphics must
//! preserve practice playback and the current intro menu.
use super::{
    folders::FolderPicker,
    paths_key,
    types::{Navigation, PanelHost, ScreenInput},
};
use crate::{
    audio::PracticePanel, browser::Picker, devices::DeviceScreen, graph::AssetResult, playlist, profiles::PlayerScreen,
};
use crate::{game::ScreenId, sing};

pub(crate) enum View {
    Stage(Box<sing::Stage>),
    Intro(Box<super::Intro>),
    Practice(Box<PracticePanel>),
    Audio(Box<DeviceScreen>),
    Folders(Box<FolderPicker>),
    Players(Box<PlayerScreen>),
    Songs(Box<Picker>),
    Playlist {
        list: Box<playlist::List>,
        art: Box<playlist::Art>,
    },
}

impl View {
    pub(crate) fn new(screen: ScreenId) -> Self {
        use crate::{audio, devices, menu};
        match screen {
            ScreenId::Intro => Self::Intro(menu::intro()),
            ScreenId::Songs => Self::Songs(Picker::new()),
            ScreenId::Sing => Self::Stage(sing::stage()),
            ScreenId::Practice => Self::Practice(audio::practice_panel()),
            ScreenId::AudioDevices => Self::Audio(devices::device_screen()),
            ScreenId::Paths => Self::Folders(menu::folder_picker()),
            ScreenId::Players => Self::Players(Box::new(PlayerScreen::new())),
            ScreenId::Playlist => Self::Playlist {
                list: playlist::list(),
                art: playlist::art(),
            },
        }
    }

    pub(crate) fn enter(&mut self, host: &mut PanelHost<'_>) -> AssetResult<()> {
        let painter = host.system.painter;
        match self {
            Self::Stage(stage) => sing::run_stage(stage, host, |stage, host| {
                sing::load_stage(stage, host, sing::Start::Enter)
            }),
            Self::Intro(intro) => {
                host.banners.show_logo(true);
                if intro.open(&host.performance.audio, painter)? {
                    let mut text = super::types::Labels.translate(b"No playback devices could be used.\n");
                    text.extend(super::types::Labels.translate(b"\nPlease configure some before playing."));
                    host.banners.open_dialog(painter, &text)?;
                }
                host.performance.audio.output().trigger("notice.ogg".into());
                Ok(())
            }
            Self::Practice(panel) => {
                let session = &mut *host.performance;
                panel.start(&session.audio, painter, session.controllers.router())
            }
            Self::Playlist { list, art } => list.start(host, art),
            Self::Songs(picker) => picker.enter(host, painter),
            Self::Players(players) => players.enter(host, painter),
            Self::Audio(screen) => screen.open(painter, host),
            Self::Folders(picker) => picker.open(painter, host),
        }
    }

    pub(crate) fn leave(&mut self, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Stage(stage) => sing::leave_stage(stage, host)?,
            Self::Intro(intro) => intro.unbind(),
            Self::Practice(panel) => panel.leave(host.performance.controllers.router()),
            Self::Playlist { list, art } => list.leave(host, art)?,
            Self::Songs(picker) => picker.close(),
            Self::Players(players) => players.leave(host),
            Self::Audio(screen) => screen.clear(),
            Self::Folders(picker) => {
                picker.close();
                host.rescan()?;
            }
        }
        Ok(())
    }

    pub fn key(&mut self, host: &mut PanelHost<'_>, event: &ScreenInput<'_>) -> AssetResult<()> {
        match self {
            Self::Stage(stage) => sing::run_stage(stage, host, |stage, host| sing::stage_input(stage, host, event))?,
            Self::Intro(intro) => intro.key(host, event)?,
            Self::Songs(picker) => picker.key(host, event)?,
            Self::Players(players) => players.key(host, event)?,
            Self::Practice(_) | Self::Playlist { .. } => {}
            Self::Audio(screen) => screen.active().key(host, event)?,
            Self::Folders(_) => paths_key(host, event)?,
        }
        Ok(())
    }

    pub fn navigate(&mut self, host: &mut PanelHost<'_>, event: &Navigation) -> AssetResult<()> {
        match self {
            Self::Stage(stage) => sing::run_stage(stage, host, |stage, host| sing::stage_event(stage, host, event))?,
            Self::Intro(intro) => intro.dispatch(host, event.button)?,
            Self::Practice(_) => {
                let session = &mut *host.performance;
                host.desktop
                    .practice(session.controllers.router(), session.audio.output(), event);
            }
            Self::Audio(screen) => screen.active().dispatch(host, event.button)?,
            Self::Playlist { list, .. } => list.dispatch(host, event.button, event.menu)?,
            Self::Songs(picker) => picker.navigate(host, event)?,
            Self::Players(players) => players.navigate(host, event.button)?,
            Self::Folders(picker) => picker.control(host, event.button)?,
        }
        Ok(())
    }

    pub(crate) fn prepare(&mut self, host: &mut PanelHost<'_>) -> AssetResult<()> {
        match self {
            Self::Stage(stage) => sing::run_stage(stage, host, sing::prepare_stage),
            Self::Songs(picker) => picker
                .art
                .prepare_media(host.performance.audio.output(), host.system.painter),
            _ => Ok(()),
        }
    }

    pub(crate) fn draw(&mut self, host: &mut PanelHost<'_>) -> AssetResult<()> {
        let painter = host.system.painter;

        match self {
            Self::Stage(stage) => sing::run_stage(stage, host, sing::render_stage),
            Self::Intro(intro) => {
                let window = &mut *host.window()?;
                let ticks = crate::sdl::System::ticks();
                intro.paint(painter, window, ticks)?;
                #[cfg(feature = "webserver")]
                if intro.notice(
                    painter
                        .settings()
                        .read("game/webserver_access", super::types::Item::count)?
                        .into(),
                ) {
                    let (text, url) = host.status_text();
                    intro.draw_notice(painter, window, &text, url.as_deref())?;
                }
                Ok(())
            }
            Self::Practice(panel) => panel.draw(host.performance.audio.inputs(), &mut *host.window()?, painter),
            Self::Playlist { list, art } => list.draw(host, art, painter, &mut *host.window()?),
            Self::Songs(picker) => picker.draw(host, painter, &mut *host.window()?),
            Self::Players(players) => players.draw(host, painter, &mut *host.window()?),
            Self::Audio(screen) => screen.paint(painter, &mut *host.window()?),
            Self::Folders(picker) => picker.paint(painter, &mut *host.window()?),
        }
    }
}
