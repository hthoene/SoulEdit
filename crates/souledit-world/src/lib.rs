//! Runs the edits of [`souledit_core`] on a Soulshale server, for any plugin: it reads and writes
//! the world within a budget per tick, computes in the background, loads chunks without waiting and
//! stays below a fixed amount of memory.
//!
//! | Part | For |
//! |---|---|
//! | [`read_tables`], [`Tagging`] | the server's blocks, biomes and kinds of entities, which patterns, masks and files need |
//! | [`Edits`], [`Config`] | takes [`Order`]s and runs them, one after another for each session |
//! | [`Order`], [`Work`], [`Start`], [`Listener`] | what to do, and who hears how it goes |
//! | [`Edits::submit_as`], [`Handle`], [`Edits::cancel_one`] | cancels one order and leaves the others of its session alone |
//! | [`Edits::rehearse`] | finds out what an edit would change, without changing it |
//! | [`Edits::activity`], [`WorldActivity`] | what runs now and what it costs |
//! | [`Edits::reserve`], [`Reservation`] | keeps edits out of chunks while somebody else works on them |
//! | [`question`], [`Teller`], [`Answer`] | work beside the ticks that needs something from one |
//! | [`Upgrader`] | what content of older versions of the game is now |
//! | [`Protection`], [`Trees`] | where a player may build, and how trees grow, as an edit asks for them |
//! | [`Generator`] | what the generator of a world makes: chunks apart from it, features, structures |
//! | [`LiveWorld`] | a world as the engine sees it, to read a few blocks on its thread |
//! | [`count_entities`], [`count_block_entities`], [`block_data`] | what else there is to know about chunks and blocks |
//!
//! A plugin makes one [`Edits`] when it is enabled and keeps it until it is disabled. The budget
//! and the memory are its own: two plugins with this crate do not know of each other, but both use
//! less while ticks are slow. Three calls come from the plugin:
//!
//! | When | Call |
//! |---|---|
//! | a world is about to be unloaded (`WorldUnload`) | [`Edits::leave_world`] |
//! | data packs were reloaded (`ResourcesReloaded`) | [`Tagging::again`], if tags matter |
//! | the plugin is disabled | [`Edits::stop`] |
//!
//! What an edit does is a [`souledit_core::op::Operation`]. Its old content goes to a
//! [`souledit_core::engine::Recorder`], for example that of a
//! [`History`](souledit_core::history::History), from which
//! [`OldContent`](souledit_core::history::OldContent) reads it again. `examples/clearing.rs` is a
//! whole plugin that empties a region, with a backup, and brings it back.
//!
//! The crate has no commands, permissions, settings and texts. What goes wrong and nobody listens
//! for is written to the log of the plugin.

#![deny(unsafe_code)]

mod runtime;
mod tables;
mod world;

pub use runtime::{
    Answer, Config, Edits, Handle, Listener, Order, Prepare, Rates, Reservation, Start, Teller,
    Work, WorldActivity, question,
};
pub use souledit_core::common::tables::Tables;
pub use tables::{Tagging, read_tables};
pub use world::{
    Archive, Arrivals, Buffers, Generator, LiveWorld, Protection, Trees, Upgrader, block_data,
    count_block_entities, count_entities,
};
