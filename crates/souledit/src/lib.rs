//! The SoulEdit plugin: connects commands and engine to a Soulshale server.

#![deny(unsafe_code)]

mod common;
mod input;
mod plugin;
mod runtime;
mod world;

soulshale_plugin::export_plugin!(concurrent plugin::SoulEdit);
