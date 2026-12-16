//! The song scanner owns its inputs and its native locale adapter. Only the
//! song handles and the persistent ID index are shared with the UI.

use super::{Progress, Reload, progress};
use crate::{catalog::SongIndex, settings::ffi::Field};
use std::io;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

pub struct Loader {
    progress: Box<Progress>,
    songs: SongIndex,
    export: Vec<u8>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

pub(crate) fn loader(songs: &SongIndex, export: &[u8]) -> Box<Loader> {
    Box::new(Loader {
        progress: progress(),
        songs: songs.clone(),
        export: export.to_vec(),
        worker: Mutex::default(),
    })
}

impl Loader {
    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn reload_configured(
        &self,
        settings: &crate::settings::Registry,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let request = self.configured_request(settings)?;
        self.launch(request, super::loader::run_scan)?;
        Ok(())
    }

    // The scan owns both lists before we wait for the previous worker
    // or create its successor. No settings lock spans either operation.
    fn configured_request(
        &self,
        settings: &crate::settings::Registry,
    ) -> Result<Option<Reload>, String> {
        let system = settings.setting("paths/system-songs");
        let system = system.get();
        system.check_list()?;
        let user = settings.setting("paths/songs");
        let user = user.get();
        user.check_list()?;
        Ok(self.progress.begin(&system.value.text, &user.value.text))
    }

    pub fn reload(&self, system: &[Field], user: &[Field]) -> io::Result<()> {
        self.launch(self.progress.begin(system, user), super::loader::run_scan)
    }

    fn launch(
        &self,
        request: Option<Reload>,
        scan: impl FnOnce(Reload, &SongIndex, &[u8]) + Send + 'static,
    ) -> io::Result<()> {
        let Some(request) = request else {
            return Ok(());
        };
        let songs = self.songs.clone();
        let export = self.export.clone();
        let mut slot = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        // Never wait on an active scan while the caller owns the browser.
        // An accepted reload can only replace an already finished scan.
        if let Some(previous) = slot.take() {
            let _ = previous.join();
        }
        *slot = Some(
            thread::Builder::new()
                .name("Song loader".into())
                .spawn(move || scan(request, &songs, &export))?,
        );
        Ok(())
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.progress.cancel();
        if let Some(worker) = self
            .worker
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn configured_requests_release_the_settings_and_skip_a_busy_worker() {
        let loader = loader(&SongIndex::default(), b"");
        let mut settings = crate::settings::registry();
        for (key, folder) in [
            ("paths/system-songs", "installed"),
            ("paths/songs", "custom"),
        ] {
            let item = settings.setup_item(key.into());
            *item = crate::settings::blank_item("string_list");
            item.value.text.push(Field {
                bytes: folder.as_bytes().to_vec(),
            });
        }
        let first = loader.configured_request(&settings).unwrap().unwrap();
        settings.setup_item("paths/songs".into()).value.text.clear();
        assert_eq!(first.folders[1].bytes, b"custom");

        assert!(loader.configured_request(&settings).unwrap().is_none());
        assert!(loader.worker.lock().unwrap().is_none());
        assert!(loader.progress.running());
        drop(first);

        let next = loader.configured_request(&settings).unwrap().unwrap();
        assert_eq!(next.folders.len(), 1);
        assert_eq!(next.folders[0].bytes, b"installed");
    }

    #[test]
    fn dropping_the_loader_cancels_and_joins_the_only_active_scan() {
        let loader = loader(&crate::catalog::SongIndex::default(), b"");
        let (ready, started) = channel();
        let (done, finished) = channel();
        loader
            .launch(loader.progress.begin(&[], &[]), move |request, _, _| {
                let state = &request.state;
                ready.send(()).unwrap();
                while state.running() {
                    std::thread::yield_now();
                }
                done.send(1).unwrap();
            })
            .unwrap();
        started.recv().unwrap();
        loader
            .launch(loader.progress.begin(&[], &[]), |_, _, _| {
                panic!("concurrent reload")
            })
            .unwrap();
        let state = loader.progress().clone();
        drop(loader);
        assert_eq!(finished.try_recv(), Ok(1));
        assert!(!state.take_notice());
    }
}
