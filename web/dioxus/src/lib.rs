#![forbid(unsafe_code)]
//! Reuse the Console wire contract and time windows without linking a UI backend.
#[path = "../../core/src/lib.rs"]
pub mod client;
#[path = "../../../src/time.rs"]
pub mod time;
