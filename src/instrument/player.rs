//! One joined controller owns its queue, chart selection and display resources.
//! Chart and output references are borrowed only while processing a frame.
use super::{
    BandSession, Neck, Overlay, Tracks, band_session, controls, neck, overlay, panel,
    panel::Command, tracks, types::*,
};
use crate::{
    assets, dance,
    guitar::{Mode, types::Settings},
    input::types::{DevType, SourceType},
    library::types::Chart,
    logging::{
        record,
        types::{Level, System},
    },
    recording::{Instrument, Options},
    settings::{Binding, types::Item as Setting},
    sing::types::BandFrame,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

enum Performance {
    Dance {
        session: Box<dance::Session>,
        lane: Box<dance::Lane>,
        penalty: Binding,
    },
    Band {
        neck: Box<Neck>,
        session: Box<BandSession>,
    },
}

pub(crate) struct Player {
    performance: Performance,
    controller_delay: Binding,
    ui: Controls,
    tracks: Box<Tracks>,
    mix_label: super::art::BandLabel,
    menu: Panel,
    overlay: Box<Overlay>,
    device: Claim,
}

impl Player {
    pub fn new(
        painter: &Painter,
        output: &Output,
        chart: &Chart,
        device: Claim,
        slot: usize,
    ) -> Result<Self> {
        let overlay = overlay();
        let menu = panel();
        let mut tracks = tracks(device.device);
        let ui = controls(painter, output)?;
        let dance = device.device == DevType::DancePad;
        let performance = if dance {
            Performance::Dance {
                session: dance::session(&chart.dance),
                lane: dance::lane(painter, &chart.dance, &mut tracks)?,
                penalty: painter.settings().setting("game/instrument_miss_penalty"),
            }
        } else {
            let drums = device.device == DevType::Drums;
            Performance::Band {
                neck: neck(painter, &mut tracks, &chart.band, slot, drums)?,
                session: band_session(Mode {
                    drums,
                    pro: painter
                        .settings()
                        .read("game/drum_promode", Setting::flag)?,
                    big_rock_ending: chart.has_bre,
                }),
            }
        };
        let mut player = Self {
            performance,
            controller_delay: painter.settings().setting("audio/controller_delay"),
            ui,
            tracks,
            mix_label: Default::default(),
            menu,
            overlay,
            device,
        };
        player.change_track(painter, chart)?;
        if dance {
            // The first dance menu starts on Ready. Subsequent mode changes
            // keep the track row selected.
            player.setup_join(painter)?;
        }
        Ok(player)
    }

    pub fn device(&self) -> DevType {
        self.device.device
    }
    fn keyboard(&self) -> bool {
        self.device.source.kind == SourceType::Keyboard
    }
    pub fn dead(&self) -> bool {
        self.ui.player.dead()
    }
    pub fn joining(&self, time: f64) -> bool {
        self.ui.player.joining(time)
    }
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.nav.open
    }
    pub fn close_menu(&mut self) {
        self.menu.nav.open = false;
    }
    pub fn track(&self) -> &str {
        self.tracks.current()
    }
    pub(crate) fn mix_track(&mut self, painter: &Painter) -> Result<&str> {
        Ok(self.mix_label.translate(painter, self.tracks.current())?)
    }
    pub fn mode_name(&self) -> String {
        self.tracks.mode_name(self.level(), self.keyboard())
    }

    pub fn score(&self) -> u32 {
        match &self.performance {
            Performance::Dance { session, .. } => session.displayed_score(),
            Performance::Band { session, .. } => session.displayed_score(),
        }
    }

    pub fn mix(&self) -> (f64, f64) {
        match &self.performance {
            Performance::Dance { .. } => (1., 0.),
            Performance::Band { session, .. } => session.mix(),
        }
    }

    fn level(&self) -> i32 {
        match &self.performance {
            Performance::Dance { session, .. } => session.level() as i32,
            Performance::Band { session, .. } => session.game().state().level as i32,
        }
    }

    fn setup_join(&mut self, painter: &Painter) -> Result<()> {
        if !self.menu.setup_join(painter, &self.tracks, self.level())? {
            return Err(self.missing_levels());
        }
        Ok(())
    }

    fn missing_levels(&self) -> Box<dyn std::error::Error> {
        format!("No difficulty levels found for track {}", self.track()).into()
    }

    fn refresh(&mut self, painter: &Painter) -> Result<()> {
        self.menu
            .refresh_join(painter, &self.tracks, self.level())?;
        Ok(())
    }

    fn select_level(&mut self, painter: &Painter, chart: &Chart, level: i32) -> Result<bool> {
        let track = self.tracks.current();
        match &mut self.performance {
            Performance::Dance { session, .. } => {
                if !session.select_level(&chart.dance, track, level) {
                    return Ok(false);
                }
                self.refresh(painter)?;
                Ok(true)
            }
            Performance::Band { session, .. } => {
                let part = &chart.band.parts[chart.band.part_index(track)?];
                Ok(session.select_part(part, level as u32))
            }
        }
    }

    fn change_track(&mut self, painter: &Painter, chart: &Chart) -> Result<()> {
        let search = match &mut self.performance {
            Performance::Dance { lane, .. } => {
                lane.set_mode(self.tracks.current())?;
                Search::Step
            }
            Performance::Band { neck, .. } if neck.has_skin() => Search::Keep,
            Performance::Band { .. } => Search::Initial,
        };
        let mut selected = false;
        for level in self.tracks.candidates(search, self.level(), 0) {
            if self.select_level(painter, chart, level)? {
                selected = true;
                break;
            }
        }
        if let Performance::Band { neck, .. } = &mut self.performance {
            if !selected {
                return Err(self.missing_levels());
            }
            neck.choose(painter, &self.tracks)?;
        }
        self.setup_join(painter)?;
        if search != Search::Initial {
            self.menu.nav.select(1, self.menu.rows.len());
        }
        Ok(())
    }

    fn adjust(&mut self, frame: &BandFrame) -> Result<()> {
        let change = self.tracks.adjust(&self.menu, self.level());
        match change.choice {
            Choice::Track => self.change_track(frame.painter, &frame.chart)?,
            Choice::Level => {
                self.select_level(frame.painter, &frame.chart, change.level)?;
            }
            Choice::Rejoin => {
                self.ui.player.unjoin(&mut self.menu);
                match &mut self.performance {
                    Performance::Dance { session, .. } => session.rejoin(),
                    Performance::Band { session, .. } => session.rejoin(),
                }
                self.setup_join(frame.painter)?;
                self.device.wake();
            }
            _ => {}
        }
        Ok(())
    }

    fn write_report(&self, frame: &mut BandFrame) -> Result<()> {
        let chart = &frame.chart;
        let root = &assets::locations().data;
        let settings = frame.painter.settings();
        let mut options = Options {
            instrument: Instrument::Dance,
            source: self.device.source.kind,
            delay: self.controller_delay.get().decimal()?.into(),
            settings: Settings::default(),
            lefty: false,
            pro: false,
            bre: false,
        };
        let file = match &self.performance {
            Performance::Dance {
                session, penalty, ..
            } => {
                options.settings.miss_penalty = penalty.get().flag()?;
                session.report().save_dance(
                    root,
                    &chart.filename,
                    frame.version,
                    options,
                    &chart.dance,
                )?
            }
            Performance::Band { session, .. } => {
                options.instrument = if session.game().drums() {
                    Instrument::Drums
                } else {
                    Instrument::Guitar
                };
                options.settings = settings.band_settings()?;
                options.lefty = self.menu.lefty;
                options.pro = session.game().pro_mode();
                options.bre = chart.has_bre;
                let notes = if chart.midi.bytes.is_empty() {
                    &chart.filename
                } else {
                    crate::library::native_path(&chart.midi.bytes)?
                };
                session
                    .report()
                    .save_band(root, notes, frame.version, options, &chart.band)?
            }
        };
        let mut line = b"Game report saved, path=".to_vec();
        line.extend(assets::locations().label_bytes(file.as_os_str().as_encoded_bytes())?);
        record(System::Instruments, Level::Notice, &line);
        let mut message = frame
            .painter
            .translate("Saved for a bug report:")?
            .into_bytes();
        message.push(b'\n');
        if let Some(name) = file.file_name() {
            message.extend(assets::narrow(std::path::PathBuf::from(name).into())?);
        }
        frame.banners.notice(&message);
        Ok(())
    }

    fn deliver(&mut self, frame: &mut BandFrame, batch: EventBatch) -> Result<()> {
        batch.deliver(|command| {
            match command {
                Command::Report => {
                    if let Err(error) = self.write_report(frame) {
                        record(
                            System::Instruments,
                            Level::Error,
                            format!("Cannot save the game report: {error}").as_bytes(),
                        );
                        let message = frame
                            .painter
                            .translate("Could not save the game for a bug report")?;
                        frame.banners.notice(message.as_bytes());
                    }
                }
                Command::Activate(screen) => frame.desktop.activate(screen),
                Command::Adjust => self.adjust(frame)?,
                Command::Refresh => self.refresh(frame.painter)?,
            }
            Ok(())
        })
    }

    pub(crate) fn engine(&mut self, frame: &mut BandFrame) -> Result<()> {
        let settings = frame.painter.settings();
        let time =
            frame.output.chart_position() - f64::from(self.controller_delay.get().decimal()?);
        if self.ui.player.show_pause_menu(self.menu.nav.open) {
            self.menu.setup_pause(frame.painter, true)?;
        }
        match &mut self.performance {
            Performance::Dance {
                session, penalty, ..
            } => {
                let penalty = penalty.get().flag()?;
                let timing = session.start_frame(time, penalty, &mut self.ui.player);
                if timing.stopped {
                    self.overlay.stopped(frame.painter.translate("STOP!")?);
                }
                // A pad can change mode and play the new chart in the same frame.
                let mut changed = false;
                while let Performance::Dance { session, .. } = &mut self.performance {
                    let batch = session.events(
                        &mut self.device,
                        &mut self.ui.player,
                        &mut self.menu,
                        &self.tracks,
                    );
                    if batch.end != BatchEnd::Adjust {
                        self.overlay.countdown(
                            &mut self.ui.player,
                            timing.time,
                            session.notes_begin(),
                        );
                        let streak = session.end_frame(changed, &mut self.ui.player);
                        if streak != 0 {
                            self.overlay
                                .streak(streak as u32, &frame.painter.translate("Streak!")?);
                        }
                        break;
                    }
                    self.deliver(frame, batch)?;
                    changed = true;
                }
            }
            Performance::Band { session, .. } => {
                let first = session.start_frame(time, settings.band_settings()?);
                self.overlay.countdown(&mut self.ui.player, time, first);
                let batch = session.events(
                    &mut self.device,
                    &mut self.ui.player,
                    &mut self.menu,
                    &self.tracks,
                    &mut self.overlay,
                    frame,
                )?;
                match batch.end {
                    BatchEnd::Adjust => self.deliver(frame, batch)?,
                    BatchEnd::Reopen => {
                        self.setup_join(frame.painter)?;
                        self.menu.nav.open = true;
                    }
                    _ => {}
                }
                if let Performance::Band { session, .. } = &mut self.performance {
                    session.finish(&mut self.ui.player, &mut self.overlay, frame)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn draw_menu(&mut self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        let keyboard = self.keyboard();
        self.menu.draw(
            painter,
            window,
            &mut self.ui.art,
            &self.overlay,
            self.device.device,
            keyboard,
        )
    }

    pub fn position(&mut self, center: f32, width: f32) {
        self.overlay.position(center, width);
    }

    pub(crate) fn draw(
        &mut self,
        frame: &BandFrame,
        window: &mut DrawState,
        time: f64,
    ) -> Result<()> {
        let beats = &frame.chart.timeline.beats;
        let menu = self.menu_open();
        match &mut self.performance {
            Performance::Dance { session, lane, .. } => lane.draw(
                frame.painter,
                window,
                session,
                &mut self.ui.art,
                &mut self.overlay,
                dance::types::LaneFrame { time, beats, menu },
            ),
            Performance::Band { session, neck } => neck.draw(
                window,
                session,
                &mut self.ui.art,
                &mut self.overlay,
                NeckScene {
                    painter: frame.painter,
                    output: frame.output,
                    beats,
                    time,
                    joining: self.ui.player.joining(time),
                    menu,
                    lefty: self.menu.lefty,
                },
            ),
        }
    }
}
