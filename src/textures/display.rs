//! The desktop owns the decoder and all OpenGL callbacks. A pending
//! texture must never cancel a request from a later desktop session.
use super::{Loader, Prefetch, Texture, placeholder, worker::Target};
#[cfg(feature = "native-tests")]
use super::{ffi::ImageTarget, upload_image};
use crate::{
    assets,
    logging::{
        ffi::{Level, System},
        record,
    },
    settings::Registry,
};
#[cfg(feature = "native-tests")]
use cxx::SharedPtr;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::{Mutex, MutexGuard};

static OWNER: Mutex<()> = Mutex::new(());
thread_local! {
    static CURRENT: RefCell<Weak<Loader>> = const { RefCell::new(Weak::new()) };
}

pub struct DisplayLoader {
    _loader: Rc<Loader>,
    // Release ownership only after the decode thread has joined.
    _owner: MutexGuard<'static, ()>,
}

pub fn display_loader() -> Result<Box<DisplayLoader>, String> {
    let owner = OWNER
        .try_lock()
        .map_err(|_| "Texture Loader initialized twice. There can be only one.")?;
    let loader = Rc::new(Loader::new().map_err(|error| error.to_string())?);
    CURRENT.set(Rc::downgrade(&loader));
    Ok(Box::new(DisplayLoader {
        _loader: loader,
        _owner: owner,
    }))
}

fn current() -> Result<Rc<Loader>, &'static str> {
    CURRENT
        .with_borrow(Weak::upgrade)
        .ok_or("Missing texture loader")
}

pub struct Ticket {
    target: Weak<Loader>,
    id: u64,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if let Some(loader) = self.target.upgrade() {
            loader.remove(self.id);
        }
    }
}

#[cfg(feature = "native-tests")]
pub fn request(
    path: &[u8],
    image: &SharedPtr<ImageTarget>,
) -> Result<Box<Ticket>, Box<dyn std::error::Error>> {
    let target = image.as_ref().ok_or("Missing texture upload")?;
    upload_image(target, &placeholder(), false, 4)?;
    Ticket::queue(path, Target::Fixture(image.downgrade())).map(Box::new)
}

impl Ticket {
    pub(crate) fn start(
        path: &[u8],
        image: &Rc<Texture>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        image.upload(&placeholder(), false, 4)?;
        Self::queue(path, Target::Display(Rc::downgrade(image)))
    }

    fn queue(path: &[u8], image: Target) -> Result<Self, Box<dyn std::error::Error>> {
        let loader = current()?;
        Ok(Self {
            target: Rc::downgrade(&loader),
            id: loader.enqueue(path, image)?,
        })
    }
}

pub fn upload_frame() -> Result<(), Box<dyn std::error::Error>> {
    if let Ok(loader) = current() {
        loader.apply()?;
    }
    Ok(())
}

/// A missing alternate skin is only a load error if the player selects it.
pub(crate) fn prefetch_skin(settings: &Registry, file: &str) -> Option<Box<Prefetch>> {
    if file.is_empty() {
        return None;
    }
    let reserve = || -> Result<_, Box<dyn std::error::Error>> {
        let theme = settings.setting("game/theme");
        let theme = theme.get();
        let path = assets::installation()?
            .lookup(theme.enum_name(), file.as_bytes())?
            .found;
        if path.bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some(current()?.prefetch(&path.bytes)?))
    };
    reserve().unwrap_or_else(|error| {
        record(
            System::IMAGE,
            Level::Debug,
            format!("Texture prefetch skipped: {error}").as_bytes(),
        );
        None
    })
}

#[test]
fn closing_the_display_invalidates_old_uploads_before_reopening() {
    assert!(current().is_err());
    let first = display_loader().unwrap();
    let old = Rc::downgrade(&first._loader);
    assert!(Rc::ptr_eq(&first._loader, &current().unwrap()));
    assert!(display_loader().is_err());
    assert!(
        std::thread::spawn(|| current().is_err() && display_loader().is_err())
            .join()
            .unwrap()
    );
    drop(first);
    let next = display_loader().unwrap();
    assert!(old.upgrade().is_none());
    assert!(Rc::ptr_eq(&next._loader, &current().unwrap()));
}
