//! Keep one immutable set of article rules per scanning or screen thread.
//! A locale change or an edit to the word list invalidates it on next use.
use super::{
    Codecs, Mapping,
    ffi::{self, SortLocale},
    mapped_bytes, source,
};
use crate::{
    catalog::{Prefixes, ffi::Alphabet, prefixes},
    settings::{Registry, ffi::Field},
};
use cxx::UniquePtr;
use std::{borrow::Cow, cell::RefCell, rc::Rc};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Rules {
    locale: UniquePtr<SortLocale>,
    words: Vec<Field>,
    articles: Box<Prefixes>,
}

impl Rules {
    fn load(words: &[Field]) -> Result<Self> {
        let mut locale = ffi::sort_locale()?;
        let mut alphabet = Alphabet {
            lower: [0; 256],
            space: [false; 256],
        };
        locale.alphabet(&mut alphabet.lower, &mut alphabet.space)?;
        let terms = words
            .iter()
            .map(|w| String::from_utf8(w.bytes.clone()))
            .collect::<std::result::Result<_, _>>()?;
        let articles = prefixes(terms, alphabet);
        if !articles.pattern().is_empty() {
            locale.pin_mut().compile(articles.pattern())?;
        }
        Ok(Self {
            locale,
            words: words.to_vec(),
            articles,
        })
    }

    fn current(settings: &Registry) -> Result<Rc<Self>> {
        thread_local! {
            static CACHE: RefCell<Option<Rc<Rules>>> = const { RefCell::new(None) };
        }
        let item = settings.setting("game/sorting_ignore");
        let item = item.get();
        item.check_list()?;
        let words = &item.value.text;
        CACHE.with(|cache| {
            if let Some(rules) = cache.borrow().as_ref()
                && rules.locale.current()
                && rules.words == *words
            {
                return Ok(Rc::clone(rules));
            }
            // Only publish successfully compiled rules. Keep this pair on
            // the same snapshot even if a conversion changes the locale.
            let rules = Rc::new(Self::load(words)?);
            cache.replace(Some(Rc::clone(&rules)));
            Ok(rules)
        })
    }

    fn key<'a>(&self, host: &Codecs, bytes: &'a [u8]) -> Result<Cow<'a, [u8]>> {
        let (text, charset) = source(host, bytes)?;
        let raw = mapped_bytes(host, text, &charset, &[], Mapping::Keep)?;
        if !self.articles.pattern().is_empty() {
            return Ok(Cow::Owned(self.locale.replace(&raw, "$3,$2")?));
        }
        let sorted = self.articles.reorder(&raw);
        Ok(if sorted.is_empty() {
            raw
        } else {
            Cow::Owned(sorted)
        })
    }
}

pub(crate) struct Keys<'a> {
    pub artist: Cow<'a, [u8]>,
    pub title: Cow<'a, [u8]>,
}

pub(crate) fn sort_keys<'a>(
    host: &Codecs,
    settings: &Registry,
    artist: &'a [u8],
    title: &'a [u8],
) -> Result<Keys<'a>> {
    let rules = Rules::current(settings)?;
    Ok(Keys {
        artist: rules.key(host, artist)?,
        title: rules.key(host, title)?,
    })
}
