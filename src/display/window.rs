//! SDL may send several notifications for one resize. Consume them together
//! after the event queue drains, preserving the last measured windowed origin.
use super::types::Rect;

#[derive(Debug)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub fullscreen: bool,
    pub pending: bool,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum WindowAction {
    Ignore,
    SavePosition,
    Maximize,
    Restore,
}
#[derive(Debug)]
pub struct Resize {
    pub toggle: bool,
    pub restore: bool,
    pub update: bool,
}
#[derive(Debug, Default)]
pub struct Placement {
    pub window: Rect,
    pub moved: bool,
    pub resized: bool,
    pub origin_x: i32,
    pub origin_y: i32,
}

pub(crate) fn window_state() -> WindowState {
    WindowState {
        fullscreen: false,
        pending: true,
        x: 0,
        y: 0,
    }
}

impl WindowState {
    pub fn event(&mut self, id: u8, mac: bool) -> WindowAction {
        // SDL2 window event values are checked at the native boundary.
        match id {
            4 => return WindowAction::SavePosition,
            8 if mac => return WindowAction::Maximize,
            9 if mac => return WindowAction::Restore,
            1 | 5 | 6 | 8 | 9 => self.pending = true,
            _ => {}
        }
        WindowAction::Ignore
    }

    pub fn resize(&mut self, fullscreen: bool) -> Resize {
        // A mode change alone does not force a resize. SDL sends the actual
        // new dimensions in subsequent events, sometimes a frame later.
        let toggle = self.fullscreen != fullscreen;
        self.fullscreen = fullscreen;
        Resize {
            toggle,
            restore: toggle && !fullscreen,
            update: std::mem::take(&mut self.pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_events_coalesce_and_moves_only_save_the_preference() {
        let mut state = window_state();
        assert!(state.resize(false).update);
        for id in 0..=u8::MAX {
            let action = state.event(id, false);
            assert_eq!(action == WindowAction::SavePosition, id == 4);
            assert_eq!(state.resize(false).update, matches!(id, 1 | 5 | 6 | 8 | 9));
        }
        state.event(5, false);
        state.event(6, false);
        assert!(state.resize(false).update);
        assert!(!state.resize(false).update);
    }

    #[test]
    fn mac_zoom_changes_mode_without_synthesizing_a_size_event() {
        let mut state = window_state();
        state.resize(false);
        assert_eq!(state.event(8, true), WindowAction::Maximize);
        let full = state.resize(true);
        assert!(full.toggle && !full.restore && !full.update);
        assert!(!state.resize(true).toggle);
        assert_eq!(state.event(9, true), WindowAction::Restore);
        let window = state.resize(false);
        assert!(window.toggle && window.restore && !window.update);
        assert!(!state.resize(false).restore);
    }

    #[test]
    fn fullscreen_start_preserves_the_windowed_origin() {
        let mut state = window_state();
        state.x = -1000;
        state.y = 25;
        let boot = state.resize(true);
        assert!(boot.toggle && boot.update && !boot.restore);
        state.event(4, false);
        state.event(6, false);
        let leave = state.resize(false);
        assert!(leave.toggle && leave.update && leave.restore);
        assert_eq!((state.x, state.y), (-1000, 25));
    }
}
