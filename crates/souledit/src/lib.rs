//! The SoulEdit plugin: connects commands and engine to a Soulshale server.

#![deny(unsafe_code)]

mod exchange;
mod input;
mod items;
mod outline;
mod players;
mod plugin;
mod reload;
mod runtime;
mod server;
mod tables;
mod world;

soulkit_server::sdk::export_plugin!(concurrent plugin::SoulEdit);
