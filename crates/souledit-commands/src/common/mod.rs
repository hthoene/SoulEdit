//! Parts that other plugins could share: they import only each other and outside crates.
//!
//! Text keys are written without the plugin's name; it is added where texts are looked up.

pub mod args;
pub mod blocks;
pub mod caller;
pub mod config;
pub mod direction;
pub mod fault;
pub mod kind;
pub mod line;
pub mod message;
pub mod overrides;
pub mod page;
pub mod spec;
pub mod suggest;
#[cfg(test)]
pub mod testing;
