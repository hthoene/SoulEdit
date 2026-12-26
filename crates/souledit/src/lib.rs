//! The SoulEdit plugin: connects commands and engine to a Soulshale server.

#![deny(unsafe_code)]

mod builders;
mod chunks;
mod cui;
mod exchange;
mod facts;
mod foreign;
mod input;
mod items;
mod mobs;
mod names;
mod outline;
mod players;
mod plugin;
mod preview;
mod purse;
mod reload;
mod renewed;
mod server;

soulkit_server::sdk::export_plugin!(concurrent plugin::SoulEdit);
