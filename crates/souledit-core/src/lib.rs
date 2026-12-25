//! SoulEdit's data types and edit engine. Knows neither the server nor threads nor clocks, so
//! everything here is tested without a server.

#![forbid(unsafe_code)]

pub mod clipboard;
pub mod common;
pub mod engine;
mod entity;
pub mod expr;
pub mod foreign;
pub mod format;
pub mod history;
pub mod mask;
pub mod op;
pub mod owned;
pub mod parse;
pub mod pattern;
pub mod picture;
pub mod prices;
pub mod relief;
#[cfg(any(test, feature = "testing"))]
pub mod sim;
pub mod snapshot;
pub mod trace;
pub mod transform;
pub mod upgrade;
pub mod world;
