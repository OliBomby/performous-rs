//! Web requests share song handles and the queue. The desktop browser and
//! scorebook never leave the display thread.
use super::types::Added;
use crate::{
    browser::{WebView, types::WebOrder},
    graph::AssetResult,
    library::{Progress, types::LoadStatus},
    logging::{
        self,
        types::{Level, System},
    },
    playlist::Queue,
    web::{
        self,
        types::{List, Song, Translation},
    },
};
use std::sync::{Arc, Mutex};

pub(super) struct Host {
    progress: Progress,
    notice: Arc<Mutex<String>>,
    pub queue: Arc<Queue>,
    pub(super) view: WebView,
}

impl Host {
    pub fn notify(&self, message: &str) {
        message.clone_into(&mut self.notice.lock().unwrap_or_else(|e| e.into_inner()));
    }

    pub fn asset(&self, path: &str) -> AssetResult<Vec<u8>> {
        let filename = crate::assets::theme_leaf(path)?;
        let _frame = self.progress.lock_browser();
        Ok(crate::settings::desktop_settings().theme_path(filename)?)
    }

    pub fn language(&self) -> AssetResult<Vec<Translation>> {
        let _frame = self.progress.lock_browser();
        let labels = crate::settings::types::config_labels()?;
        web::LABELS
            .iter()
            .map(|message| {
                let bytes = message.as_bytes();
                Ok(Translation {
                    key: crate::encoding::map_case(bytes, crate::encoding::types::Mapping::Lower)?,
                    text: String::from_utf8(labels.translate(bytes))?,
                })
            })
            .collect()
    }

    pub fn browse(&mut self, list: List, query: &str, order: &WebOrder) -> AssetResult<String> {
        let rows = self.progress.web_songs();
        if self.progress.take_metadata_change() {
            self.view.invalidate();
        }
        let indices = self.view.indices(&rows, query, order)?;
        web::browse(list, indices.iter().map(|&i| &rows[i].song))
    }

    pub fn playlist(&self) -> AssetResult<Vec<Song>> {
        self.queue
            .snapshot()
            .items()
            .iter()
            .map(|row| {
                let mut song = web::playlist_song(&row.song)?;
                song.entry_id = Some(row.id);
                Ok(song)
            })
            .collect()
    }

    pub fn add(&self, wanted: &Song) -> AssetResult<Added> {
        let rows = self.progress.web_songs();
        for row in rows.iter() {
            let song = &row.song;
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
    }
}

pub(crate) struct Service {
    listener: Arc<super::Listener>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Service {
    pub(crate) fn start(
        progress: Progress,
        notice: Arc<Mutex<String>>,
        queue: Arc<Queue>,
    ) -> Option<Self> {
        let host = Host {
            progress,
            notice,
            view: WebView::default(),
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

    fn open(mut host: Host) -> AssetResult<Option<Self>> {
        use crate::settings::{desktop_settings, types::Item};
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
        let worker = std::thread::Builder::new().spawn(move || reader.dispatch(&mut host))?;
        Ok(Some(Self {
            listener,
            worker: Some(worker),
        }))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // The frame loop releases the browser lock before stopping.
        self.listener.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{browser::web_order, library};
    use std::{sync::mpsc, time::Duration};

    fn host() -> Host {
        Host {
            progress: Progress::default(),
            queue: Arc::default(),
            notice: Arc::default(),
            view: WebView::default(),
        }
    }

    fn browse(host: &mut Host, query: &str, order: &WebOrder) -> AssetResult<Vec<Song>> {
        let list = if query.is_empty() {
            List::Library
        } else {
            List::Search
        };
        Ok(serde_json::from_str(&host.browse(list, query, order)?)?)
    }

    fn song(artist: &str, title: &str) -> library::Song {
        let mut chart = library::empty_chart(0);
        chart.info.artist = artist.into();
        chart.info.title = title.into();
        chart.collate(artist.as_bytes(), title.as_bytes(), b"track.txt");
        chart.set_cached_duration(60.);
        library::Song::new(chart)
    }

    #[test]
    fn streamed_results_match_snapshots_and_clear_previous_metadata() {
        let mut first = song("A\nB", "🎤 \"title\"");
        {
            let mut chart = first.edit().unwrap();
            chart.info.language = "English".into();
            chart.info.provider = "Provider".into();
            chart.info.comment = "comment".into();
            chart.status = LoadStatus::ParserError;
        }
        let second = song("", "Short");
        let songs = [&first, &second];
        let snapshots = songs.map(|song| {
            let chart = song.read().unwrap();
            web::snapshot(&chart.info, chart.status == LoadStatus::ParserError, 0.)
        });
        for list in [List::Library, List::Search] {
            let json = web::browse(list, songs.into_iter()).unwrap();
            assert_eq!(json, web::songs(list, &snapshots).unwrap());
            let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed[0]["HasError"], true);
            assert_eq!(parsed[1]["HasError"], false);
            assert_eq!(parsed[1]["Comment"], "");
            if list == List::Library {
                assert_eq!(parsed[0]["name"], "A\nB 🎤 \"title\"");
            } else {
                assert!(parsed[0].get("name").is_none());
            }
        }
    }

    #[test]
    fn playlist_edits_check_the_displayed_entry_even_for_duplicate_songs() {
        let host = host();
        let same = song("Zed", "Alpha");
        host.queue.push(same.clone());
        host.queue.push(same);
        host.queue.push(song("Anne", "West"));
        let json = web::songs(web::types::List::Playlist, &host.playlist().unwrap()).unwrap();
        let rows: serde_json::Value = serde_json::from_str(&json).unwrap();
        let id = rows[0]["EntryId"].as_u64().unwrap();
        assert_ne!(rows[1]["EntryId"], id);
        let cmd = web::post(
            "/api/remove",
            format!(r#"{{"songId":0,"entryId":{id}}}"#).as_bytes(),
            3,
        );
        assert_eq!(cmd.entry_id, Some(id));
        assert!(host.queue.remove_at(0, cmd.entry_id));
        assert!(!host.queue.remove_at(0, cmd.entry_id));
        assert!(!host.queue.move_from(0, 1, cmd.entry_id));
        assert_eq!(host.queue.size(), 2);
        let remaining = rows[1]["EntryId"].as_u64();
        assert!(host.queue.move_from(0, 1, remaining));
        assert_eq!(host.playlist().unwrap()[1].entry_id, remaining);
    }

    #[test]
    fn web_requests_run_while_the_desktop_owns_the_frame() {
        let mut host = host();
        let progress = host.progress.clone();
        let first = song("Zed", "Alpha");
        progress.songs().publish(first.clone());
        progress.songs().publish(song("Anne", "West"));
        let frame = progress.lock_browser();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            crate::collation::publish("en", "en").unwrap();
            let order = web_order("sort=artist&order=ascending");
            let all = browse(&mut host, "", &order).unwrap();
            assert_eq!(all[0].title, "West");
            let found = browse(&mut host, "Alpha", &web_order("")).unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(host.add(&found[0]).unwrap(), Added::Queued);
            assert_eq!(host.playlist().unwrap()[0].title, "Alpha");
            assert!(host.queue.take(0).same(&first));
            tx.send(()).unwrap();
        });
        let result = rx.recv_timeout(Duration::from_secs(3));
        drop(frame);
        worker.join().unwrap();
        result.expect("web requests waited for the frame lock");
        assert!(
            progress.songs().changed(),
            "only the desktop acknowledges new rows"
        );
    }

    #[test]
    fn web_order_compares_accents_before_secondary_fields() {
        let mut host = host();
        for (artist, title) in [("Á", "A"), ("A", "Z"), ("B", "B")] {
            host.progress.songs().publish(song(artist, title));
        }
        let rows = browse(&mut host, "", &web_order("sort=artist&order=ascending")).unwrap();
        assert_eq!(
            rows.iter().map(|s| s.artist.as_str()).collect::<Vec<_>>(),
            ["A", "Á", "B"]
        );
    }

    #[test]
    fn individual_reload_invalidates_cached_order() {
        let mut host = host();
        let mut first = song("One", "A");
        host.progress.songs().publish(first.clone());
        host.progress.songs().publish(song("Two", "B"));
        let order = web_order("sort=title&order=descending");
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "B");
        {
            let mut chart = first.edit().unwrap();
            chart.info.title = "Z".into();
            chart.collate(b"One", b"Z", b"track.txt");
        }
        host.progress.metadata_changed();
        assert_eq!(browse(&mut host, "", &web_order("")).unwrap()[0].title, "Z");
    }

    #[test]
    fn reload_keeps_the_previous_list_until_publication_then_invalidates_the_view() {
        let mut host = host();
        let order = web_order("sort=title&order=descending");
        host.progress.songs().publish(song("One", "Old"));
        let scan = host.progress.begin(&[], &[]).unwrap();
        host.progress.songs().clear();
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "Old");
        host.progress.songs().publish(song("Two", "New"));
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "Old");
        drop(scan);
        let rows = browse(&mut host, "", &order).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "New");
        host.progress.songs().publish(song("Three", "Younger"));
        let rows = browse(&mut host, "", &order).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Younger");
    }
}
