//! Players stay in join order, including equal scores and shared stems.
use super::{
    Stage,
    ffi::{BandAction, BandCanvas, Chart, Claim, Output, Painter, Window},
    lane,
};
use crate::instrument::{
    Player,
    ffi::{Primitives, primitives},
};
use std::pin::Pin;
type DrawResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct Band {
    pub(crate) views: Vec<Player>,
    gpu: Option<cxx::UniquePtr<Primitives>>,
}

/// Read mute before running any graph. Graph callbacks can change the
/// selected track, pause playback or change the screen for the next frame.
pub(crate) fn play_stage(
    stage: &mut Stage,
    mut host: std::pin::Pin<&mut impl super::Host>,
    time: f64,
) -> super::StageResult {
    stage.begin_mix();
    let mute = host.option("audio/mute_vocals_track")?;
    if host.chart().has_controllers() {
        let paused = host.output().paused();
        match stage.begin_band(time, paused) {
            BandAction::TogglePause => host.output().pause(!host.output().paused()),
            BandAction::Help => host
                .as_mut()
                .paint(stage, &super::StagePass::Help(super::help_alpha(time)))?,
            _ => {}
        }
        if !stage.instruments.empty() {
            stage.draw_band(host.as_mut().band_canvas()?, time)?;
        }
    }
    let mix = host.mix_inputs();
    mix.output.mix_stage(stage, mix.chart, mute);
    Ok(())
}

impl Stage {
    pub fn add_player(
        &mut self,
        painter: &Painter,
        output: &Output,
        chart: &Chart,
        device: Claim,
    ) -> DrawResult {
        let player = Player::new(painter, output, chart, device, self.instruments.size())?;
        self.instruments.views.push(player);
        Ok(())
    }
}

impl Band {
    pub fn size(&self) -> usize {
        self.views.len()
    }

    pub fn empty(&self) -> bool {
        self.views.is_empty()
    }

    pub fn clear(&mut self) {
        self.views.clear();
    }

    pub fn playing(&self) -> bool {
        self.views.iter().any(|view| !view.menu_open())
    }

    pub fn draw_menus(&mut self, painter: &Painter, mut window: Pin<&mut Window>) -> DrawResult {
        for view in &mut self.views {
            if view.menu_open() {
                view.draw_menu(painter, window.as_mut())?;
            }
        }
        Ok(())
    }
}

impl Stage {
    pub fn prepare_band(&mut self, time: f64) {
        let mut open = self.menu_open();
        prepare_menus(
            &mut open,
            self.instruments.views.iter_mut().map(|view| {
                let joining = view.joining(time);
                if !joining {
                    view.close_menu();
                }
                joining
            }),
        );
        self.set_menu(open);
    }

    fn begin_band(&mut self, time: f64, paused: bool) -> BandAction {
        self.instruments.views.retain(|view| !view.dead());
        let open = self.instruments.views.iter().any(|view| view.menu_open());
        self.band_action(time, !self.instruments.empty(), open, paused)
    }

    fn draw_band(
        &mut self,
        BandCanvas {
            mut window,
            mut frame,
        }: BandCanvas<'_>,
        time: f64,
    ) -> DrawResult {
        // Only a completed pass may reuse the batch. On an error its
        // destructor restores shader, texture and depth state immediately.
        let mut gpu = match self.instruments.gpu.take() {
            Some(batch) => batch,
            None => primitives()?,
        };
        let count = self.instruments.size();
        for index in 0..count {
            let view = &mut self.instruments.views[index];
            view.engine(&mut frame)?;
            let lane = lane(index, count);
            view.position(lane.center, lane.width);
            view.draw(&frame, window.as_mut(), gpu.pin_mut(), time)?;
            let track = frame.painter.translate(view.track())?;
            let (correctness, whammy) = view.mix();
            self.instrument(&track, correctness, whammy);
        }
        self.instruments.gpu = Some(gpu);
        Ok(())
    }
}

fn prepare_menus(open: &mut bool, members: impl Iterator<Item = bool>) {
    if !*open {
        return;
    }
    // A joining player dismisses the global menu. Finish the pass so
    // players after them still close their individual menus.
    for joining in members {
        if joining {
            *open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_closes_the_stage_menu_but_later_players_still_close_their_own() {
        let mut open = true;
        let mut visited = Vec::new();
        prepare_menus(
            &mut open,
            [false, true, false, true]
                .into_iter()
                .inspect(|value| visited.push(*value)),
        );
        assert!(!open);
        assert_eq!(visited, [false, true, false, true]);
        prepare_menus(&mut open, std::iter::once_with(|| panic!("no global menu")));
    }

    #[test]
    fn stage_menu_remains_open_when_everyone_is_playing() {
        let mut open = true;
        prepare_menus(&mut open, [false, false].into_iter());
        assert!(open);
        prepare_menus(&mut open, std::iter::empty());
        assert!(open);
    }
}

#[test]
fn an_empty_stage_shows_help_only_before_the_join_cutoff() {
    let mut stage = Stage::default();
    stage.prepare_band(-1.);
    assert_eq!(stage.begin_band(-0.501, false), BandAction::Help);
    assert_eq!(stage.begin_band(-0.5, false), BandAction::None);
    stage.clear_views();
    assert!(stage.instruments.empty());
    assert!(stage.singers.empty());
}
