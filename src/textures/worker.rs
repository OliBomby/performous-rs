//! The decoder owns one native raster at a time. Delivery and OpenGL
//! callbacks remain on the desktop thread.
use super::{Jobs, Prefetch, Texture, artwork};
#[cfg(feature = "native-tests")]
use super::{ffi::ImageTarget, upload_image};
#[cfg(feature = "native-tests")]
use cxx::{SharedPtr, WeakPtr};
use std::collections::BTreeMap;
use std::io;
use std::rc::Weak;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

#[derive(Debug, Default)]
pub struct Load {
    pub ticket: u64,
    pub path: Vec<u8>,
}

pub struct Worker {
    jobs: Arc<Jobs>,
    thread: Option<JoinHandle<()>>,
}

pub fn worker() -> io::Result<Box<Worker>> {
    let jobs = Arc::new(Jobs::default());
    let queue = Arc::clone(&jobs);
    let thread = thread::Builder::new()
        .name("texture loader".into())
        .spawn(move || {
            loop {
                let request = queue.wait();
                if request.ticket == 0 {
                    break;
                }
                let mut frame = artwork::load(&request.path);
                frame.ticket = request.ticket;
                queue.finish(frame);
            }
        })?;
    Ok(Box::new(Worker {
        jobs,
        thread: Some(thread),
    }))
}

impl Worker {
    pub fn jobs(&self) -> &Jobs {
        &self.jobs
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Worker {
    pub fn prefetch(&self, path: &[u8]) -> Result<Box<super::Prefetch>, &'static str> {
        self.jobs.prefetch(path)
    }
}

/// The decoder only sees Jobs. Join it before dropping the desktop targets.
pub struct Loader {
    worker: Box<Worker>,
    targets: Mutex<Targets>,
}

type Targets = BTreeMap<u64, Target>;

pub(super) enum Target {
    Display(Weak<Texture>),
    #[cfg(feature = "native-tests")]
    Fixture(WeakPtr<ImageTarget>),
}

impl Target {
    fn upload(self, frame: &super::ffi::Raster) -> Result<(), Box<dyn std::error::Error>> {
        match self {
            Self::Display(target) => {
                if let Some(image) = target.upgrade() {
                    image.upload(frame, false, 4)?;
                }
            }
            #[cfg(feature = "native-tests")]
            Self::Fixture(target) => {
                if let Some(image) = target.upgrade().as_ref() {
                    upload_image(image, frame, false, 4)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(feature = "native-tests")]
pub fn loader() -> io::Result<Box<Loader>> {
    Ok(Box::new(Loader::new()?))
}

impl Loader {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            worker: worker()?,
            targets: Mutex::default(),
        })
    }

    fn targets(&self) -> MutexGuard<'_, Targets> {
        self.targets.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn prefetch(&self, path: &[u8]) -> Result<Box<Prefetch>, &'static str> {
        self.worker.prefetch(path)
    }

    #[cfg(feature = "native-tests")]
    pub fn push(&self, path: &[u8], image: &SharedPtr<ImageTarget>) -> Result<u64, &'static str> {
        if image.is_null() {
            return Err("Missing texture upload");
        }
        self.enqueue(path, Target::Fixture(image.downgrade()))
    }

    pub(super) fn enqueue(&self, path: &[u8], image: Target) -> Result<u64, &'static str> {
        let mut targets = self.targets();
        let ticket = self.worker.jobs.enqueue(path)?;
        targets.insert(ticket, image);
        Ok(ticket)
    }

    pub fn remove(&self, ticket: u64) {
        // Applied images have already left both queues. Dropping a
        // screen full of them need not contend with the decoder.
        if self.targets().remove(&ticket).is_some() {
            self.worker.jobs.cancel(ticket);
        }
    }
    // Drain the whole batch, returning only the first recoverable GL error.
    // The decoder and target locks are both released before entering the driver.
    // A cancelled ticket can disappear even after drain_ready drained its frame.
    pub fn apply(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut result = Ok(());
        for frame in self.worker.jobs.drain_ready() {
            let target = self.targets().remove(&frame.ticket);
            let Some(target) = target else { continue };
            result = result.and(target.upload(&frame));
        }
        result
    }
}
