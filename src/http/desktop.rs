//! The optional list reader shares the desktop catalog and queue. Screen
//! objects and their OpenGL resources stay on the display thread.
use super::ffi::Added;
use crate::{
    browser::{
        Catalog,
        ffi::{SongAccess, WebOrder},
    },
    graph::AssetResult,
    library::{Progress, ffi::LoadStatus},
    logging::{
        self,
        ffi::{Level, System},
    },
    playlist::Queue,
    web::{
        self,
        ffi::{Song, Translation},
    },
};
use std::sync::{Arc, Mutex};

pub(super) struct Host {
    progress: Progress,
    catalog: Arc<Mutex<Catalog>>,
    pub queue: Arc<Queue>,
}

impl Host {
    // Acquire the frame lock before the catalog, just as on the desktop.
    // A queued snapshot releases its queue lock before accessing the frame.
    fn with_catalog<T>(&self, action: impl FnOnce(&mut Catalog) -> T) -> T {
        let _frame = self.progress.lock_browser();
        let mut catalog = self.catalog.lock().unwrap_or_else(|e| e.into_inner());
        action(&mut catalog)
    }

    pub fn notify(&self, message: &str) {
        self.with_catalog(|catalog| message.clone_into(&mut catalog.notice));
    }

    pub fn asset(&self, path: &str) -> AssetResult<Vec<u8>> {
        let filename = crate::assets::theme_leaf(path)?;
        let _frame = self.progress.lock_browser();
        Ok(crate::settings::desktop_settings().theme_path(filename)?)
    }

    pub fn language(&self) -> AssetResult<Vec<Translation>> {
        let _frame = self.progress.lock_browser();
        let labels = crate::settings::ffi::config_labels()?;
        let codecs = crate::library::ffi::chart_locale()?.locale().codecs();
        web::LABELS
            .iter()
            .map(|message| {
                let bytes = message.as_bytes();
                Ok(Translation {
                    key: crate::encoding::map_case(
                        codecs,
                        bytes,
                        crate::encoding::ffi::Mapping::Lower,
                    )?,
                    text: String::from_utf8(labels.translate(bytes)?)?,
                })
            })
            .collect()
    }

    fn search<T>(
        &self,
        query: &str,
        action: impl FnOnce(&mut crate::browser::Browser, &SongAccess<'_>) -> AssetResult<T>,
    ) -> AssetResult<T> {
        self.with_catalog(|catalog| {
            let access = SongAccess {
                store: self.progress.songs(),
                book: catalog.history.history(),
                charts: crate::library::ffi::chart_locale()?,
            };
            catalog.view.search(&access, query)?;
            action(&mut catalog.view, &access)
        })
    }

    pub fn browse(&self, query: &str, refresh: bool, order: &WebOrder) -> AssetResult<Vec<Song>> {
        self.search(query, |view, access| {
            if refresh {
                if order.valid {
                    view.sort_specific(access, order.order.repr, order.descending)?;
                }
                view.update(access)?;
            }
            view.visible()
                .iter()
                .map(|&i| Ok(web::song_snapshot(&view.rows()[i].song, false)?))
                .collect()
        })
    }

    pub fn playlist(&self) -> AssetResult<Vec<Song>> {
        self.queue
            .snapshot()
            .items()
            .iter()
            .map(|row| {
                let _frame = self.progress.lock_browser();
                Ok(web::song_snapshot(&row.song, true)?)
            })
            .collect()
    }

    pub fn add(&self, wanted: &Song) -> AssetResult<Added> {
        self.search("", |view, _| {
            for &i in view.visible() {
                let song = &view.rows()[i].song;
                let chart = song.read().ok_or("Missing song")?;
                if !wanted.matches(&chart.info) {
                    continue;
                }
                if chart.status == LoadStatus::ParserError {
                    return Ok(Added::Broken);
                }
                drop(chart);
                logging::record(
                    System::WEBSERVER,
                    Level::Debug,
                    format!(
                        "Adding {} - {} to the playlist.",
                        wanted.artist, wanted.title
                    )
                    .as_bytes(),
                );
                self.queue.push(song.clone());
                return Ok(Added::Queued);
            }
            Ok(Added::Missing)
        })
    }
}

#[cfg(feature = "desktop-sdl")]
pub(crate) struct Service {
    listener: Arc<super::Listener>,
    worker: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "desktop-sdl")]
impl Service {
    pub(crate) fn start(
        progress: Progress,
        catalog: Arc<Mutex<Catalog>>,
        queue: Arc<Queue>,
    ) -> Option<Self> {
        let host = Host {
            progress,
            catalog,
            queue,
        };
        match Self::open(host) {
            Ok(service) => service,
            Err(error) => {
                logging::record(
                    System::WEBSERVER,
                    Level::Error,
                    format!("Error starting webserver. Exception={error}.").as_bytes(),
                );
                None
            }
        }
    }

    fn open(host: Host) -> AssetResult<Option<Self>> {
        use crate::settings::{desktop_settings, ffi::Item};
        let count = |key| desktop_settings().read(key, Item::count);
        let access = count("game/webserver_access")?;
        if access == 0 {
            logging::record(System::WEBSERVER, Level::Notice, b"Not starting webserver.");
            return Ok(None);
        }
        let listener: Arc<super::Listener> = super::listener(
            access == 1,
            count("game/webserver_port")?,
            count("game/webserver_fallback_port")?,
        )?
        .into();
        let reader = listener.clone();
        let worker = std::thread::Builder::new().spawn(move || reader.dispatch(&host))?;
        Ok(Some(Self {
            listener,
            worker: Some(worker),
        }))
    }
}

#[cfg(feature = "desktop-sdl")]
impl Drop for Service {
    fn drop(&mut self) {
        // The frame loop releases the browser lock before stopping.
        self.listener.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
