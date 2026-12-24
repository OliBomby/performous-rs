//! Apply settings on the input thread, before preferences are saved.
use super::{
    Intro, settings_key,
    types::{IntroAction, ItemKind, NavButton, PanelHost, ScreenInput, Shortcut, Style},
};
use crate::game::ScreenId;
use crate::{
    graph::AssetResult,
    logging::{
        record,
        types::{Level, System},
    },
    settings::{Binding, Registry, types::Effect},
};

pub(super) trait Preferences {
    fn settings(&self) -> &Registry;
    fn display(&self, item: &Binding) -> AssetResult<String>;
    fn language(&mut self, name: &str) -> AssetResult<()>;
    fn rebuild_shaders(&mut self) -> AssetResult<()>;
    fn reload_theme(&mut self, intro: &mut Intro, previous: &str) -> AssetResult<()>;
    fn save(&mut self, system: bool) -> AssetResult<()>;
    fn flash(&mut self, message: &str) -> AssetResult<()>;
    fn pause(&mut self);
    fn finish(&mut self);
    fn activate(&mut self, screen: ScreenId);
}

impl Preferences for PanelHost<'_> {
    fn settings(&self) -> &Registry {
        self.painter.settings()
    }
    fn display(&self, item: &Binding) -> AssetResult<String> {
        Ok(String::from_utf8(item.get().label(self.labels)?)?)
    }
    fn language(&mut self, name: &str) -> AssetResult<()> {
        crate::settings::set_language(name, true)?;
        Ok(())
    }
    fn rebuild_shaders(&mut self) -> AssetResult<()> {
        self.system.build_shaders()
    }
    fn reload_theme(&mut self, intro: &mut Intro, previous: &str) -> AssetResult<()> {
        let painter = self.painter;
        let settings = painter.settings();
        let current = settings.setting("game/theme").get().enum_name().to_owned();

        // Build replacements before releasing any textures or changing the
        // menu. Re-entering the screen would reset navigation and playback.
        let art = crate::game::BannerArt::load(painter, Some(self.art))?;
        let theme = Box::new(crate::graph::intro_theme(painter, intro.theme.as_deref())?);
        self.system.reload_theme(previous, &current)?;
        intro.theme = Some(theme);
        *self.art = art;
        self.performance
            .audio
            .reload_theme_audio(settings, previous);
        Ok(())
    }
    fn save(&mut self, system: bool) -> AssetResult<()> {
        self.save_config(system)
    }
    fn flash(&mut self, message: &str) -> AssetResult<()> {
        let bytes = self.labels.translate(message.as_bytes());
        self.banners.notice(&bytes);
        Ok(())
    }
    fn pause(&mut self) {
        self.performance.audio.toggle_pause();
    }
    fn finish(&mut self) {
        self.desktop.finish();
    }
    fn activate(&mut self, screen: ScreenId) {
        self.desktop.activate(screen);
    }
}

fn save(host: &mut impl Preferences, system: bool) -> AssetResult<()> {
    host.save(system)?;
    host.flash(if system {
        "Settings saved as system defaults."
    } else {
        "Settings saved."
    })
}

pub(super) fn paths_key(host: &mut impl Preferences, event: &ScreenInput<'_>) -> AssetResult<()> {
    if !event.pressed {
        return Ok(());
    }
    let edit = settings_key(Style::Paths, 0, event);
    match edit.action {
        Shortcut::Reset => {
            for binding in ["paths/songs", "paths/system"] {
                host.settings().setting(binding).edit().restore(edit.system);
            }
        }
        Shortcut::Save => save(host, edit.system)?,
        _ => (),
    }
    Ok(())
}

impl Intro {
    fn change(
        &mut self,
        host: &mut impl Preferences,
        binding: usize,
        edit: impl FnOnce(&mut crate::settings::types::Item, &str) -> Effect,
    ) -> AssetResult<()> {
        let Some(item) = self.bindings.get(binding) else {
            return Ok(());
        };
        // Read through the bound handle only outside the mutable edit.
        let title = if item.get().short_desc.is_empty() {
            host.display(item)?
        } else {
            item.get().short_desc.clone()
        };
        record(
            System::Logger,
            Level::Debug,
            format!("Trying to change value for menu option={title}").as_bytes(),
        );
        let previous = if item.get().needs_previous_label() {
            host.display(item)?
        } else {
            String::new()
        };
        let effect = edit(&mut item.edit(), &previous);
        match effect {
            Effect::Language => {
                let name = host.display(item)?;
                host.language(&name)?;
            }
            Effect::Theme => {
                if let Err(error) = host.reload_theme(self, &previous) {
                    self.bindings[binding].edit().select_enum(&previous)?;
                    return Err(error);
                }
            }
            Effect::Shaders => {
                record(
                    System::OpenGl,
                    Level::Info,
                    b"Stereo 3D configuration changed, will reset shaders.",
                );
                if let Err(error) = host.rebuild_shaders() {
                    record(
                        System::OpenGl,
                        Level::Error,
                        format!(
                            "Stereo 3D disabled because shader creation failed. Exception={error}"
                        )
                        .as_bytes(),
                    );
                    item.edit().set_flag(false)?;
                    return Err(error);
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub(super) fn key(
        &mut self,
        host: &mut impl Preferences,
        event: &ScreenInput<'_>,
    ) -> AssetResult<()> {
        if !event.pressed {
            return Ok(());
        }
        let edit = settings_key(Style::Intro, self.level(), event);
        match edit.action {
            Shortcut::Reset => {
                if let Some(item) = self.items().get(self.selected())
                    && item.kind == ItemKind::Setting
                {
                    self.change(host, item.binding, |item, previous| {
                        item.menu_reset(edit.system, previous)
                    })?;
                }
            }
            Shortcut::Save => save(host, edit.system)?,
            _ => (),
        }
        Ok(())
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
                System::Logger,
                Level::Debug,
                format!("Selected menu option={}", cmd.name).as_bytes(),
            ),
            IntroAction::Change => {
                self.change(host, cmd.binding, |item, previous| {
                    item.menu_change(cmd.direction, previous)
                })?;
            }
            IntroAction::Activate | IntroAction::Quit => {
                record(
                    System::Logger,
                    Level::Debug,
                    format!("Entering screen={}...", cmd.name).as_bytes(),
                );
                if cmd.action == IntroAction::Quit {
                    host.finish();
                } else {
                    host.activate(ScreenId::named(&cmd.name)?);
                }
            }
            _ => (),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{intro, intro::root_captions};
    use crate::settings::{
        self,
        types::{Field, Menu},
    };
    use NavButton as B;
    struct Host {
        config: Box<Registry>,
        calls: Vec<String>,
    }
    const THEME: &str = "game/theme";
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
        fn language(&mut self, name: &str) -> AssetResult<()> {
            self.calls.push(name.into());
            Ok(())
        }
        fn rebuild_shaders(&mut self) -> AssetResult<()> {
            self.calls.push("shaders".into());
            if self.config.setting(STEREO).get().flag().unwrap() {
                return Err("shader failed".into());
            }
            Ok(())
        }
        fn reload_theme(&mut self, _: &mut Intro, previous: &str) -> AssetResult<()> {
            let item = self.config.setting(THEME);
            let name = item.get().enum_name().to_owned();
            self.calls.push(format!("{previous} -> {name}"));
            if name == "broken" {
                return Err("invalid theme".into());
            }
            Ok(())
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
        fn activate(&mut self, screen: ScreenId) {
            self.calls.push(screen.name().into());
        }
    }
    #[test]
    fn theme_switches_in_place_on_navigation_and_reset() -> AssetResult<()> {
        let mut host = Host {
            config: settings::registry(),
            calls: vec![],
        };
        let theme = host.config.setup_item(THEME.into());
        *theme = settings::blank_item("uint");
        theme.name = THEME.into();
        for name in ["dark-green", "default", "broken"] {
            theme.add_enum(name);
        }
        theme.select_enum("default")?;
        theme.value.make_system();
        let mut intro = intro();
        let section = Menu {
            items: vec![STEREO.into(), THEME.into()],
            ..Default::default()
        };
        intro.bind(root_captions(), &[section], &host.config);
        for button in [
            B::Down,
            B::Down,
            B::Start,
            B::Start,
            B::Down,
            B::Left,
            B::Left,
        ] {
            intro.dispatch(&mut host, button)?;
        }
        assert_eq!(host.calls, ["default -> dark-green"]);
        let desktop = crate::game::desktop();
        let reset = desktop.screen_input(0x300, 21, 0x40, 0xc0, &[]);
        intro.key(&mut host, &reset)?;
        intro.key(&mut host, &reset)?;
        assert_eq!(
            host.calls,
            ["default -> dark-green", "dark-green -> default"]
        );
        assert!(intro.dispatch(&mut host, B::Right).is_err());
        assert_eq!(host.config.setting(THEME).get().enum_name(), "default");
        assert_eq!((intro.level(), intro.selected()), (2, 1));
        Ok(())
    }

    #[test]
    fn restores_stereo_after_shader_failure_and_honors_system_shortcuts() -> AssetResult<()> {
        let mut host = Host {
            config: settings::registry(),
            calls: vec![],
        };
        let stereo = host.config.setup_item(STEREO.into());
        *stereo = settings::blank_item("bool");
        stereo.name = STEREO.into();
        const LANGUAGE: &str = "game/language";
        let language = host.config.setup_item(LANGUAGE.into());
        *language = settings::blank_item("uint");
        language.name = LANGUAGE.into();
        language.add_enum("Auto");
        language.add_enum("Dutch");
        language.set_count(1)?;
        let paths = ["paths/songs", "paths/system"];
        for path in paths {
            let item = host.config.setup_item(path.into());
            *item = settings::blank_item("string_list");
            item.value.factory_text.push(Field { bytes: vec![b'F'] });
        }
        let mut intro = intro();
        let section = Menu {
            items: vec![STEREO.into(), LANGUAGE.into()],
            ..Default::default()
        };
        intro.bind(root_captions(), &[section], &host.config);
        for button in [B::Down, B::Down, B::Start, B::Start] {
            intro.dispatch(&mut host, button)?;
        }
        assert_eq!(
            intro.dispatch(&mut host, B::Start).unwrap_err().to_string(),
            "shader failed"
        );
        let stereo = host.config.setting(STEREO);
        assert!(!stereo.get().flag().unwrap());
        assert_eq!(stereo.get().previous, "Disabled");
        let desktop = crate::game::desktop();
        let key = |kind, code, mods| desktop.screen_input(kind, code, mods, 0xc0, &[]);
        stereo.edit().set_flag(true)?;
        intro.key(&mut host, &key(0x300, 21, 0x40))?;
        assert!(!stereo.get().flag()?);
        intro.dispatch(&mut host, B::Down)?;
        intro.key(&mut host, &key(0x300, 21, 0x140))?;
        assert_eq!(host.config.setting(LANGUAGE).get().enum_name(), "Auto");
        assert_eq!(host.calls, ["shaders", "shaders", "Auto"]);
        assert_eq!(stereo.get().previous, "Enabled");
        host.calls.clear();
        paths_key(&mut host, &key(0x301, 21, 0x140))?;
        paths_key(&mut host, &key(0x300, 21, 0x140))?;
        intro.key(&mut host, &key(0x300, 22, 0x140))?;
        paths_key(&mut host, &key(0x300, 22, 0x40))?;
        assert_eq!(
            host.calls,
            [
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
}
