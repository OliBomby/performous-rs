//! Stable settings IDs follow the original locale-key order. Auto has its
//! own sentinel in config.xml, independent of the selected system locale.
#[cfg(feature = "native-tests")]
use super::ffi::LocaleHost;
use super::ffi::{Item, Language, LanguageSetting};
use super::messages;
use crate::logging::{
    ffi::{Level, System},
    record,
};
#[cfg(feature = "native-tests")]
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, RwLock};

const AUTO: u16 = 1337;
const LANGUAGES: [(&str, &str); 18] = [
    ("None", "Auto"),
    ("ast_ES.UTF-8", "Asturian"),
    ("da_DK.UTF-8", "Danish"),
    ("de_DE.UTF-8", "German"),
    ("en_US.UTF-8", "English"),
    ("es_ES.UTF-8", "Spanish"),
    ("fa_IR.UTF-8", "Persian"),
    ("fi_FI.UTF-8", "Finnish"),
    ("fr_FR.UTF-8", "French"),
    ("hu_HU.UTF-8", "Hungarian"),
    ("it_IT.UTF-8", "Italian"),
    ("ja_JP.UTF-8", "Japanese"),
    ("nl_NL.UTF-8", "Dutch"),
    ("pl_PL.UTF-8", "Polish"),
    ("pt_PT.UTF-8", "Portuguese"),
    ("sk_SK.UTF-8", "Slovak"),
    ("sv_SE.UTF-8", "Swedish"),
    ("zh_CN.UTF-8", "Chinese"),
];

pub fn languages() -> Vec<Language> {
    LANGUAGES
        .iter()
        .map(|&(key, name)| Language {
            key: key.into(),
            name: name.into(),
        })
        .collect()
}

pub fn language_id(name: &str) -> u16 {
    LANGUAGES
        .iter()
        .position(|&(_, label)| label == name)
        .filter(|&id| id != 0)
        .map_or(AUTO, |id| id as u16)
}

pub fn language_value(name: &str) -> &str {
    if language_id(name) == AUTO {
        "Auto"
    } else {
        name
    }
}

pub fn language_key(name: &str, system: &str) -> String {
    if name == "Auto" {
        return system.into();
    }
    LANGUAGES
        .iter()
        .find(|&&(_, label)| label == name)
        .map_or("", |&(key, _)| key)
        .into()
}

pub fn select_language(value: &str, from_settings: bool, system: &str) -> Language {
    if from_settings {
        return Language {
            key: language_key(value, system),
            name: value.into(),
        };
    }
    let name = if value == "None" {
        system
    } else {
        LANGUAGES
            .iter()
            .find(|&&(key, _)| key == value)
            .map_or("English", |&(_, name)| name)
    };
    Language {
        key: value.into(),
        name: name.into(),
    }
}

pub fn language_setting(current: &str, selected: &str, initialized: bool) -> LanguageSetting {
    let current = language_id(current);
    let next = language_id(selected);
    let apply = initialized && (selected == "Auto" || current != next);
    LanguageSetting {
        id: if apply { next } else { current },
        apply,
    }
}

// A fallback can change the active messages without changing the saved
// language. Invalidate display-thread captions after either installation.
static MESSAGE_REVISION: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn message_revision() -> usize {
    MESSAGE_REVISION.load(Ordering::Relaxed)
}

static CURRENT: LazyLock<RwLock<String>> = LazyLock::new(|| RwLock::new("English".into()));

pub(super) fn current_language() -> String {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn catalog_paths<E>(
    root: Option<&[u8]>,
    locale: &[u8],
    mut add: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    add(b".")?;
    add(b"./lang")?;
    if let Some(root) = root {
        add(root)?;
        add(&[root, b"/lang"].concat())?;
    }
    if !locale.is_empty() {
        add(locale)?;
    }
    Ok(())
}

pub(crate) fn open_desktop_catalog(setting: &mut Item) -> Result<(), Box<dyn std::error::Error>> {
    let locale = crate::assets::narrow_bytes(&crate::assets::locations().locale.bytes)?;
    // An explicitly empty root adds both the empty path and /lang.
    let root = std::env::var_os("PERFORMOUS_ROOT").map(std::ffi::OsString::into_encoded_bytes);
    let root = root
        .as_deref()
        .map(crate::assets::narrow_bytes)
        .transpose()?;
    let root = root.as_deref();
    load_catalog(
        Catalog::default(),
        setting,
        root.is_some(),
        root.unwrap_or_default(),
        &locale,
    )
}

#[cfg(feature = "native-tests")]
type Fixture<'a> = Option<Pin<&'a mut LocaleHost>>;
#[cfg(not(feature = "native-tests"))]
type Fixture<'a> = std::marker::PhantomData<&'a ()>;

#[derive(Default)]
struct Catalog<'a>(Fixture<'a>);

#[cfg(feature = "native-tests")]
pub(crate) fn open_catalog(
    host: Pin<&mut LocaleHost>,
    setting: &mut Item,
    has_root: bool,
    root: &[u8],
    locale: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let catalog = Catalog(Some(host));
    load_catalog(catalog, setting, has_root, root, locale)
}

fn load_catalog(
    mut host: Catalog<'_>,
    setting: &mut Item,
    has_root: bool,
    root: &[u8],
    locale: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut paths = Vec::new();
    catalog_paths(has_root.then_some(root), locale, |path| {
        record(
            System::I18N,
            Level::Debug,
            &[b"Add locale path=".as_slice(), path].concat(),
        );
        #[cfg(feature = "native-tests")]
        if let Some(h) = host.0.as_mut() {
            h.as_mut().add_path(path)?;
        }
        // The original lookup concatenates "/<locale>" even for an
        // explicitly empty root.
        paths.push(crate::assets::from_narrow(if path.is_empty() {
            b"/"
        } else {
            path
        })?);
        Ok::<_, Box<dyn std::error::Error>>(())
    })?;
    messages::open(paths);
    #[cfg(feature = "native-tests")]
    if let Some(h) = host.0.as_mut() {
        h.as_mut().start_catalog()?;
    }
    let choices = languages();
    for locale in &choices {
        if locale.key != "None" {
            #[cfg(feature = "native-tests")]
            if let Some(h) = host.0.as_mut() {
                h.as_mut().preload(&locale.key)?;
            }
            messages::preload(&locale.key)?;
        }
    }
    setting.count()?;
    setting.install_languages(&choices)?;
    let pref = setting.enum_name();
    let key = if pref == "Auto" {
        system_locale(&host)?
    } else {
        language_key(pref, "")
    };
    record(
        System::I18N,
        Level::Debug,
        format!("Checking if language is set in config... Language={key}").as_bytes(),
    );
    change_language(&mut host, &key, false)?;
    Ok(())
}

fn system_locale(_host: &Catalog<'_>) -> Result<String, crate::HostError> {
    #[cfg(feature = "native-tests")]
    if let Some(h) = &_host.0 {
        let scripted = h.system_locale()?;
        if !scripted.is_empty() {
            return Ok(scripted);
        }
    }
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            return Ok(value);
        }
    }
    #[cfg(all(windows, performous_desktop))]
    return Ok(crate::platform::windows::user_locale());
    #[cfg(not(all(windows, performous_desktop)))]
    Ok("C".into())
}

fn install_messages(_host: &mut Catalog<'_>, key: &str) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "native-tests")]
    if let Some(h) = _host.0.as_mut() {
        h.as_mut().install_messages(key)?;
    }
    messages::select(key)?;
    Ok(())
}

// Case conversion can run on a scanner while the UI switches languages.
// Hold a single locale across both calls when a mapping outgrows its buffer.
static ICU_LOCALE: LazyLock<RwLock<String>> = LazyLock::new(|| RwLock::new("en".to_owned()));

pub(crate) fn icu_locale() -> std::sync::RwLockReadGuard<'static, String> {
    ICU_LOCALE.read().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn turkic_case() -> bool {
    matches!(
        icu_locale().split(['_', '@', '.']).next(),
        Some("tr" | "az")
    )
}

#[derive(Default)]
struct Orders {
    locale: String,
    sort: String,
    search: String,
}

impl Catalog<'_> {
    fn select_locale(&mut self, key: &str) -> Result<String, String> {
        #[cfg(feature = "native-tests")]
        if let Some(h) = self.0.as_mut()
            && h.scripted_locale()
        {
            return h.as_mut().scripted_select(key).map_err(|e| e.to_string());
        }
        #[cfg(performous_desktop)]
        return super::icu::select_locale(key);
        #[cfg(not(performous_desktop))]
        {
            let _ = key;
            Err("Opening a locale catalog requires the desktop build".into())
        }
    }

    fn order(&mut self, locale: &str, keyword: &str) -> Result<String, String> {
        #[cfg(feature = "native-tests")]
        if let Some(h) = self.0.as_mut()
            && h.scripted_locale()
        {
            return h
                .as_mut()
                .scripted_order(locale, keyword)
                .map_err(|e| e.to_string());
        }
        #[cfg(performous_desktop)]
        return super::icu::order(locale, keyword);
        #[cfg(not(performous_desktop))]
        {
            let _ = (locale, keyword);
            Err("Opening a locale catalog requires the desktop build".into())
        }
    }
}

// If a later step fails, the fallback catalog still uses the locale
// and any orders already prepared for the requested language.
impl Orders {
    fn configure(
        &mut self,
        host: &mut Catalog<'_>,
        key: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.locale = host.select_locale(key)?;
        self.sort.clone_from(&self.locale);
        self.search.clone_from(&self.locale);
        self.sort = host.order(&self.locale, "standard")?;
        self.search = host.order(&self.locale, "search")?;
        install_messages(host, key)
    }
}

pub(crate) fn set_language(
    value: &str,
    from_settings: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    change_language(&mut Catalog::default(), value, from_settings)
}

#[cfg(feature = "native-tests")]
pub(super) fn scripted_language(
    host: Pin<&mut LocaleHost>,
    value: &str,
    from_settings: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    change_language(&mut Catalog(Some(host)), value, from_settings)
}

fn change_language(
    host: &mut Catalog<'_>,
    value: &str,
    from_settings: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    record(
        System::I18N,
        Level::Notice,
        format!("Setting language to: {value}.").as_bytes(),
    );
    let automatic = if from_settings { "Auto" } else { "None" };
    let system = if value == automatic {
        system_locale(host)?
    } else {
        String::new()
    };
    let chosen = select_language(value, from_settings, &system);
    CURRENT
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .clone_from(&chosen.name);
    let mut orders = Orders::default();
    match orders.configure(host, &chosen.key) {
        Ok(()) => record(
            System::I18N,
            Level::Notice,
            format!("Current language: {}.", chosen.name).as_bytes(),
        ),
        Err(error) => {
            record(System::I18N, Level::Warning, format!("Unable to configure locale, will try to fallback to en_US.UTF-8. Exception={error}").as_bytes());
            install_messages(host, "en_US.UTF-8")?;
        }
    }
    MESSAGE_REVISION.fetch_add(1, Ordering::Relaxed);
    // A fallback only changes the catalog. Keep the requested collation
    // and case mapping for the browser and the chart loader.
    #[cfg(feature = "native-tests")]
    if let Some(h) = host.0.as_mut() {
        h.as_mut().publish_collators(&orders.search, &orders.sort)?;
    } else {
        crate::collation::publish(&orders.search, &orders.sort)?;
    }
    #[cfg(not(feature = "native-tests"))]
    crate::collation::publish(&orders.search, &orders.sort)?;
    *ICU_LOCALE.write().unwrap_or_else(|e| e.into_inner()) = orders.locale;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_paths_preserve_native_bytes_empty_roots_and_lookup_order() {
        let list = |root: Option<&[u8]>, locale: &[u8]| {
            let mut paths = Vec::new();
            catalog_paths(root, locale, |path| {
                paths.push(path.to_vec());
                Ok::<_, ()>(())
            })
            .unwrap();
            paths
        };
        assert_eq!(list(None, b""), [b".".to_vec(), b"./lang".to_vec()]);
        assert_eq!(
            list(Some(b""), b".")[2..],
            [b"".to_vec(), b"/lang".to_vec(), b".".to_vec()]
        );
        assert_eq!(
            list(Some(b"/\xff/"), b"/locale")[2..],
            [
                b"/\xff/".to_vec(),
                b"/\xff//lang".to_vec(),
                b"/locale".to_vec()
            ]
        );
    }

    #[test]
    fn language_names_are_available_to_translators() {
        let keys = include_str!("../../game/translation_keys.h");
        for (_, name) in LANGUAGES {
            assert!(
                keys.contains(&format!("translate_noop({name:?})")),
                "missing translation key for {name}"
            );
        }
    }

    #[test]
    fn config_ids_and_locale_keys_round_trip() {
        let options = languages();
        assert_eq!(options.len(), 18);
        for (i, item) in options.iter().enumerate().skip(1) {
            assert_eq!(language_id(&item.name), i as u16);
            assert_eq!(&select_language(&item.key, false, ""), item);
            assert_eq!(&select_language(&item.name, true, ""), item);
        }
        assert_eq!(language_id("Dutch"), 12);
        assert_eq!(language_value("unknown"), "Auto");
        assert_eq!(language_key("unknown", "ja_JP.UTF-8"), "");
    }

    #[test]
    fn auto_resolves_to_the_system_key_but_keeps_its_saved_sentinel() {
        let system = "nl_NL.UTF-8";
        let initial = select_language(&language_key("Auto", system), false, system);
        assert_eq!(initial.name, "Dutch");
        let automatic = select_language("Auto", true, system);
        assert_eq!(automatic.key, system);
        assert_eq!(automatic.name, "Auto");
        assert_eq!(select_language("None", false, system).name, system);
        assert_eq!(select_language("xx_XX", false, system).name, "English");
        assert_eq!(
            language_setting("Dutch", "Auto", false),
            LanguageSetting {
                id: 12,
                apply: false
            }
        );
        assert_eq!(
            language_setting("Auto", "Auto", true),
            LanguageSetting {
                id: 1337,
                apply: true
            }
        );
        assert_eq!(
            language_setting("English", "Dutch", true),
            LanguageSetting {
                id: 12,
                apply: true
            }
        );
    }
}
