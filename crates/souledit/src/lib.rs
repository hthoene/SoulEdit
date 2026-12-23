//! The SoulEdit plugin: connects commands and engine to a Soulshale server.

#![deny(unsafe_code)]

mod common;
mod input;
mod outline;
mod players;
mod plugin;
mod runtime;
mod server;
mod world;

soulshale_plugin::export_plugin!(concurrent plugin::SoulEdit);
