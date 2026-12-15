//! Each panel keeps its state between visits. Reloading graphics must
//! preserve practice playback, the current intro menu and its notice timer.
use super::{
    ffi::{Discovery, Labels, Navigation, Painter, PanelHost, ScreenInput, Window},
    folders::{FolderPicker, folder_picker},
    paths_key,
};
use crate::{
    audio::{PracticePanel, practice_panel},
    browser::Picker,
    devices::{DeviceScreen, device_screen},
    graph::AssetResult,
    playlist,
    profiles::PlayerScreen,
};
use std::pin::Pin;

#[derive(Clone, Copy)]
pub(crate) enum PanelKind {
    Intro,
    Songs,
    Practice,
    AudioDevices,
    Paths,
    Players,
    Playlist,
}

pub enum PanelScreen {
    Intro(Box<super::Intro>),
    Practice(Box<PracticePanel>),
    Audio(Box<DeviceScreen>),
    Folders(Box<FolderPicker>),
    Players(PlayerScreen),
    Songs(Picker),
    Playlist {
        list: Box<playlist::List>,
        art: Box<playlist::Art>,
    },
}

pub(crate) fn panel_screen(kind: PanelKind, painter: &Painter) -> AssetResult<Box<PanelScreen>> {
    Ok(Box::new(match kind {
        PanelKind::Playlist => PanelScreen::Playlist {
            list: playlist::list(),
            art: playlist::art(),
        },
        PanelKind::Songs => PanelScreen::Songs(Picker::new()),
        PanelKind::Intro => PanelScreen::Intro(super::intro()),
        PanelKind::Practice => PanelScreen::Practice(practice_panel()),
        PanelKind::AudioDevices => PanelScreen::Audio(device_screen(painter)?),
        PanelKind::Players => PanelScreen::Players(PlayerScreen::new()),
        PanelKind::Paths => PanelScreen::Folders(folder_picker()),
    }))
}

impl PanelScreen {
    pub fn is_intro(&self) -> bool {
        matches!(self, Self::Intro(_))
    }

    pub fn enter(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        painter: &Painter,
        discovery: &Discovery,
        labels: &Labels,
        reload: bool,
    ) -> AssetResult<()> {
        if reload {
            if let Self::Songs(picker) = self {
                return picker.art.reload(painter);
            }
            if let Self::Playlist { art, .. } = self {
                return art.reload(painter);
            }
            if let Self::Intro(intro) = self {
                return intro.reload(painter);
            }
            if let Self::Practice(panel) = self {
                return panel.reload(painter);
            }
            self.leave(host.as_mut())?;
        }
        match self {
            Self::Intro(intro) => {
                host.as_mut().banners().show_logo(true);
                if intro.open(host.audio(), painter)? {
                    let mut text = labels.translate(b"No playback devices could be used.\n")?;
                    text.extend(labels.translate(b"\nPlease configure some before playing.")?);
                    host.as_mut().banners().open_dialog(painter, &text)?;
                }
                intro.reload(painter)?;
                intro.notice_access = painter
                    .settings()
                    .read("game/webserver_access", super::ffi::Item::count)?
                    .into();
                host.audio().output().trigger("notice.ogg".into());
                Ok(())
            }
            Self::Practice(panel) => {
                let access = host.practice_access();
                panel.start(access.audio, painter, access.router)
            }
            Self::Playlist { list, art } => list.start(host.playlist_host(), art),
            Self::Songs(picker) => picker.enter(host.picker_host(), painter),
            Self::Players(players) => players.enter(host.entry_host(), painter),
            Self::Audio(screen) => screen.open(painter, host, discovery, labels),
            Self::Folders(picker) => picker.open(painter, host.options()),
        }
    }

    pub fn leave(&mut self, host: Pin<&mut PanelHost>) -> AssetResult<()> {
        match self {
            Self::Intro(intro) => intro.unbind(),
            Self::Practice(panel) => panel.leave(host.practice_access().router),
            Self::Playlist { list, art } => list.leave(host.playlist_host(), art)?,
            Self::Songs(picker) => picker.close(),
            Self::Players(players) => players.leave(host.entry_host())?,
            Self::Audio(screen) => screen.clear(),
            Self::Folders(picker) => {
                picker.close();
                host.rescan()?;
            }
        }
        Ok(())
    }

    pub fn key(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        match self {
            Self::Intro(intro) => intro.key(host.options(), event)?,
            Self::Songs(picker) => picker.key(host.picker_host(), event)?,
            Self::Players(players) => players.key(host.entry_host(), event)?,
            Self::Practice(_) | Self::Playlist { .. } => {}
            Self::Audio(screen) => screen.active().key(&mut host, event)?,
            Self::Folders(_) => paths_key(host.options(), event)?,
        }
        Ok(())
    }

    pub fn navigate(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        event: &Navigation,
    ) -> AssetResult<()> {
        match self {
            Self::Intro(intro) => intro.dispatch(host.options(), event.button)?,
            Self::Practice(_) => {
                let access = host.practice_access();
                access
                    .desktop
                    .practice(access.router, access.audio.output(), event)?;
            }
            Self::Audio(screen) => screen.active().dispatch(&mut host, event.button)?,
            Self::Playlist { list, .. } => {
                list.dispatch(host.playlist_host(), event.button, event.menu)?
            }
            Self::Songs(picker) => picker.navigate(host.picker_host(), event)?,
            Self::Players(players) => players.navigate(host.entry_host(), event.button)?,
            Self::Folders(picker) => picker.control(host.options(), event.button)?,
        }
        Ok(())
    }

    pub fn prepare(
        &mut self,
        audio: &crate::devices::Session,
        painter: &Painter,
    ) -> AssetResult<()> {
        if let Self::Songs(picker) = self {
            picker.art.prepare_media(audio.output(), painter)?;
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        mut host: Pin<&mut PanelHost>,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        backgrounds: &mut crate::assets::Backgrounds,
    ) -> AssetResult<()> {
        match self {
            Self::Intro(intro) => {
                let ticks = host.ticks();
                intro.paint(
                    painter,
                    window.as_mut(),
                    host.as_mut().options().labels(),
                    ticks,
                )?;
                #[cfg(feature = "webserver")]
                if intro.notice(intro.notice_access) {
                    intro.draw_notice(painter, window, &host.status_text()?)?;
                }
                Ok(())
            }
            Self::Practice(panel) => panel.draw(host.audio().inputs(), window, painter),
            Self::Playlist { list, art } => {
                list.draw(host.playlist_host(), art, painter, window, backgrounds)
            }
            Self::Songs(picker) => picker.draw(host.picker_host(), painter, window),
            Self::Players(players) => players.draw(host.entry_host(), painter, window),
            Self::Audio(screen) => screen.paint(painter, window),
            Self::Folders(picker) => picker.paint(painter, window),
        }
    }
}
