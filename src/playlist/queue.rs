use super::{
    Effect, List, NavButton, NavMenu,
    ffi::{self, Chart, Entry, Snapshot},
};
use cxx::SharedPtr;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

/// The selection belongs to the desktop, independent of later queue edits.
/// Keep the original chart for score entry until the next round is graded.
pub struct NowPlaying {
    stage: SharedPtr<Chart>,
    scores: SharedPtr<Chart>,
}

pub fn now_playing() -> Box<NowPlaying> {
    Box::new(NowPlaying {
        stage: SharedPtr::null(),
        scores: SharedPtr::null(),
    })
}

impl NowPlaying {
    pub fn select_song(&mut self, song: SharedPtr<Chart>) {
        self.stage = song;
    }

    pub fn begin_entry(&mut self) {
        self.scores = self.stage.clone();
    }

    pub fn stage_song(&self) -> &SharedPtr<Chart> {
        &self.stage
    }

    pub(crate) fn score_parts(&self) -> Result<&crate::charts::ffi::VocalParts, &'static str> {
        self.score_song()
            .as_ref()
            .map(|song| &song.vocals)
            .ok_or("Missing song for player selection")
    }

    pub fn score_song(&self) -> &SharedPtr<Chart> {
        &self.scores
    }
}

pub struct Queue {
    state: Mutex<State>,
    edited: AtomicBool,
}

struct State {
    songs: Vec<Entry>,
    current: SharedPtr<Chart>,
    frame: SharedPtr<Snapshot>,
}

pub fn new_queue() -> Box<Queue> {
    Box::new(Queue {
        state: Mutex::new(State {
            songs: Vec::new(),
            current: SharedPtr::null(),
            frame: SharedPtr::null(),
        }),
        edited: AtomicBool::new(false),
    })
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn size(&self) -> usize {
        self.lock().songs.len()
    }

    pub fn empty(&self) -> bool {
        self.size() == 0
    }

    /// The normal draw path increments one reference count. Copy the
    /// chart handles only for the first reader after an edit.
    pub fn snapshot(&self) -> SharedPtr<Snapshot> {
        let mut state = self.lock();
        if state.frame.is_null() {
            state.frame = SharedPtr::new(Snapshot {
                items: state.songs.clone(),
            });
        }
        state.frame.clone()
    }

    pub fn notify_edit(&self) {
        self.edited.store(true, Ordering::Release);
    }

    pub fn take_edit(&self) -> bool {
        self.edited.swap(false, Ordering::AcqRel)
    }

    pub fn dispatch(&self, list: &mut List, button: NavButton, axis: NavMenu) -> ffi::Selection {
        self.lock().dispatch(list, button, axis)
    }

    pub fn push(&self, song: SharedPtr<Chart>) {
        let mut state = self.lock();
        let songs = state.edit();
        if !song.is_null() {
            songs.push(Entry { song });
        }
    }

    pub fn take(&self, index: usize) -> SharedPtr<Chart> {
        self.lock().take(index)
    }

    pub fn remove(&self, index: usize) -> bool {
        self.lock().remove(index)
    }

    pub fn swap(&self, from: usize, to: usize) {
        self.lock().swap(from, to);
    }

    pub fn move_song(&self, from: usize, to: usize) {
        let mut state = self.lock();
        if let Some(range) = state.edit().get_mut(from.min(to)..=from.max(to)) {
            if from < to {
                range.rotate_left(1);
            } else if from > to {
                range.rotate_right(1);
            }
        }
    }

    pub fn clear(&self) {
        self.lock().edit().clear();
    }

    pub fn shuffle(&self) -> Result<(), cxx::Exception> {
        let mut state = self.lock();
        crate::platform::shuffle(&mut state.songs)?;
        state.frame = SharedPtr::null();
        Ok(())
    }
}

impl State {
    /// Resolve a popup against the current queue under the same lock as
    /// its edit. The popup can still name an entry that has disappeared.
    fn dispatch(&mut self, list: &mut List, button: NavButton, axis: NavMenu) -> ffi::Selection {
        use ffi::Update;
        let command = list.navigate(button, axis, self.songs.len());
        let index = command.index as usize;
        let mut song = SharedPtr::null();
        let mut changed = false;
        let update = match command.effect {
            Effect::Idle => Update::Idle,
            Effect::Pause => Update::Pause,
            Effect::Show => Update::Show,
            Effect::PlayNext => Update::PlayNext,
            Effect::Shuffle => Update::Shuffle,
            Effect::Browse => Update::Browse,
            Effect::Play => {
                song = self.take(index);
                changed = !song.is_null();
                if changed { Update::Play } else { Update::Idle }
            }
            Effect::Swap => {
                self.swap(index, command.other as usize);
                changed = true;
                Update::Rebuild
            }
            Effect::Remove => {
                changed = self.remove(index);
                if self.songs.is_empty() {
                    Update::Browse
                } else {
                    Update::Rebuild
                }
            }
            Effect::Clear => {
                self.edit().clear();
                changed = true;
                Update::Browse
            }
        };
        ffi::Selection {
            update,
            changed,
            song,
        }
    }

    fn edit(&mut self) -> &mut Vec<Entry> {
        self.frame = SharedPtr::null();
        &mut self.songs
    }

    fn take(&mut self, index: usize) -> SharedPtr<Chart> {
        if index >= self.songs.len() {
            return SharedPtr::null();
        }
        self.current = self.edit().remove(index).song;
        self.current.clone()
    }

    fn remove(&mut self, index: usize) -> bool {
        if index >= self.songs.len() {
            return false;
        }
        self.edit().remove(index);
        true
    }

    fn swap(&mut self, from: usize, to: usize) {
        let songs = self.edit();
        if from.max(to) < songs.len() {
            songs.swap(from, to);
        }
    }
}
