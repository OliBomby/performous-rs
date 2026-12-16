//! Apply settings on the input thread. A change to the stereo mode
//! rebuilds the shaders immediately, even before preferences are saved.
use super::{
    Intro,
    ffi::{IntroAction, ItemKind, NavButton, PanelHost, ScreenInput, Shortcut, Style},
    settings_key,
};
use crate::{
    graph::AssetResult,
    logging::{
        ffi::{Level, System},
        record,
    },
    settings::{Binding, Registry, ffi::Effect},
};
use std::pin::Pin;

pub(super) trait Preferences {
    fn settings(&self) -> &Registry;
    fn display(&self, item: &Binding) -> AssetResult<String>;
    fn language(&mut self, name: &str) -> AssetResult<()>;
    fn rebuild_shaders(&mut self) -> AssetResult<()>;
    fn save(&mut self, system: bool) -> AssetResult<()>;
    fn flash(&mut self, message: &str) -> AssetResult<()>;
    fn pause(&mut self);
    fn finish(&mut self);
    fn activate(&mut self, name: &str) -> AssetResult<()>;
}

impl Preferences for Pin<&mut PanelHost<'_>> {
    fn settings(&self) -> &Registry {
        self.painter().settings()
    }
    fn display(&self, item: &Binding) -> AssetResult<String> {
        Ok(String::from_utf8(item.get().label(self.labels())?)?)
    }
    fn language(&mut self, name: &str) -> AssetResult<()> {
        crate::settings::set_language(self.as_mut().catalog()?.pin_mut(), name, true)?;
        Ok(())
    }
    fn rebuild_shaders(&mut self) -> AssetResult<()> {
        #[cfg(feature = "desktop-sdl")]
        return self
            .as_mut()
            .get_mut()
            .adapter
            .as_mut()
            .system()
            .build_shaders();
        #[cfg(not(feature = "desktop-sdl"))]
        Err("Shader changes require an SDL display".into())
    }
    fn save(&mut self, system: bool) -> AssetResult<()> {
        self.as_mut().save_config(system)
    }
    fn flash(&mut self, message: &str) -> AssetResult<()> {
        let bytes = self.labels().translate(message.as_bytes())?;
        self.as_mut().banners().notice(&bytes);
        Ok(())
    }
    fn pause(&mut self) {
        self.audio().toggle_pause();
    }
    fn finish(&mut self) {
        self.views().finish();
    }
    fn activate(&mut self, name: &str) -> AssetResult<()> {
        Ok(self.views().activate(name)?)
    }
}

fn shortcut(
    host: &mut impl Preferences,
    event: &ScreenInput<'_>,
    style: Style,
    depth: u32,
    binding: Option<&str>,
) -> AssetResult<()> {
    if !event.pressed {
        return Ok(());
    }
    let edit = settings_key(style, depth, event);
    match edit.action {
        Shortcut::Reset if style == Style::Paths => {
            for binding in ["paths/songs", "paths/system"] {
                host.settings().setting(binding).edit().restore(edit.system);
            }
        }
        Shortcut::Reset => {
            if let Some(binding) = binding {
                host.settings().setting(binding).edit().restore(edit.system);
            }
        }
        Shortcut::Save => {
            host.save(edit.system)?;
            host.flash(if edit.system {
                "Settings saved as system defaults."
            } else {
                "Settings saved."
            })?;
        }
        _ => (),
    }
    Ok(())
}

pub(super) fn paths_key(host: &mut impl Preferences, event: &ScreenInput<'_>) -> AssetResult<()> {
    shortcut(host, event, Style::Paths, 0, None)
}

fn change(
    host: &mut impl Preferences,
    item: &crate::settings::Binding,
    direction: i32,
) -> AssetResult<()> {
    // Read through the bound handle only outside the mutable edit.
    let title = if item.get().short_desc.is_empty() {
        host.display(item)?
    } else {
        item.get().short_desc.clone()
    };
    record(
        System::LOGGER,
        Level::Debug,
        format!("Trying to change value for menu option={title}").as_bytes(),
    );
    let previous = if item.get().remembers() {
        host.display(item)?
    } else {
        String::new()
    };
    let effect = item.edit().menu_change(direction, &previous);
    match effect {
        Effect::Language => {
            let name = host.display(item)?;
            host.language(&name)?;
        }
        Effect::Shaders => {
            record(
                System::OPENGL,
                Level::Info,
                b"Stereo 3D configuration changed, will reset shaders.",
            );
            if let Err(error) = host.rebuild_shaders() {
                record(
                    System::OPENGL,
                    Level::Error,
                    format!("Stereo 3D disabled because shader creation failed. Exception={error}")
                        .as_bytes(),
                );
                item.edit().value.current.flag = false;
                return Err(error);
            }
        }
        _ => (),
    }
    Ok(())
}

impl Intro {
    pub(super) fn key(
        &self,
        host: &mut impl Preferences,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        let binding = self
            .items()
            .get(self.selected())
            .filter(|item| item.kind == ItemKind::Setting)
            .and_then(|item| self.bindings.get(item.binding))
            .map(|(key, _)| key.as_str());
        shortcut(host, event, Style::Intro, self.level(), binding)
    }

    pub(super) fn dispatch(
        &mut self,
        host: &mut impl Preferences,
        button: NavButton,
    ) -> AssetResult<()> {
        let cmd = self.handle(button);
        match cmd.action {
            IntroAction::Pause => host.pause(),
            IntroAction::Enter => record(
                System::LOGGER,
                Level::Debug,
                format!("Selected menu option={}", cmd.name).as_bytes(),
            ),
            IntroAction::Change => {
                if let Some((_, item)) = self.bindings.get(cmd.binding) {
                    change(host, item, cmd.direction)?;
                }
            }
            IntroAction::Activate | IntroAction::Quit => {
                record(
                    System::LOGGER,
                    Level::Debug,
                    format!("Entering screen={}...", cmd.name).as_bytes(),
                );
                if cmd.action == IntroAction::Quit {
                    host.finish();
                } else {
                    host.activate(&cmd.name)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

#[test]
fn restores_stereo_after_shader_failure_and_honors_system_shortcuts() -> AssetResult<()> {
    use crate::settings::{
        self,
        ffi::{Field, Menu},
    };
    struct Host {
        config: Box<Registry>,
        calls: Vec<String>,
    }
    const STEREO: &str = "graphic/stereo3d";
    impl Preferences for Host {
        fn settings(&self) -> &Registry {
            &self.config
        }
        fn display(&self, item: &Binding) -> AssetResult<String> {
            Ok(String::from_utf8(
                item.get()
                    .localized(|s| Ok(s.to_vec()), |_| unreachable!())?,
            )?)
        }
        fn language(&mut self, _: &str) -> AssetResult<()> {
            panic!("unexpected locale change")
        }
        fn rebuild_shaders(&mut self) -> AssetResult<()> {
            assert!(self.config.setting(STEREO).get().value.current.flag);
            self.calls.push("shaders".into());
            Err("shader failed".into())
        }
        fn save(&mut self, system: bool) -> AssetResult<()> {
            self.calls
                .push(if system { "save-system" } else { "save" }.into());
            Ok(())
        }
        fn flash(&mut self, text: &str) -> AssetResult<()> {
            self.calls.push(text.into());
            Ok(())
        }
        fn pause(&mut self) {
            self.calls.push("pause".into());
        }
        fn finish(&mut self) {
            self.calls.push("finish".into());
        }
        fn activate(&mut self, name: &str) -> AssetResult<()> {
            self.calls.push(name.into());
            Ok(())
        }
    }
    let mut host = Host {
        config: settings::registry(),
        calls: vec![],
    };
    let stereo = host.config.setup_item(STEREO.into());
    *stereo = settings::blank_item("bool");
    stereo.name = STEREO.into();
    let paths = ["paths/songs", "paths/system"];
    for path in paths {
        let item = host.config.setup_item(path.into());
        *item = settings::blank_item("string_list");
        item.value.factory_text.push(Field { bytes: vec![b'F'] });
    }
    let mut intro = super::intro();
    let section = Menu {
        items: vec![STEREO.into()],
        ..Default::default()
    };
    intro.bind(super::intro::root_captions(), &[section], &host.config);
    use NavButton as B;
    for button in [B::DOWN, B::DOWN, B::START, B::START] {
        intro.dispatch(&mut host, button)?;
    }
    assert_eq!(
        intro.dispatch(&mut host, B::START).unwrap_err().to_string(),
        "shader failed"
    );
    let stereo = host.config.setting(STEREO);
    assert!(!stereo.get().value.current.flag);
    assert_eq!(stereo.get().previous, "Disabled");
    let desktop = crate::game::desktop();
    let key = |kind, code, mods| desktop.screen_input(kind, code, mods, 0xc0, &[]);
    paths_key(&mut host, &key(0x301, 21, 0x140))?;
    paths_key(&mut host, &key(0x300, 21, 0x140))?;
    intro.key(&mut host, &key(0x300, 22, 0x140))?;
    paths_key(&mut host, &key(0x300, 22, 0x40))?;
    assert_eq!(
        host.calls,
        [
            "shaders",
            "save-system",
            "Settings saved as system defaults.",
            "save",
            "Settings saved."
        ]
    );
    for path in paths {
        assert_eq!(
            host.config.setting(path).get().value.text,
            [Field { bytes: vec![b'F'] }]
        );
    }
    Ok(())
}
