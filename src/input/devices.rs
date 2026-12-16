//! Instrument queues are produced and consumed on the desktop event thread.
//! The router keeps the first events until a player claims a device. Once
//! claimed, the instrument owns its queue until the player leaves.
use super::{Claim, InputEvent, Router, Source};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::{Rc, Weak};

type Events = RefCell<VecDeque<InputEvent>>;

#[derive(Default)]
pub struct EventQueue(Rc<Events>);

pub fn queue() -> EventQueue {
    EventQueue::default()
}

impl EventQueue {
    pub fn push(&mut self, event: InputEvent) {
        self.0.borrow_mut().push_back(event);
    }

    pub(crate) fn next_event(&mut self) -> Option<InputEvent> {
        self.0.borrow_mut().pop_front()
    }

    pub fn pop(&mut self, event: &mut InputEvent) -> bool {
        let Some(next) = self.next_event() else {
            return false;
        };
        *event = next;
        true
    }
}

#[derive(Default)]
pub(super) struct Devices {
    pub(super) enabled: bool,
    sources: BTreeMap<u32, Weak<Events>>,
    // Usually empty. Only sources waiting for their first join are searched.
    pending: Vec<Claim>,
}

impl Source {
    // SourceId uses these packed fields for both device and button lookups.
    pub fn key(&self) -> u32 {
        ((self.kind as u32) << 20) | (self.device << 10) | self.channel
    }
}

impl Router {
    pub fn enable_devices(&mut self, enabled: bool) {
        self.devices.enabled = enabled;
    }

    pub(super) fn dispatch(&mut self, event: InputEvent) {
        if !self.devices.enabled {
            return;
        }
        let source = self.devices.sources.entry(event.source.key()).or_default();
        if let Some(events) = source.upgrade() {
            events.borrow_mut().push_back(event);
            return;
        }
        let mut events = queue();
        events.push(event);
        *source = Rc::downgrade(&events.0);
        self.devices.pending.push(Claim {
            source: event.source,
            device: event.device,
            events,
        });
    }

    fn pending(&self, source: u32) -> Option<usize> {
        self.devices
            .pending
            .iter()
            .position(|claim| claim.source.key() == source)
    }

    pub fn can_claim(&self, source: u32) -> bool {
        self.pending(source).is_some()
    }

    pub fn claim(&mut self, source: Source) -> Result<Claim, &'static str> {
        let index = self.pending(source.key()).ok_or("No pending device")?;
        Ok(self.devices.pending.swap_remove(index))
    }
}
