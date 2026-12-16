use super::{Name, Roots};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

pub struct Backgrounds {
    files: Vec<Name>,
    index: u32,
    worker: Option<Worker>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    messages: mpsc::Receiver<Name>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.handle.take() {
            let _ = thread.join();
        }
    }
}

pub fn backgrounds(roots: &Roots) -> io::Result<Box<Backgrounds>> {
    let stop = Arc::new(AtomicBool::new(false));
    let cancelled = stop.clone();
    let (tx, messages) = mpsc::channel();
    let directories = roots.directories.clone();
    let handle = thread::Builder::new()
        .name("backgrounds".into())
        .spawn(move || {
            for dir in directories {
                if cancelled.load(Ordering::Relaxed) {
                    break;
                }
                scan(&dir.join("backgrounds"), &cancelled, &tx);
            }
        })?;
    Ok(Box::new(Backgrounds {
        files: Vec::new(),
        index: 0,
        worker: Some(Worker {
            stop,
            messages,
            handle: Some(handle),
        }),
    }))
}

fn scan(dir: &Path, cancelled: &AtomicBool, tx: &mpsc::Sender<Name>) {
    // Match the native component count limit, including the root and drive.
    if dir.components().count() > 20 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        let file = entry.path();
        if file.is_dir() {
            scan(&file, cancelled, tx);
            continue;
        }
        let name = entry.file_name();
        let bytes = name.as_encoded_bytes();
        if [b".png".as_slice(), b".jpg", b".jpeg", b".webp", b".svg"]
            .iter()
            .any(|suffix| {
                bytes
                    .get(bytes.len().saturating_sub(suffix.len())..)
                    .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
            })
            && tx.send(file.into()).is_err()
        {
            break;
        }
    }
}

impl Backgrounds {
    pub(crate) fn random(&mut self) -> Result<&[u8], cxx::Exception> {
        let files = self.collect_ready();
        if files.len() > 1 {
            crate::platform::shuffle(files)?;
        }
        Ok(self.advance())
    }

    /// Only the display thread touches the list. Return it for a single
    /// shuffle at completion using the same random engine as playlists.
    pub fn collect_ready(&mut self) -> &mut [Name] {
        let Some(worker) = &self.worker else {
            return &mut [];
        };
        loop {
            match worker.messages.try_recv() {
                Ok(file) => self.files.push(file),
                Err(mpsc::TryRecvError::Empty) => return &mut [],
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.index = 0;
                    return &mut self.files;
                }
            }
        }
    }

    pub fn advance(&mut self) -> &[u8] {
        if self.files.is_empty() {
            return &[];
        }
        self.index = self.index.wrapping_add(1);
        &self.files[self.index as usize % self.files.len()].bytes
    }
}
