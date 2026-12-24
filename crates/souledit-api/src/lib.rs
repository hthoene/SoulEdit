//! Edits a world with `SoulEdit`, from another plugin.
//!
//! An edit of any size is ordered with one call that returns at once. `SoulEdit` works on it between
//! the ticks, loads the chunks it needs and keeps what was there, so that it can be taken back, also
//! after a restart of the server.
//!
//! ```no_run
//! use souledit_api::sdk::{BlockPos, prelude::*};
//! use souledit_api::{EDITS, Edit, Outcome, Shape};
//!
//! struct Mine;
//!
//! impl Plugin for Mine {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         // Hears how the edits of this plugin end. Once, and works without SoulEdit as well.
//!         EDITS.listen(load)?;
//!         Ok(Self)
//!     }
//! }
//!
//! /// Fills the mine with ore again.
//! fn refill(ctx: &Ctx<'_>) -> Result<()> {
//!     let area = Shape::Cuboid {
//!         world: "minecraft:overworld".to_owned(),
//!         corners: [BlockPos { x: 0, y: 20, z: 0 }, BlockPos { x: 99, y: 60, z: 99 }],
//!     };
//!     let ore = Edit::set(area, "90%stone,9%iron_ore,diamond_ore").replacing("air");
//!     let id = ore.start(ctx, |_, outcome| {
//!         if let Outcome::Ended(done) = outcome {
//!             souledit_api::sdk::info!("{} blocks of ore, {}", done.changed, done.end.word());
//!         }
//!         Ok(())
//!     })?;
//!     // Later, if need be: souledit_api::undo(ctx, id, |_, _| Ok(()))?;
//! #   let _ = id;
//!     Ok(())
//! }
//! # fn main() {}
//! ```
//!
//! | | |
//! |---|---|
//! | [`Edit`], [`undo`], [`redo`] | orders: they return at once, and [`EDITS`] hears the end |
//! | [`GET`], [`CANCEL`] | how far an order is, and ending it early |
//! | [`CHECK`] | whether a pattern or mask can be read, before it is needed |
//! | [`selection`], [`select`] | what a player has selected |
//! | [`SOULEDIT`] | calls the functions, and says whether `SoulEdit` is there |
//!
//! **When a call goes wrong,** the [`Fault`] says how: [`Missing`](Fault::Missing) without `SoulEdit`,
//! [`Refused`](Fault::Refused) with the reason if the matter does not allow it, and
//! [`Failed`](Fault::Failed) for a mistake in the call. Nothing has changed in any of these cases.
//!
//! **A WASM plugin** needs the consent of the operator: `/wasm grant <plugin> plugins.call.souledit`.
//!
//! The crate has no logic: `SoulEdit` uses the same descriptions. `docs/api.md` in its repository is
//! made from them, for authors who use another language.

#![forbid(unsafe_code)]

mod edit;
mod selection;

use soulkit_api::Api;

pub use edit::{
    Again, CANCEL, CHECK, DONE, Done, EDITS, Edit, End, GET, Kind, Progress, REDO, START, State,
    Step, Text, TextKind, UNDO, Which, Whose, redo, undo,
};
pub use selection::{select, selection};
pub use soulkit_api::{Fault, Outcome, Reason, Refused, Shape, Taken, orders::new_id, sdk};

/// The version of the interface, not that of the plugin.
pub const VERSION: (u32, u32) = (1, 0);

/// The functions of `SoulEdit`.
pub static SOULEDIT: Api = Api::new("souledit", VERSION);

#[cfg(test)]
mod tests {
    use soulkit::testing::Reference;
    use soulkit_api::testing::Interface as _;

    use super::*;

    const ABOUT: &str = "\
What other plugins can do with SoulEdit, for authors in any language. Plugins in Rust use the crate \
`souledit-api`, whose documentation has an example; `examples/arena` is a whole plugin.

Version 1.0. A plugin calls the functions of the interface `souledit` as Soulshale's guide for calls \
between plugins describes it.

- **An edit is an order.** The call returns at once, and the event `souledit:done` tells the end. The \
  plugin makes up the id, a random UUID, before the call; the same id again does nothing and answers \
  what is known. Ids are remembered for an hour, but not over a restart.
- **Orders for the same chunks keep their order,** so nobody has to wait for one before giving the \
  next. Up to eight edits without a history run side by side.
- **A refusal** is an answer with the fields `refused` (a word), `text` (one sentence for a log) and \
  sometimes more. Nothing has changed then. `not-loaded`: the world is not loaded. `offline`: the \
  player is not in the game. `limit`: the plugin has as many open orders as `limit` says. \
  `unreadable`: `field` names the text that cannot be read, `at` the number of characters before the \
  mistake and `length` how many are wrong. `not-found`: there is no order with this id. `off`: the \
  operator does not want it. `stopping`: SoulEdit starts or stops.
- **Unknown fields and wrong values** are mistakes in the calling plugin: the call fails, and its text \
  names the field.
- **A WASM plugin** needs the consent of the operator for the restricted functions: \
  `/wasm grant <plugin> plugins.call.souledit`.";

    #[test]
    fn the_reference_is_up_to_date() {
        let mut page = Reference::plain("The interface of SoulEdit", ABOUT);
        page.section("Functions", "");
        page.function(&START);
        page.function(&GET);
        page.function(&CANCEL);
        page.function(&UNDO);
        page.function(&REDO);
        page.function(&CHECK);
        page.section("Events", "");
        page.event(&DONE);
        page.section("The selection of a player", selection::ABOUT);
        page.check(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api.md"));
    }
}
