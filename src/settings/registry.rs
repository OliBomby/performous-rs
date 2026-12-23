//! Live schema controls. The desktop edits values in place. The scanner
//! also looks up the sorting rules while a menu may be resolving bindings.
use super::{item, load_settings, pending_save, types::*};
use crate::logging::{
    record,
    types::{Level, System},
};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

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
    // Schema names are fixed once startup hands out the registry. Only
    // names first encountered at runtime ever need a table write lock.
    items: BTreeMap<String, Binding>,
    late: RwLock<BTreeMap<String, Binding>>,
    menus: Vec<Menu>,
    band: OnceLock<[Binding; 6]>,
    keyboard: OnceLock<[Binding; 4]>,
    stereo: OnceLock<[Binding; 2]>,
}

// Readers, including the scanner and the audio device setup, only see
// the fully installed schema. Runtime edits go through the item bindings.
static DESKTOP: OnceLock<Registry> = OnceLock::new();

pub(crate) fn load_desktop() -> Result<(), Box<dyn std::error::Error>> {
    let mut registry = Registry::default();
    registry.load()?;
    DESKTOP
        .set(registry)
        .map_err(|_| "Desktop settings already installed".into())
}

pub(crate) fn desktop_settings() -> &'static Registry {
    DESKTOP
        .get()
        .expect("Desktop settings must be loaded before opening devices or screens")
}

// Desktop catalog operations read these settings through the shared Text host.
// Keep this fixture read-only so browser and scanner tests can run together.
#[cfg(test)]
pub(crate) fn install_catalog_test_settings() {
    DESKTOP.get_or_init(|| {
        let mut registry = Registry::default();
        *registry.setup_item("game/sorting_ignore".into()) = super::blank_item("string_list");
        *registry.setup_item("game/difficulty".into()) = super::blank_item("uint");
        registry
    });
}

#[cfg(test)]
pub(crate) fn registry() -> Box<Registry> {
    Box::default()
}

impl Registry {
    pub fn load(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.install_desktop(load_settings()?, crate::assets::installation()?)?;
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
        self.late
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .remove(THEME);
        self.items.insert(THEME.into(), Binding::new(theme));
        Ok(())
    }

    fn clear_bindings(&mut self) {
        self.band.take();
        self.keyboard.take();
        self.stereo.take();
    }

    // Install before binding any screen. The registry then retains each
    // handle until teardown, including default entries for unknown keys.
    fn install(&mut self, data: DocumentData) {
        self.clear_bindings();
        self.menus = data.menus;
        self.items
            .append(self.late.get_mut().unwrap_or_else(|e| e.into_inner()));
        for entry in data.items {
            self.items
                .insert(entry.name.clone(), Binding::new(item(entry)));
        }
    }

    // A late setting needs its own handle so the name table can be released
    // before acquiring a value lock or invoking any reader.
    fn lookup(&self, name: &str) -> Option<Cow<'_, Binding>> {
        if let Some(binding) = self.items.get(name) {
            return Some(Cow::Borrowed(binding));
        }
        self.late
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
            .map(Cow::Owned)
    }

    pub(crate) fn read<T>(
        &self,
        key: &str,
        access: fn(&Item) -> Result<T, String>,
    ) -> Result<T, String> {
        access(&self.binding(key).get())
    }

    /// Group reads never insert defaults. Release all value guards before
    /// the caller edits any setting or starts another frame.
    fn read_group<const N: usize, T>(
        &self,
        cache: &OnceLock<[Binding; N]>,
        names: [&str; N],
        inspect: impl FnOnce([&Item; N]) -> Result<T, String>,
    ) -> Result<T, String> {
        // Only cache complete groups from the installed schema. Late keys
        // can still appear after an earlier lookup found nothing.
        if let Some(group) = cache.get().or_else(|| {
            names
                .iter()
                .all(|key| self.items.contains_key(*key))
                .then(|| cache.get_or_init(|| names.map(|key| self.items[key].clone())))
        }) {
            let guards = group.each_ref().map(Binding::get);
            return inspect(guards.each_ref().map(|value| &**value));
        }
        let bindings = names.map(|key| self.lookup(key));
        let values = bindings
            .each_ref()
            .map(|binding| binding.as_deref().map(Binding::get));
        let fallback = std::cell::OnceCell::new();
        inspect(std::array::from_fn(|i| {
            values[i]
                .as_deref()
                .unwrap_or_else(|| fallback.get_or_init(Item::default))
        }))
    }

    pub(crate) fn stereo_settings(&self) -> Result<(bool, f32), String> {
        self.read_group(
            &self.stereo,
            ["graphic/stereo3d", "graphic/stereo3dseparation"],
            |[enabled, percent]| Ok((enabled.flag()?, percent.decimal()?)),
        )
    }

    pub(crate) fn band_settings(&self) -> Result<crate::guitar::types::Settings, String> {
        self.read_group(
            &self.band,
            [
                "game/instrument_miss_penalty",
                "audio/miss_volume_kids",
                "audio/miss_volume_easy",
                "audio/miss_volume_medium",
                "audio/miss_volume_hard",
                "audio/miss_volume_expert",
            ],
            |[penalty, kids, easy, medium, hard, expert]| {
                Ok(crate::guitar::types::Settings {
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
    pub(crate) fn keyboard_modes(&self) -> Result<crate::input::types::Modes, String> {
        self.read_group(
            &self.keyboard,
            [
                "game/keyboard_guitar",
                "game/keyboard_keytar",
                "game/keyboard_drumkit",
                "game/keyboard_dancepad",
            ],
            |[guitar, keytar, drumkit, dancepad]| {
                Ok(crate::input::types::Modes {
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
        self.binding(name).into_owned()
    }

    fn binding(&self, name: &str) -> Cow<'_, Binding> {
        self.lookup(name).unwrap_or_else(|| {
            let mut items = self.late.write().unwrap_or_else(|e| e.into_inner());
            Cow::Owned(items.entry(name.to_owned()).or_default().clone())
        })
    }

    /// Set up an item before handing out shared bindings.
    #[cfg(test)]
    pub(crate) fn setup_item(&mut self, name: String) -> &mut Item {
        self.clear_bindings();
        let existing = self
            .late
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&name);
        let binding = self
            .items
            .entry(name)
            .or_insert_with(|| existing.unwrap_or_default());
        Arc::get_mut(&mut binding.0)
            .expect("setting already bound")
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self, name: &str) -> Item {
        self.binding(name).get().clone()
    }

    // Resume after the last key just as a map iterator would. Releasing
    // the lock before each effect allows a restart to bind more settings.
    fn names(&self) -> impl Iterator<Item = String> + '_ {
        let mut previous: Option<String> = None;
        std::iter::from_fn(move || {
            let late = self.late.read().unwrap_or_else(|e| e.into_inner());
            let start = previous.as_deref().map_or(Unbounded, Excluded);
            let fixed = self.items.range::<str, _>((start, Unbounded)).next();
            let dynamic = late.range::<str, _>((start, Unbounded)).next();
            let key = match (fixed, dynamic) {
                (Some((a, _)), Some((b, _))) => a.min(b),
                (Some((a, _)), None) | (None, Some((a, _))) => a,
                (None, None) => return None,
            };
            previous = Some(key.clone());
            previous.clone()
        })
    }

    pub(crate) fn store(
        &self,
        system: bool,
        audio: &mut crate::devices::Session,
        discovery: &crate::devices::types::Discovery,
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
                        System::Audio,
                        Level::Info,
                        b"Audio backend changed; will now restart audio subsystem.",
                    );
                    audio.restart_audio(discovery, self)?;
                    audio.menu_music(self)?;
                }
                Effect::Language => {
                    let chosen = binding.get().enum_name().to_owned();
                    super::set_language(&chosen, true)?;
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
        assert_ne!(theme.count().unwrap(), 1337);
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
            config
                .setting("game/instrument_miss_penalty")
                .edit()
                .set_flag(!penalty)
                .unwrap();
            assert_eq!(config.band_settings().unwrap().miss_penalty, !penalty);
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
            let guitar = config.setting("game/keyboard_guitar");
            guitar.edit().set_flag(!modes.guitar).unwrap();
            assert_eq!(config.keyboard_modes().unwrap().guitar, !modes.guitar);
            assert_eq!(
                [modes.guitar, modes.keytar, modes.drumkit, modes.dancepad],
                std::array::from_fn(|j| i == j)
            );
        }
    }

    #[test]
    fn frame_reads_mix_schema_and_late_keys_without_creating_defaults() {
        let mut config = Registry::default();
        *config.setup_item("graphic/fps".into()) = crate::settings::blank_item("bool");
        let dynamic = config.setting("graphic/late");
        *dynamic.edit() = crate::settings::blank_item("bool");
        dynamic.edit().set_flag(true).unwrap();
        let flags = config
            .read_group(
                &OnceLock::new(),
                ["graphic/fps", "graphic/late", "missing"],
                |[fps, late, absent]| {
                    assert!(absent.flag().is_err());
                    Ok((fps.flag()?, late.flag()?))
                },
            )
            .unwrap();
        assert_eq!(flags, (false, true));
        assert_eq!(
            config.names().collect::<Vec<_>>(),
            ["graphic/fps", "graphic/late"]
        );
        drop(dynamic);
        assert!(config.setup_item("graphic/late".into()).flag().unwrap());
        assert_eq!(config.names().count(), 2);
    }

    #[test]
    fn save_visits_new_later_bindings_after_restart() {
        let mut config = Registry::default();
        config.setup_item("audio/backend".into());
        config.setup_item("game/language".into());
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
        rules.get().check_list().unwrap();
        assert!(Arc::ptr_eq(
            &config.setting("missing").0,
            &config.setting("missing").0
        ));
    }
}
