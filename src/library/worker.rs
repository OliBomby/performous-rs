//! The song scanner owns its inputs and its native locale adapter. Only the
//! song handles and the persistent ID index are shared with the UI.

use super::{Progress, Reload};
use crate::{assets::types::Name, catalog::SongIndex};
use std::io;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

pub struct Loader {
    progress: Progress,
    songs: SongIndex,
    export: Vec<u8>,
    worker: Option<JoinHandle<()>>,
    pending: Arc<Mutex<Option<Vec<Name>>>>,
}

pub(crate) fn loader(songs: &SongIndex, export: &[u8]) -> Loader {
    Loader {
        progress: Progress::default(),
        songs: songs.clone(),
        export: export.to_vec(),
        worker: None,
        pending: Arc::default(),
    }
}

impl Loader {
    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    // Restore persistent IDs on the first pass only. A reload queued during
    // startup must use the same live index, including any subsequent edits.
    pub(crate) fn start_configured(
        &mut self,
        settings: &crate::settings::Registry,
        initialize: impl FnOnce(&SongIndex) + Send + 'static,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut initialize = Some(initialize);
        self.launch(Self::configured_folders(settings)?, move |request, index, export| {
            super::loader::run_scan(request, index, export, initialize.take());
        })?;
        Ok(())
    }

    pub(crate) fn reload_configured(
        &mut self,
        settings: &crate::settings::Registry,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.start_configured(settings, |_| {})
    }

    // The scan owns both lists before we wait for the previous worker
    // or create its successor. No settings lock spans either operation.
    fn configured_folders(settings: &crate::settings::Registry) -> Result<Vec<Name>, String> {
        let system = settings.setting("paths/system-songs");
        let system = system.get();
        let system = system.list()?;
        let user = settings.setting("paths/songs");
        let user = user.get();
        Ok(system.iter().chain(user.list()?).cloned().collect())
    }

    fn launch(
        &mut self,
        folders: Vec<Name>,
        mut scan: impl FnMut(&mut Reload, &SongIndex, &[u8]) + Send + 'static,
    ) -> io::Result<()> {
        // Check and enqueue under the same lock the worker uses to finish.
        // A request racing completion either starts a worker or reaches the old one.
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if self.progress.running() {
                *pending = Some(folders);
                return Ok(());
            }
        }
        let Some(mut request) = self.progress.begin(folders) else {
            return Ok(());
        };
        if let Some(previous) = self.worker.take() {
            let _ = previous.join();
        }
        let songs = self.songs.clone();
        let export = self.export.clone();
        let pending = self.pending.clone();
        self.worker = Some(thread::Builder::new().name("Song loader".into()).spawn(move || {
            loop {
                scan(&mut request, &songs, &export);
                let mut next = pending.lock().unwrap_or_else(|e| e.into_inner());
                if request.state.running()
                    && let Some(folders) = next.take()
                {
                    request.folders = folders;
                } else {
                    // Only the last pass publishes completion and releases the web snapshot.
                    drop(request);
                    break;
                }
            }
        })?);
        Ok(())
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.progress.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::types::Field;
    use std::sync::mpsc::channel;

    #[test]
    fn busy_worker_runs_only_the_latest_folder_request_before_notifying() {
        let mut loader = loader(&SongIndex::default(), b"");
        let mut settings = crate::settings::registry();
        for (key, folder) in [("paths/system-songs", "installed"), ("paths/songs", "custom")] {
            let item = settings.setup_item(key.into());
            *item = crate::settings::blank_item("string_list");
            item.list_mut().unwrap().push(Field {
                bytes: folder.as_bytes().to_vec(),
            });
        }
        let (seen, passes) = channel();
        let (resume, wait) = channel();
        loader
            .launch(Loader::configured_folders(&settings).unwrap(), move |request, _, _| {
                seen.send(
                    request
                        .folders
                        .iter()
                        .map(|name| name.bytes.clone())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
                wait.recv().unwrap();
            })
            .unwrap();
        assert_eq!(passes.recv().unwrap(), [b"installed".to_vec(), b"custom".to_vec()]);
        for folder in ["intermediate", "latest"] {
            settings.setup_item("paths/songs".into()).list_mut().unwrap()[0].bytes = folder.into();
            loader.reload_configured(&settings).unwrap();
        }
        settings.setup_item("paths/songs".into()).list_mut().unwrap().clear();
        resume.send(()).unwrap();
        assert_eq!(passes.recv().unwrap(), [b"installed".to_vec(), b"latest".to_vec()]);
        assert!(loader.progress.running());
        assert!(!loader.progress.take_notice());
        resume.send(()).unwrap();
        loader.worker.take().unwrap().join().unwrap();
        assert!(passes.try_recv().is_err());
        assert!(loader.progress.take_notice());
        assert!(!loader.progress.take_notice());
    }

    #[test]
    fn dropping_the_loader_cancels_and_joins_the_only_active_scan() {
        let mut loader = loader(&crate::catalog::SongIndex::default(), b"");
        let (ready, started) = channel();
        let (done, finished) = channel();
        loader
            .launch(Vec::new(), move |request, _, _| {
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
            .launch(Vec::new(), |_, _, _| panic!("concurrent reload"))
            .unwrap();
        let state = loader.progress().clone();
        drop(loader);
        assert_eq!(finished.try_recv(), Ok(1));
        assert!(!state.take_notice());
    }
}
