//! Map a device event before passing it on to the menu or scoring engine.
use super::types::{Action, BatchEnd, Control, Dispatch, EventBatch, Panel, Participation, Route};
use crate::input::{
    GENERIC_CANCEL, GENERIC_START, GUITAR_GODMODE, GUITAR_GREEN, GUITAR_PICK_DOWN, GUITAR_PICK_UP,
    GUITAR_RED, GUITAR_WHAMMY,
    types::{Claim, DevType, NavButton, SourceType},
};

const PANELS: u32 = 10;

/// Pair the controller-delay-adjusted audio position with the monotonic clock.
/// Device profile latency is already included in the event timestamp.
#[derive(Default)]
pub(crate) struct InputClock {
    pub song: f64,
    ticks: i64,
}

impl InputClock {
    pub fn new(song: f64) -> Self {
        Self {
            song,
            ticks: crate::animation::ticks(),
        }
    }

    fn at(&self, timestamp: i64) -> f64 {
        // Synthetic wake events have no hardware timestamp.
        if timestamp == 0 {
            return self.song;
        }
        self.song - self.ticks.saturating_sub(timestamp) as f64 / 1e9
    }
}

fn navigation(nav: NavButton, dance: bool) -> Action {
    match nav {
        NavButton::START if dance => Action::Close,
        NavButton::START | NavButton::RIGHT => Action::Increase,
        NavButton::CANCEL => Action::Close,
        NavButton::UP => Action::Previous,
        NavButton::DOWN => Action::Next,
        NavButton::LEFT => Action::Decrease,
        _ => Action::Idle,
    }
}

impl EventBatch {
    pub(crate) fn done(end: BatchEnd) -> Self {
        Self {
            end,
            responses: Default::default(),
        }
    }
}

impl Panel {
    pub(crate) fn process_menu(
        &mut self,
        route: &Route,
        tracks: &super::Tracks,
    ) -> Option<EventBatch> {
        // Only menu adjustments can trigger an external action. A Start
        // press may open the pad menu and still play the same event.
        let adjust = route.dispatch == Dispatch::Adjust;
        if route.action == Action::Idle && route.fret_action == 0 {
            return adjust.then(|| EventBatch::done(BatchEnd::Adjust));
        }
        let responses = self.apply(route, tracks);
        adjust.then_some(EventBatch {
            end: BatchEnd::Adjust,
            responses,
        })
    }
}

impl Participation {
    pub fn unjoin(&mut self, menu: &mut Panel) {
        *self = super::participate(f64::NAN);
        menu.rejoin = false;
    }
    pub(crate) fn next_input(
        &mut self,
        device: &mut Claim,
        menu: &Panel,
        clock: &InputClock,
    ) -> Option<(Route, f64, f64)> {
        let event = device.events.next_event()?;
        let control = Control {
            device: device.device,
            keyboard: device.source.kind == SourceType::KEYBOARD,
            lefty: menu.lefty,
            menu: menu.nav.open,
            source: event.source.kind,
            nav: event.nav,
            button: event.button,
            value: event.value,
        };
        let time = clock.at(event.time);
        Some((self.route(control, time), event.value, time))
    }

    pub fn route(&mut self, event: Control, time: f64) -> Route {
        self.active();
        let pressed = event.value != 0.0;
        let mut route = Route {
            button: event.button,
            panel: event.button,
            hold: false,
            flash: false,
            action: Action::Idle,
            fret_action: 0,
            dispatch: Dispatch::Play,
        };
        if event.device == DevType::DANCEPAD {
            // Releases still finish holds while a menu is open.
            if event.menu && pressed {
                route.action = navigation(event.nav, true);
                route.dispatch = Dispatch::Adjust;
            } else {
                if pressed && matches!(event.nav, NavButton::CANCEL | NavButton::START) {
                    route.action = Action::Open;
                }
                if route.button >= PANELS {
                    route.dispatch = Dispatch::Skip;
                }
            }
            return route;
        }

        let drums = event.device == DevType::DRUMS;
        let layer = event.button >> 8;
        let number = event.button & 255;
        if drums {
            // The kick and green cymbal keep their positions. MIDI is already mapped.
            if event.lefty
                && event.source != SourceType::MIDI
                && matches!((layer, number), (0..=1, 1..=4) | (2, 2..=3))
            {
                route.button = layer << 8 | (5 - number);
            }
            route.panel = route.button & 255;
        } else {
            route.panel = match event.button {
                GUITAR_PICK_UP | GUITAR_PICK_DOWN => 0,
                _ => number + 1,
            };
        }
        if layer < 8 && route.panel < PANELS {
            route.hold = !drums && route.panel > 0;
            route.flash = pressed;
        }

        if event.menu {
            route.dispatch = Dispatch::Adjust;
            if pressed {
                route.action = navigation(event.nav, false);
                if !drums {
                    // Fret actions run after any regular navigation on the same event.
                    route.fret_action = match event.button {
                        GUITAR_GREEN => -1,
                        GUITAR_RED => 1,
                        _ => 0,
                    };
                }
            }
        } else if time < -2.0 && pressed && !matches!(route.button, GUITAR_WHAMMY | GUITAR_GODMODE)
        {
            route.dispatch = Dispatch::Reopen;
        } else if !event.keyboard {
            match route.button {
                GENERIC_CANCEL => route.button = GUITAR_GODMODE,
                GENERIC_START => {
                    if pressed {
                        route.action = Action::Open;
                    }
                    route.dispatch = Dispatch::Skip;
                }
                _ => (),
            }
        }
        route
    }
}

#[test]
fn rejoining_clears_the_player_and_queues_a_wake_after_pending_input() {
    use crate::input::{self, types::Source};
    let mut device = Claim {
        device: DevType::GUITAR,
        source: Source {
            kind: SourceType::KEYBOARD,
            device: 1,
            channel: 0,
        },
        events: input::queue(),
    };
    let mut player = super::participate(1.);
    player.ready = true;
    player.countdown = 0;
    let mut menu = super::panel();
    menu.rejoin = true;
    let mut event = device.source.raw(3, 0., 17);
    event.button = GUITAR_RED;
    device.events.push(event);
    player.unjoin(&mut menu);
    assert!(player.dead());
    assert!(!player.ready && !menu.rejoin);
    assert_eq!(player.countdown, 3);
    device.wake();
    assert_eq!(device.events.next_event().unwrap().button, GUITAR_RED);
    let wake = device.events.next_event().unwrap();
    assert_eq!(wake.source.kind, SourceType::NONE);
    assert_eq!(wake.device, DevType::GENERIC);
    assert_eq!(wake.button, input::GENERIC_UNASSIGNED);
    assert_eq!(wake.nav, NavButton::NONE);
    assert_eq!((wake.hw, wake.value, wake.time), (0, 0., 0));
    assert!(device.events.next_event().is_none());
}
