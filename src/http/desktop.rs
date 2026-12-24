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

#[derive(Default)]
pub(crate) struct Notice {
    pub text: String,
    pub url: Option<Arc<str>>,
}

impl Notice {
    pub(super) fn status(text: String) -> Self {
        Self { text, url: None }
    }

    pub(super) fn ready(address: &str, configured: &str) -> Self {
        let configured = configured.trim();
        let (text, url) = if configured.is_empty() {
            (address, format!("http://{address}"))
        } else {
            (configured, configured.to_owned())
        };
        // A reverse proxy can expose a local listener. Check the advertised
        // destination, not the interface the server bound to.
        let scannable = url.parse::<axum::http::Uri>().is_ok_and(|uri| {
            matches!(uri.scheme_str(), Some("http" | "https"))
                && uri.host().is_some_and(|host| {
                    !host.is_empty()
                        && !host.eq_ignore_ascii_case("localhost")
                        && !matches!(host, "127.0.0.1" | "[::1]")
                })
        });
        Self {
            text: text.into(),
            url: scannable.then(|| url.into()),
        }
    }
}

pub(super) struct Host {
    progress: Progress,
    notice: Arc<Mutex<Notice>>,
    pub queue: Arc<Queue>,
    pub(super) view: WebView,
}

impl Host {
    pub(super) fn notify(&self, notice: Notice) {
        *self.notice.lock().unwrap_or_else(|e| e.into_inner()) = notice;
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

    pub(crate) fn browse(
        &mut self,
        list: List,
        query: &str,
        order: &WebOrder,
    ) -> AssetResult<String> {
        let rows = self.progress.web_songs();
        if self.progress.take_metadata_change() {
            self.view.invalidate();
        }
        let indices = self.view.indices(&rows, query, order)?;
        web::browse(list, indices.iter().map(|&i| &rows[i]))
    }

    pub fn playlist(&self) -> Vec<Song> {
        let queue = self.queue.snapshot();
        let mut start = queue.first_start;
        queue
            .items()
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut song = web::playlist_song(row);
                song.starts_in = Some(start);
                song.confirmed = Some(index < queue.confirmed);
                start += song.duration + queue.gap;
                song.entry_id = Some(row.id);
                song.requested_by.clone_from(&row.requested_by);
                song
            })
            .collect()
    }

    pub fn add(&self, wanted: &Song) -> Added {
        let rows = self.progress.web_songs();
        let selected = if let Some(id) = wanted.chart_id {
            rows.iter().find(|row| row.id == id)
        } else {
            // Older clients send only metadata. Never guess between different charts.
            let mut matches = rows
                .iter()
                .filter(|row| wanted.matches(&row.song.read().info));
            let Some(first) = matches.next() else {
                return Added::Missing;
            };
            if matches.any(|row| row.id != first.id) {
                return Added::Missing;
            }
            Some(first)
        };
        let Some(row) = selected else {
            return Added::Missing;
        };
        let chart = row.song.read();
        if chart.status == LoadStatus::ParserError {
            return Added::Broken;
        }
        logging::record(
            System::WebServer,
            Level::Debug,
            format!(
                "Adding {} - {} to the playlist.",
                chart.info.artist, chart.info.title
            )
            .as_bytes(),
        );
        drop(chart);
        self.queue
            .push_request(row.song.clone(), wanted.requested_by.clone());
        Added::Queued
    }
}

const WEB_SETTINGS: [&str; 3] = [
    "game/webserver_access",
    "game/webserver_port",
    "game/webserver_fallback_port",
];

pub(crate) struct Service {
    settings: [crate::settings::Binding; 3],
    current: Option<Result<[u16; 3], String>>,
    running: Option<Server>,
}

impl Service {
    pub(crate) fn new(settings: &crate::settings::Registry) -> Self {
        Self {
            settings: WEB_SETTINGS.map(|key| settings.setting(key)),
            current: None,
            running: None,
        }
    }

    fn config(&self) -> Result<[u16; 3], String> {
        let [access, port, fallback] = &self.settings;
        Ok([
            access.get().count()?,
            port.get().count()?,
            fallback.get().count()?,
        ])
    }

    /// Run between frames without the browser lock. A request using theme
    /// assets or translations may still need that lock before it can exit.
    pub(crate) fn update(
        &mut self,
        progress: &Progress,
        notice: &Arc<Mutex<Notice>>,
        queue: &Arc<Queue>,
    ) {
        let next = self.config();
        if self.current.as_ref() == Some(&next) {
            return;
        }
        // Release both worker threads and the socket before reusing a port.
        drop(self.running.take());
        self.current = Some(next.clone());
        *notice.lock().unwrap_or_else(|e| e.into_inner()) = Notice::default();
        let host = Host {
            progress: progress.clone(),
            notice: notice.clone(),
            view: WebView::default(),
            queue: queue.clone(),
        };
        match next.and_then(|config| Server::open(host, config)) {
            Ok(server) => self.running = server,
            Err(error) => {
                let message = format!("Error starting webserver. Exception={error}.");
                logging::record(System::WebServer, Level::Error, message.as_bytes());
                *notice.lock().unwrap_or_else(|e| e.into_inner()) = Notice::status(message);
            }
        }
    }

    pub(crate) fn stop(&mut self) {
        self.running = None;
        self.current = None;
    }
}

struct Server {
    listener: Arc<super::Listener>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn open(mut host: Host, [access, port, fallback]: [u16; 3]) -> Result<Option<Self>, String> {
        let local = match access {
            0 => return Ok(None),
            1 => true,
            2 => false,
            _ => return Err(format!("Invalid webserver access mode {access}")),
        };
        host.notify(Notice::status("Trying to connect to webserver".into()));
        let listener: Arc<super::Listener> = super::listener(local, port, fallback)
            .map_err(|e| e.to_string())?
            .into();
        let reader = listener.clone();
        let worker = std::thread::Builder::new()
            .spawn(move || reader.dispatch(&mut host))
            .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            listener,
            worker: Some(worker),
        }))
    }
}

impl Drop for Server {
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

    #[test]
    fn menu_advertises_the_event_url_or_the_actual_bound_port() {
        let event = "https://karaoke.example.org:8443/request/?room=1";
        let notice = Notice::ready("127.0.0.1:8000", &format!("  {event} "));
        assert_eq!(notice.text, event);
        assert_eq!(notice.url.as_deref(), Some(event));

        let notice = Notice::ready("192.168.1.5:8001", " ");
        assert_eq!(notice.text, "192.168.1.5:8001");
        assert_eq!(notice.url.as_deref(), Some("http://192.168.1.5:8001"));
    }

    #[test]
    fn menu_has_no_code_for_local_addresses_or_status_messages() {
        for notice in [
            Notice::ready("127.0.0.1:8000", ""),
            Notice::ready("localhost:8000", ""),
            Notice::ready("192.168.1.5:8000", "invalid address"),
            Notice::status("Trying to connect to webserver".into()),
        ] {
            assert!(notice.url.is_none(), "{}", notice.text);
        }
    }

    #[test]
    fn changing_web_settings_replaces_the_listener_only_when_needed() {
        let mut settings = crate::settings::registry();
        for name in WEB_SETTINGS {
            *settings.setup_item(name.into()) = crate::settings::blank_item("uint");
        }
        let host = host();
        let update =
            |service: &mut Service| service.update(&host.progress, &host.notice, &host.queue);
        let mut service = Service::new(&settings);
        let [access, _, fallback] = WEB_SETTINGS.map(|key| settings.setting(key));
        update(&mut service);
        assert!(service.running.is_none());
        access.edit().set_count(1).unwrap();
        update(&mut service);
        let listener =
            |service: &Service| Arc::downgrade(&service.running.as_ref().unwrap().listener);
        let first = listener(&service);
        update(&mut service);
        assert!(first.ptr_eq(&listener(&service)));
        fallback.edit().set_count(8001).unwrap();
        update(&mut service);
        assert!(first.upgrade().is_none());
        let second = listener(&service);
        access.edit().set_count(0).unwrap();
        update(&mut service);
        assert!(second.upgrade().is_none());
        assert!(service.running.is_none());
        assert!(host.notice.lock().unwrap().text.is_empty());
    }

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
            let mut chart = first.edit();
            chart.info.language = "English".into();
            chart.info.provider = "Provider".into();
            chart.info.comment = "comment".into();
            chart.status = LoadStatus::ParserError;
        }
        let second = song("", "Short");
        let songs = [
            library::Live { id: 0, song: first },
            library::Live {
                id: 1,
                song: second,
            },
        ];
        let snapshots = songs.each_ref().map(|live| {
            let chart = live.song.read();
            let mut row = web::snapshot(&chart.info, chart.status == LoadStatus::ParserError, 0.);
            row.chart_id = Some(live.id);
            row
        });
        for list in [List::Library, List::Search] {
            let json = web::browse(list, songs.iter()).unwrap();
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
    fn adding_a_duplicate_uses_the_displayed_chart_across_rescans() {
        crate::collation::publish("en", "en").unwrap();
        let mut host = host();
        let mut broken = song("Artist", "Track");
        broken.edit().status = LoadStatus::ParserError;
        let good = song("Artist", "Track");
        let progress = host.progress.clone();
        let store = progress.songs();
        store.publish(7, broken.clone());
        store.publish(0, good.clone());
        for list in [List::Library, List::Search] {
            let json = host.browse(list, "Track", &web_order("")).unwrap();
            let rows: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
            let healthy = rows.iter().find(|row| row["HasError"] == false).unwrap();
            assert_eq!(healthy["ChartId"], 0);
            let mut data = healthy.clone();
            data["RequestedBy"] = "Lee".into();
            let mut request = web::post("/api/add", data.to_string().as_bytes(), 0).song;
            assert_eq!(host.add(&request), Added::Queued);
            assert_eq!(host.queue.take(0).as_ref(), Some(&good));
            request.chart_id = None;
            assert_eq!(host.add(&request), Added::Missing);
            request.chart_id = Some(7);
            assert_eq!(host.add(&request), Added::Broken);
            assert!(host.queue.empty());
        }
        let request = web::snapshot(&good.read().info, false, 0.);
        store.clear();
        store.publish(7, broken);
        assert_eq!(host.add(&request), Added::Broken);
        let stale = Song {
            chart_id: Some(0),
            ..request
        };
        assert_eq!(host.add(&stale), Added::Missing);
        let replacement = song("Artist", "Track");
        store.publish(0, replacement.clone());
        assert_eq!(host.add(&stale), Added::Queued);
        assert_eq!(host.queue.take(0).as_ref(), Some(&replacement));
    }

    #[test]
    fn duplicate_requests_keep_their_own_names_after_a_move() {
        let mut host = host();
        host.progress.songs().publish(0, song("Artist", "Track"));
        let mut request = browse(&mut host, "", &web_order("")).unwrap().remove(0);
        for name in ["Maya", "Jules"] {
            request.requested_by = Some(name.into());
            assert_eq!(host.add(&request), Added::Queued);
        }
        host.queue.move_song(0, 1);
        let json = web::songs(List::Playlist, &host.playlist()).unwrap();
        let rows: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(rows[0]["RequestedBy"], "Jules");
        assert_eq!(rows[0]["StartsIn"], 0.);
        assert_eq!(rows[0]["Confirmed"], true);
        assert!(rows[1]["StartsIn"].as_f64().unwrap() > 0.);
        assert_eq!(rows[1]["RequestedBy"], "Maya");
        assert!(
            !host
                .browse(List::Library, "", &web_order(""))
                .unwrap()
                .contains("RequestedBy")
        );
    }

    #[test]
    fn playlist_edits_check_the_displayed_entry_even_for_duplicate_songs() {
        let host = host();
        let same = song("Zed", "Alpha");
        host.queue.push(same.clone());
        host.queue.push(same);
        host.queue.push(song("Anne", "West"));
        let json = web::songs(web::types::List::Playlist, &host.playlist()).unwrap();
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
        assert_eq!(host.playlist()[1].entry_id, remaining);
    }

    #[test]
    fn web_requests_run_while_the_desktop_owns_the_frame() {
        let mut host = host();
        let progress = host.progress.clone();
        let first = song("Zed", "Alpha");
        progress.songs().publish(0, first.clone());
        progress.songs().publish(1, song("Anne", "West"));
        let frame = progress.lock_browser();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            crate::collation::publish("en", "en").unwrap();
            let order = web_order("sort=artist&order=ascending");
            let all = browse(&mut host, "", &order).unwrap();
            assert_eq!(all[0].title, "West");
            let found = browse(&mut host, "Alpha", &web_order("")).unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(host.add(&found[0]), Added::Queued);
            assert_eq!(host.playlist()[0].title, "Alpha");
            assert_eq!(host.queue.take(0).as_ref(), Some(&first));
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
        for (id, artist, title) in [(0, "Á", "A"), (1, "A", "Z"), (2, "B", "B")] {
            host.progress.songs().publish(id, song(artist, title));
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
        host.progress.songs().publish(3, first.clone());
        host.progress.songs().publish(4, song("Two", "B"));
        let order = web_order("sort=title&order=descending");
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "B");
        {
            let mut chart = first.edit();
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
        host.progress.songs().publish(5, song("One", "Old"));
        let scan = host.progress.begin(Vec::new()).unwrap();
        host.progress.songs().clear();
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "Old");
        host.progress.songs().publish(6, song("Two", "New"));
        assert_eq!(browse(&mut host, "", &order).unwrap()[0].title, "Old");
        drop(scan);
        let rows = browse(&mut host, "", &order).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "New");
        host.progress.songs().publish(7, song("Three", "Younger"));
        let rows = browse(&mut host, "", &order).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Younger");
    }
}
