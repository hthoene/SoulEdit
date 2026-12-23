//! The SoulEdit plugin: connects commands and engine to a Soulshale server.

#![forbid(unsafe_code)]

mod common;
mod input;
mod players;
mod plugin;
mod server;

soulshale_plugin::export_plugin!(concurrent plugin::SoulEdit);
