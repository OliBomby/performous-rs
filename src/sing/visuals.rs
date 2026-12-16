//! Stage resources stay on the display thread. The song and instrument
//! selectors can outlive a graphics reload, including the active lyric run.
use super::{Stage, ffi::*, place_hud};
use crate::{
    charts::ffi::VocalParts,
    graph::{
        self,
        ffi::{ProgressBar, SingTheme, Texture},
    },
    logging::{
        self,
        ffi::{Level, System},
    },
    menu::Popup,
    playback::Singers,
};
use cxx::SharedPtr;
use std::pin::Pin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct Visuals {
    theme: Option<Box<SingTheme>>,
    lyrics: Option<Box<SingTheme>>,
    pub(super) popup: Popup,
    pause: SharedPtr<Texture>,
    pub(super) player: SharedPtr<Texture>,
    help: SharedPtr<Texture>,
    progress: Option<ProgressBar>,
}

impl Default for Visuals {
    fn default() -> Self {
        Self {
            theme: None,
            lyrics: None,
            popup: Popup::default(),
            pause: SharedPtr::null(),
            player: SharedPtr::null(),
            help: SharedPtr::null(),
            progress: None,
        }
    }
}

impl Visuals {
    pub(super) fn clear_views(&mut self) {
        self.lyrics = None;
        self.help = SharedPtr::null();
        self.pause = SharedPtr::null();
        self.player = SharedPtr::null();
    }

    pub(super) fn release_theme(&mut self) {
        self.popup.clear();
        self.theme = None;
        // The progress bar is replaced on the next load.
    }
}

impl Stage {
    pub fn reload(&mut self, painter: &Painter, prompts: Prompts) -> Result<()> {
        let theme = Box::new(graph::sing_theme(painter)?);
        if !self.singers.empty() && self.visuals.lyrics.is_none() {
            // The first reload detaches the original theme. A second reload
            // must not replace the labels still used by the same singers.
            self.visuals.lyrics = self.visuals.theme.take();
        }
        self.visuals.theme = Some(theme);
        self.set_prompts(prompts);
        self.visuals.popup.reload(painter)?;
        self.visuals.pause = painter.image("sing_pause.svg")?;
        self.visuals.player = painter.image("sing_pbox.svg")?;
        self.visuals.help = painter.image("instrumenthelp.svg")?;
        self.visuals.progress = Some(graph::song_progress(painter)?);
        Ok(())
    }

    pub fn setup_vocals(
        &mut self,
        painter: &Painter,
        parts: &VocalParts,
        singers: &mut Singers,
        board: &mut Board,
        audio: &Session,
        mode: u32,
    ) -> Result<()> {
        let voices = singers.select_parts(self, parts);
        if !voices.visible.is_empty() {
            self.visuals.lyrics = None;
            self.singers.load(painter, parts, &voices, mode)?;
            logging::record(
                System::SINGING,
                Level::Debug,
                format!("Vocal layout order={} (top-to-bottom)", voices.layout_names).as_bytes(),
            );
        }
        board.start_vocals(singers, audio.inputs(), parts, &voices, audio.output())?;
        Ok(())
    }

    pub fn reset_lyrics(&mut self) {
        self.singers.reset();
    }

    pub fn borders(
        &self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        offset: f32,
    ) -> Result<()> {
        let Some(theme) = &self.visuals.theme else {
            return Ok(());
        };
        let mut bottom = painter.area(&theme.bg_bottom);
        bottom.fixed_width(1.).bottom_at(offset);
        painter.image_at(window.as_mut(), &theme.bg_bottom, &bottom)?;
        let mut top = painter.area(&theme.bg_top);
        top.fixed_width(1.).top_at(-offset);
        painter.image_at(window, &theme.bg_top, &top)?;
        Ok(())
    }

    pub fn draw_help(&self, painter: &Painter, window: Pin<&mut Window>, alpha: f32) -> Result<()> {
        if let Some(help) = self.visuals.help.as_ref() {
            painter.alpha(window, alpha, |window| {
                painter.image_at(window, help, &painter.area(help))
            })?;
        }
        Ok(())
    }

    pub fn draw_voices(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        parts: &VocalParts,
        singers: &mut Singers,
        frame: VocalFrame,
    ) -> Result<()> {
        if let Some(theme) = self
            .visuals
            .lyrics
            .as_deref_mut()
            .or(self.visuals.theme.as_deref_mut())
        {
            self.singers
                .draw(painter, window, parts, singers, theme, frame)?;
        }
        Ok(())
    }

    pub fn draw_clock(
        &mut self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        chart: &Chart,
        hud: &Hud,
    ) -> Result<()> {
        let (Some(theme), Some(progress)) = (&mut self.visuals.theme, &mut self.visuals.progress)
        else {
            return Ok(());
        };
        place_hud(
            &mut progress.dimensions,
            &mut theme.timer.dimensions,
            &mut theme.songinfo.dimensions,
        );
        progress.paint(
            painter,
            window.as_mut(),
            hud.timer.progress,
            hud.timer.ready,
        )?;
        self.prepare_labels(chart, hud);
        if let Some(theme) = &mut self.visuals.theme {
            theme
                .timer
                .draw_bytes(painter, window, self.clock.as_bytes())?;
        }
        Ok(())
    }

    pub fn draw_title(&mut self, painter: &Painter, window: Pin<&mut Window>) -> Result<()> {
        if let Some(theme) = &mut self.visuals.theme {
            theme
                .songinfo
                .draw_bytes(painter, window, self.song_info.as_bytes())?;
        }
        Ok(())
    }
}
