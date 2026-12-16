//! Audio device configuration. A save restarts PortAudio before comparing
//! the requested routes with the streams that actually opened.
use super::{
    Assignment,
    ffi::{Action, Field, NavButton},
};
use crate::menu::{
    ffi::{Shortcut, Style},
    settings_key,
};
use crate::settings::ffi::Control;
use std::pin::Pin;

use super::ffi::Route;
use crate::{game::ffi::ScreenInput, graph::AssetResult, menu::ffi::PanelHost, settings::Binding};

// The stream restart replaces the session's routes. Borrow them only
// after music has resumed and release them before posting a notice.
pub(crate) trait Panel {
    fn notice(&mut self, message: &str) -> AssetResult<()>;
    fn intro(&mut self) -> AssetResult<()>;
    fn pause(&mut self);
    fn preferences(&self) -> Binding;
    fn save(&mut self) -> AssetResult<()>;
    fn restart(&mut self) -> AssetResult<()>;
    fn music(&mut self) -> AssetResult<()>;
    fn routes(&mut self) -> &[Route];
}

impl Panel for Pin<&mut PanelHost<'_>> {
    fn notice(&mut self, message: &str) -> AssetResult<()> {
        let setup = self.as_mut().panel_setup();
        let text = setup.painter.translate(message)?;
        setup
            .host
            .banners()
            .open_dialog(setup.painter, text.as_bytes())
    }
    fn intro(&mut self) -> AssetResult<()> {
        Ok(self.views().activate("Intro")?)
    }
    fn pause(&mut self) {
        self.audio().toggle_pause();
    }
    fn preferences(&self) -> Binding {
        self.painter().settings().setting("audio/devices")
    }
    fn save(&mut self) -> AssetResult<()> {
        self.as_mut().save_config(false)
    }
    fn restart(&mut self) -> AssetResult<()> {
        let setup = self.as_mut().panel_setup();
        setup.host.audio_mut().restart_audio(
            setup.discovery,
            setup.labels,
            setup.painter.settings(),
        )
    }
    fn music(&mut self) -> AssetResult<()> {
        self.audio().menu_music(self.painter().settings())
    }
    fn routes(&mut self) -> &[Route] {
        self.audio().inputs().routes()
    }
}

const MANUAL_WARNING: &str = concat!(
    "It seems you have some manual configurations\n",
    "incompatible with this user interface.\n",
    "Saving these settings will override\n",
    "all existing audio device configuration.\n",
    "Your other options changes will be saved too.",
);

fn set_lines(control: &mut Control, lines: Vec<String>) {
    control.text.clear();
    control.text.extend(lines.into_iter().map(|line| Field {
        bytes: line.into_bytes(),
    }));
}

impl Assignment {
    pub(crate) fn enter(&mut self, panel: &mut impl Panel) -> AssetResult<()> {
        if self.grid.rows.is_empty() {
            panel.notice("No audio devices found!")?;
            panel.intro()?;
            return Ok(());
        }
        let binding = panel.preferences();
        let item = binding.get();
        if !item.at_default(false)? {
            item.check_list()?;
            let lines = item
                .value
                .text
                .iter()
                .map(|field| std::str::from_utf8(&field.bytes).map(str::to_owned))
                .collect::<Result<Vec<_>, _>>()?;
            if self.incompatible(&lines) {
                panel.notice(MANUAL_WARNING)?;
            }
        }
        self.load(panel.routes());
        Ok(())
    }

    fn reopen(&mut self, panel: &mut impl Panel) -> AssetResult<bool> {
        panel.save()?;
        panel.restart()?;
        panel.music()?;
        let ok = self.load(panel.routes());
        if !ok {
            panel.notice("Some devices failed to open!")?;
        }
        Ok(ok)
    }

    pub(crate) fn dispatch(
        &mut self,
        panel: &mut impl Panel,
        button: NavButton,
    ) -> AssetResult<()> {
        match self.navigate(button) {
            Action::Cancel => panel.intro()?,
            Action::Pause => panel.pause(),
            Action::Save => {
                {
                    let binding = panel.preferences();
                    let mut item = binding.edit();
                    item.check_list()?;
                    set_lines(&mut item.value, self.config());
                }
                if self.reopen(panel)? {
                    panel.intro()?;
                }
            }
            Action::Idle => (),
        }
        Ok(())
    }

    pub(crate) fn key(
        &mut self,
        panel: &mut impl Panel,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        if event.pressed && !self.grid.rows.is_empty() {
            let cmd = settings_key(Style::Audio, 0, event);
            if cmd.action == Shortcut::Reset {
                // Restart using the defaults without copying the UI over them.
                panel.preferences().edit().restore(cmd.system);
                self.reopen(panel)?;
            }
        }
        Ok(())
    }
}

#[test]
fn replacing_audio_routes_preserves_the_reset_targets() {
    let mut control = Control::default();
    control.append(b"old");
    control.factory_text = control.text.clone();
    control.system_text = control.text.clone();
    set_lines(&mut control, vec!["out=2".into(), "mic=Blue".into()]);
    assert_eq!(control.text.len(), 2);
    assert_eq!(control.text[1].bytes, b"mic=Blue");
    set_lines(&mut control, Vec::new());
    assert!(control.text.is_empty());
    assert_eq!(control.system_text[0].bytes, b"old");
    assert_eq!(control.factory_text, control.system_text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        devices::{assignment, ffi::Device},
        input::ffi::NavButton,
        settings::blank_item,
    };

    struct Mixer {
        item: Binding,
        opened: Vec<Route>,
        calls: Vec<&'static str>,
        fail_restart: bool,
    }

    impl Panel for Mixer {
        fn notice(&mut self, message: &str) -> AssetResult<()> {
            self.calls.push(match message {
                "No audio devices found!" => "missing",
                "Some devices failed to open!" => "failed",
                "It seems you have some manual configurations\nincompatible with this user interface.\nSaving these settings will override\nall existing audio device configuration.\nYour other options changes will be saved too." => "manual",
                other => panic!("unexpected notice {other}"),
            });
            Ok(())
        }
        fn intro(&mut self) -> AssetResult<()> {
            self.calls.push("intro");
            Ok(())
        }
        fn pause(&mut self) {
            self.calls.push("pause");
        }
        fn preferences(&self) -> Binding {
            self.item.clone()
        }
        fn save(&mut self) -> AssetResult<()> {
            self.calls.push("write");
            Ok(())
        }
        fn restart(&mut self) -> AssetResult<()> {
            self.calls.push("restart");
            if self.fail_restart {
                return Err("unavailable".into());
            }
            Ok(())
        }
        fn music(&mut self) -> AssetResult<()> {
            self.calls.push("music");
            Ok(())
        }
        fn routes(&mut self) -> &[Route] {
            self.calls.push("routes");
            &self.opened
        }
    }

    fn mixer() -> Mixer {
        Mixer {
            item: Binding::new(blank_item("string_list")),
            opened: vec![],
            calls: vec![],
            fail_restart: false,
        }
    }
    fn output() -> Route {
        Route {
            index: 17,
            name: "OUT".into(),
        }
    }
    fn usb() -> Assignment {
        assignment(
            vec![Device {
                id: 1,
                index: 17,
                name: "USB".into(),
                flex: "USB".into(),
                inputs: 2,
                outputs: 2,
            }],
            vec![],
        )
    }

    #[test]
    fn unavailable_and_manual_routes_warn_before_navigation_or_loading() {
        let mut panel = mixer();
        assignment(vec![], vec![]).enter(&mut panel).unwrap();
        assert_eq!(panel.calls, ["missing", "intro"]);
        panel.calls.clear();
        set_lines(
            &mut panel.item.edit().value,
            vec!["out=1".into(), "out=2".into()],
        );
        panel.opened.push(output());
        usb().enter(&mut panel).unwrap();
        assert_eq!(panel.calls, ["manual", "routes"]);
    }

    #[test]
    fn save_checks_the_new_routes_and_both_reset_shortcuts_keep_their_defaults() {
        let mut panel = mixer();
        let mut view = usb();
        panel.opened.push(output());
        view.enter(&mut panel).unwrap();
        panel.item.edit().value.factory_text.push(Field {
            bytes: b"F".to_vec(),
        });
        panel.item.edit().value.system_text.push(Field {
            bytes: b"S".to_vec(),
        });
        panel.opened.clear();
        panel.calls.clear();
        view.dispatch(&mut panel, NavButton::START).unwrap();
        assert_eq!(
            panel.calls,
            ["write", "restart", "music", "routes", "failed"]
        );
        assert_eq!(
            panel.item.edit().value.text,
            [Field {
                bytes: br#"dev="USB" out=2"#.to_vec()
            }]
        );
        panel.opened.push(output());
        for (modifiers, expected) in [(0x140, b"F"), (0x40, b"S")] {
            panel.calls.clear();
            let key = crate::game::desktop().screen_input(0x300, 21, modifiers, 0x40, b"");
            view.key(&mut panel, &key).unwrap();
            assert_eq!(panel.calls, ["write", "restart", "music", "routes"]);
            assert_eq!(
                panel.item.edit().value.text,
                [Field {
                    bytes: expected.to_vec()
                }]
            );
        }
        panel.calls.clear();
        view.dispatch(&mut panel, NavButton::START).unwrap();
        assert_eq!(
            panel.calls,
            ["write", "restart", "music", "routes", "intro"]
        );
    }

    #[test]
    fn restart_error_skips_music_route_lookup_and_exit() {
        let mut panel = mixer();
        panel.fail_restart = true;
        let err = usb().dispatch(&mut panel, NavButton::START).unwrap_err();
        assert_eq!(err.to_string(), "unavailable");
        assert_eq!(panel.calls, ["write", "restart"]);
    }
}
