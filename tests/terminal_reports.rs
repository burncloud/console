//! Validate operator report projections and forms against the same typed rows.
use burncloud_console::{client, flow, keymap, time};

#[path = "../terminal/src/forms.rs"]
pub mod forms;
#[path = "../terminal/src/reports.rs"]
pub mod reports;

mod terminal {
    pub use crate::reports;
}
