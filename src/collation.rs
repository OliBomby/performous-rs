//! A language switch publishes both orders together. Only locale IDs and
//! strength cross threads. Each query or export owns its ICU state.

mod driver;

pub(crate) use driver::{Search, copy_collator, publish, set_strength};
