//! Live schema controls. The desktop edits values in place. The scanner
//! also looks up the sorting rules while a menu may be resolving bindings.
use super::{ffi::*, item, load_settings, pending_save};
use crate::logging::{
    ffi::{Level, System},
    record,
};
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::pin::Pin;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// A menu can keep a binding while the scanner or another screen looks
/// up the same option. Hold guards only while reading or editing its value.
#[derive(Clone, Default)]
pub(crate) struct Binding(Arc<RwLock<Item>>);

impl Binding {
    pub(crate) fn new(value: Item) -> Self {
        Self(Arc::new(RwLock::new(value)))
    }
    pub(crate) fn get(&self) -> RwLockReadGuard<'_, Item> {
        self.0.read().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn edit(&self) -> RwLockWriteGuard<'_, Item> {
        self.0.write().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Default)]
pub struct Registry {
    items: RwLock<BTreeMap<String, Binding>>,
    menus: Vec<Menu>,
}

pub fn registry() -> Box<Registry> {
    Box::default()
}

impl Registry {
    pub fn load(&mut self, codecs: &Codecs) -> Result<(), Box<dyn std::error::Error>> {
        self.install_desktop(load_settings(codecs)?, crate::assets::installation()?)?;
        crate::logging::toggle_profile(self.read("graphic/fps", Item::flag)?)?;
        Ok(())
    }

    fn install_desktop(
        &mut self,
        mut settings: super::Settings,
        assets: &crate::assets::Installation,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Publish paths/system first. Keep the theme private until the
        // new search paths have supplied all of its choices.
        const THEME: &str = "game/theme";
        let mut theme = settings.items.remove(THEME).map(item).unwrap_or_default();
        self.install(settings.finish());
        assets.configure(self)?;
        theme.count()?;
        theme.theme_choices(assets.themes()?)?;
        self.items
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .insert(THEME.into(), Binding::new(theme));
        Ok(())
    }

    // Install before binding any screen. The registry then retains each
    // handle until teardown, including default entries for unknown keys.
    fn install(&mut self, data: DocumentData) {
        self.menus = data.menus;
        let items = self.items.get_mut().unwrap_or_else(|e| e.into_inner());
        for entry in data.items {
            items.insert(entry.name.clone(), Binding::new(item(entry)));
        }
    }

    /// Scalar reads on the frame path need no shared pointer clone.
    /// The callback must only inspect the item while the table is locked.
    pub(crate) fn read<T>(
        &self,
        key: &str,
        access: fn(&Item) -> Result<T, String>,
    ) -> Result<T, String> {
        let items = self.items.read().unwrap_or_else(|e| e.into_inner());
        if let Some(item) = items.get(key) {
            return access(&item.get());
        }
        drop(items);
        access(&self.setting(key).get())
    }

    /// Resolve related controls under one table lock. Each read guard
    /// expires before the caller can edit a setting or start a new frame.
    pub(crate) fn read_group<const N: usize, T>(
        &self,
        names: [&str; N],
        inspect: impl FnOnce([&Item; N]) -> Result<T, String>,
    ) -> Result<T, String> {
        let items = self.items.read().unwrap_or_else(|e| e.into_inner());
        let values = names.map(|key| items.get(key).map(Binding::get));
        let fallback = std::cell::OnceCell::new();
        inspect(std::array::from_fn(|i| {
            values[i]
                .as_deref()
                .unwrap_or_else(|| fallback.get_or_init(Item::default))
        }))
    }

    pub(crate) fn band_settings(&self) -> Result<crate::guitar::ffi::Settings, String> {
        self.read_group(
            [
                "game/instrument_miss_penalty",
                "audio/miss_volume_kids",
                "audio/miss_volume_easy",
                "audio/miss_volume_medium",
                "audio/miss_volume_hard",
                "audio/miss_volume_expert",
            ],
            |[penalty, kids, easy, medium, hard, expert]| {
                Ok(crate::guitar::ffi::Settings {
                    miss_penalty: penalty.flag()?,
                    miss_volume_percent: [
                        kids.count()?.into(),
                        easy.count()?.into(),
                        medium.count()?.into(),
                        hard.count()?.into(),
                        expert.count()?.into(),
                    ],
                })
            },
        )
    }

    /// Sample all four instrument switches when the keyboard is idle.
    pub(crate) fn keyboard_modes(&self) -> Result<crate::input::ffi::Modes, String> {
        self.read_group(
            [
                "game/keyboard_guitar",
                "game/keyboard_keytar",
                "game/keyboard_drumkit",
                "game/keyboard_dancepad",
            ],
            |[guitar, keytar, drumkit, dancepad]| {
                Ok(crate::input::ffi::Modes {
                    enabled: true,
                    guitar: guitar.flag()?,
                    keytar: keytar.flag()?,
                    drumkit: drumkit.flag()?,
                    dancepad: dancepad.flag()?,
                })
            },
        )
    }

    pub(crate) fn theme_path(&self, file: &str) -> std::io::Result<Vec<u8>> {
        let theme = self.setting("game/theme");
        let theme = theme.get();
        crate::assets::installation()?.theme_path(theme.enum_name(), file)
    }

    pub fn menus(&self) -> &[Menu] {
        &self.menus
    }

    pub(crate) fn setting(&self, name: &str) -> Binding {
        if let Some(value) = self
            .items
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
        {
            return value.clone();
        }
        let mut items = self.items.write().unwrap_or_else(|e| e.into_inner());
        items.entry(name.to_owned()).or_default().clone()
    }

    /// Initialize standalone native fixtures before handing out bindings.
    pub fn setup_item(&mut self, name: String) -> &mut Item {
        let binding = self
            .items
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .entry(name)
            .or_default();
        Arc::get_mut(&mut binding.0)
            .expect("setting already bound")
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self, name: &str) -> Item {
        self.setting(name).get().clone()
    }

    // Resume after the last key just as a map iterator would. Releasing
    // the lock before each effect allows a restart to bind more settings.
    fn names(&self) -> impl Iterator<Item = String> + '_ {
        let mut previous: Option<String> = None;
        std::iter::from_fn(move || {
            let items = self.items.read().unwrap_or_else(|e| e.into_inner());
            let start = previous.as_deref().map_or(Unbounded, Excluded);
            let (key, _) = items.range::<str, _>((start, Unbounded)).next()?;
            previous = Some(key.clone());
            previous.clone()
        })
    }

    pub(crate) fn store(
        &self,
        system: bool,
        audio: &mut crate::devices::Session,
        discovery: &Discovery,
        labels: &Labels,
        mut catalog: Pin<&mut LocaleHost>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut pending = pending_save(system);
        for name in self.names() {
            let language = if name == "game/language" {
                super::current_language()
            } else {
                String::new()
            };
            let binding = self.setting(&name);
            let effect = pending.add(&name, &mut binding.edit(), &language)?;
            match effect {
                Effect::Restart => {
                    record(
                        System::AUDIO,
                        Level::Info,
                        b"Audio backend changed; will now restart audio subsystem.",
                    );
                    audio.restart_audio(discovery, labels, self)?;
                    audio.menu_music(self)?;
                }
                Effect::Language => {
                    let chosen = binding.get().enum_name().to_owned();
                    super::set_language(catalog.as_mut(), &chosen, true)?;
                }
                _ => {}
            }
        }
        if pending.commit()? {
            for name in self.names() {
                self.setting(&name).edit().value.make_system();
            }
            pending.remove_override()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_roots_are_active_before_binding_the_default_theme() {
        let assets = crate::assets::open_installation(Default::default()).unwrap();
        let mut settings = crate::settings::Settings::default();
        for (key, kind, value) in [
            (
                "paths/system",
                "string_list",
                Value {
                    strings: vec!["data".into()],
                    ..Value::default()
                },
            ),
            (
                "game/theme",
                "uint",
                Value {
                    numeric: 1337.,
                    ..Value::default()
                },
            ),
        ] {
            settings.items.insert(
                key.into(),
                Entry {
                    name: key.into(),
                    kind: kind.into(),
                    current: value,
                    ..Entry::default()
                },
            );
        }
        let mut config = Registry::default();
        config.install_desktop(settings, &assets).unwrap();
        let theme = config.setting("game/theme");
        let theme = theme.get();
        assert_eq!(theme.enum_name(), "default");
        assert_ne!(theme.value.current.count, 1337);
        assert!(
            assets
                .theme_path(theme.enum_name(), "sing_score_text.svg")
                .is_ok()
        );
    }

    #[test]
    fn band_settings_follow_difficulty_order_and_live_penalty() {
        let mut config = Registry::default();
        assert!(config.band_settings().is_err());
        let keys = [
            ("hard", 93),
            ("easy", 30),
            ("medium", 41),
            ("kids", 8),
            ("expert", 72),
        ];
        for penalty in [true, false] {
            config.install(DocumentData {
                items: keys
                    .iter()
                    .map(|(name, value)| Entry {
                        name: format!("audio/miss_volume_{name}"),
                        kind: "uint".into(),
                        current: Value {
                            numeric: f64::from(*value),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .chain([Entry {
                        name: "game/instrument_miss_penalty".into(),
                        kind: "bool".into(),
                        current: Value {
                            numeric: f64::from(penalty),
                            ..Default::default()
                        },
                        ..Default::default()
                    }])
                    .collect(),
                ..Default::default()
            });
            let settings = config.band_settings().unwrap();
            assert_eq!(settings.miss_penalty, penalty);
            assert_eq!(settings.miss_volume_percent, [8, 30, 41, 93, 72]);
        }
    }

    #[test]
    fn keyboard_modes_follow_each_instrument_and_validate_the_settings() {
        let mut config = Registry::default();
        assert!(config.keyboard_modes().is_err());
        let keys = ["guitar", "keytar", "drumkit", "dancepad"];
        for i in 0..4 {
            config.install(DocumentData {
                items: keys
                    .iter()
                    .enumerate()
                    .map(|(index, name)| Entry {
                        name: format!("game/keyboard_{name}"),
                        kind: "bool".into(),
                        current: Value {
                            numeric: f64::from(index == i),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });
            let modes = config.keyboard_modes().unwrap();
            assert!(modes.enabled);
            assert_eq!(
                [modes.guitar, modes.keytar, modes.drumkit, modes.dancepad],
                std::array::from_fn(|j| i == j)
            );
        }
    }

    #[test]
    fn save_visits_new_later_bindings_after_restart() {
        let config = Registry::default();
        config.setting("audio/backend");
        config.setting("game/language");
        let mut order = config.names();
        assert_eq!(order.next().as_deref(), Some("audio/backend"));
        config.setting("audio/devices");
        config.setting("audio/a");
        assert_eq!(
            order.collect::<Vec<_>>(),
            ["audio/devices", "game/language"]
        );
    }

    #[test]
    fn menu_binding_tracks_an_edit_across_a_concurrent_scanner_read() {
        let config = Registry::default();
        let bound = config.setting("graphic/fullscreen");
        *bound.edit() = crate::settings::blank_item("bool");
        std::thread::scope(|scope| {
            let read = bound.get();
            let writer = scope.spawn(|| {
                config
                    .setting("graphic/fullscreen")
                    .edit()
                    .set_flag(true)
                    .unwrap();
            });
            assert!(!read.flag().unwrap());
            drop(read);
            writer.join().unwrap();
        });
        assert!(bound.get().flag().unwrap());
    }

    #[test]
    fn scanner_and_screen_resolve_the_same_live_item() {
        let mut config = Registry::default();
        config.install(DocumentData {
            items: vec![Entry {
                name: "game/sorting_ignore".into(),
                kind: "string_list".into(),
                ..Default::default()
            }],
            menus: vec![Menu {
                name: "game".into(),
                ..Default::default()
            }],
        });
        let rules = config.setting("game/sorting_ignore");
        std::thread::scope(|scope| {
            let scanner = scope.spawn(|| config.setting("game/sorting_ignore"));
            for i in 0..50 {
                config.setting(&format!("screen/{i}"));
            }
            assert!(Arc::ptr_eq(&scanner.join().unwrap().0, &rules.0));
        });
        assert_eq!(config.menus()[0].name, "game");
        assert_eq!(rules.get().kind, "string_list");
        assert!(Arc::ptr_eq(
            &config.setting("missing").0,
            &config.setting("missing").0
        ));
    }
}
