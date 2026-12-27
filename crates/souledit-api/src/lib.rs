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
//! | [`clipboard`] | loading, saving, copying and filling clipboards, and handing them to players |
//! | [`extension`] | adding patterns, masks and brushes of your own |
//! | [`CHECK`] | whether a pattern or mask can be read, before it is needed |
//! | [`SELECTION_GET`], [`SELECTION_SET`], [`SELECTION_CHANGED`] | what a player has selected, of every kind, and when that changes |
//! | [`selection()`], [`select`] | the same for boxes and polygons, also with a `SoulEdit` that has only version 1.0 |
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

pub mod clipboard;
mod edit;
pub mod extension;
mod selection;

use soulkit_api::Api;

pub use edit::{
    Again, Axis, CANCEL, CHECK, DONE, Done, EDITS, Edit, End, GET, Kind, Progress, REDO, START,
    State, Step, Text, TextKind, UNDO, Which, Whose, redo, undo,
};
pub use selection::{
    InWorld, MOST_CORNERS, MOST_POINTS, SELECTION_CHANGED, SELECTION_GET, SELECTION_SET, Select,
    Selected, Selection, SelectionChanged, SelectionKind, select, selection,
};
pub use soulkit_api::section::{self, Section};
pub use soulkit_api::{Bytes, Fault, Outcome, Reason, Refused, Shape, Taken, orders::new_id, sdk};

/// The version of the interface, not that of the plugin.
pub const VERSION: (u32, u32) = (1, 1);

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

Version 1.1. A plugin calls the functions of the interface `souledit` as Soulshale's guide for calls \
between plugins describes it.

- **An edit is an order.** The call returns at once, and the event `souledit:done` tells the end. The \
  plugin makes up the id, a random UUID, before the call; the same id again does nothing and answers \
  what is known. Ids are remembered for an hour, but not over a restart.
- **Orders for the same chunks keep their order,** so nobody has to wait for one before giving the \
  next. Up to eight edits without a history run side by side.
- **A refusal** is an answer with the fields `refused` (a word), `text` (one sentence for a log) and \
  sometimes more. Nothing has changed then. `not-loaded`: the world is not loaded. `offline`: the \
  player is not in the game. `busy`: their session is still being loaded, so ask again in a moment. \
  `limit`: something is more than allowed, such as the open orders of the \
  plugin, with the most in `limit` if it is a number of the settings. \
  `unreadable`: `field` names the text that cannot be read, `at` the number of characters before the \
  mistake and `length` how many are wrong; for `file` only the text says what is wrong. `not-found`: \
  there is no such order or clipboard, as `what` says. `closed`: nothing more goes into this clipboard. `off`: the \
  operator does not want it. `stopping`: SoulEdit starts or stops.
- **Unknown fields and wrong values** are mistakes in the calling plugin: the call fails, and its text \
  names the field.
- **A WASM plugin** needs the consent of the operator for the restricted functions: \
  `/wasm grant <plugin> plugins.call.souledit`.";

    const ABOUT_CLIPBOARDS: &str = "\
A clipboard has a name and belongs to the plugin that has made it, at most 256 for each. It is there \
from the end of the order that loads or copies it, or from `clipboard.make` on; one with the same name \
gives way. It goes when nobody has used it for as long as `api.clipboard-minutes` says, or when its \
plugin goes. An order that has begun with it goes on in any case.

- **Places** in a clipboard count from its lowest corner, as it would be pasted. However a player has \
  turned a clipboard, by quarters or by any other angle, a plugin sees the result.
- **A player can hold several clipboards.** `clipboard.take` takes the first one and says how many there \
  are; `clipboard.give` puts one in the place of all.
- **Sections** are 16 x 16 x 16 blocks. The numbers of block states are those of the server and hold \
  until it stops.";

    const ABOUT_EXTENSIONS: &str = "\
A plugin can add patterns, masks and brushes of its own. Players and plugins use the patterns and masks \
wherever those of SoulEdit stand, as `#name[argument][…]`, or as `#my-plugin:name` if somebody else has \
the name already. Players bind the brushes with `/brush name <pattern> [radius] <arguments>` or \
`/brush my-plugin:name …`. For this the plugin offers the functions below itself, open ones, as the interface `<its id>:souledit`, version \
1.0. SoulEdit finds it, whichever of the two starts first, and calls them.

- **Patterns and masks: section by section, in the background, in any order, several at once.** So an answer may depend on \
  nothing but the request: no world, no counter, no clock.
- **Errors end the edit** with their text, and so do answers that cannot be right. What was changed \
  until then can be taken back.
- **A plugin that is busy** is asked again with the next ticks. After 5 seconds without an answer the \
  edit ends.
- **A plugin that is switched off or loaded anew** ends the edits that use it; the next ones find the \
  new one.
- **A brush** is asked once for each click, in the background, and answers one edit or nothing. It is \
  carried out for the player like that of a brush of SoulEdit: with the masks and the transform of the \
  brush, limits, protection, payment and `//undo`. With `/visualize` the question comes before the \
  click, each time the player looks at another block, so an answer changes nothing by itself. In Java \
  an offer runs its functions on the main thread unless it says otherwise; `brush.use` had better not.
- **Blocks that the settings of SoulEdit forbid** stay as they are, and so do contents of chests and \
  biomes.
- **A WASM plugin** that has the right to call SoulEdit is called by SoulEdit's own WASM build only with \
  consent in return: `/wasm grant souledit plugins.call.<plugin>`.";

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
        page.section("Clipboards", ABOUT_CLIPBOARDS);
        page.function(&clipboard::LOAD);
        page.function(&clipboard::SAVE);
        page.function(&clipboard::COPY);
        page.function(&clipboard::MAKE);
        page.function(&clipboard::PUT);
        page.function(&clipboard::READ);
        page.function(&clipboard::GIVE);
        page.function(&clipboard::TAKE);
        page.function(&clipboard::LIST);
        page.function(&clipboard::DROP);
        page.section("Patterns, masks and brushes of your own", ABOUT_EXTENSIONS);
        page.function(&soulkit_api::extension::describe::<extension::Adds>());
        page.function(&extension::CHECK);
        page.function(&extension::FILL);
        page.function(&extension::MATCH);
        page.function(&extension::USE);
        page.section("Events", "");
        page.event(&DONE);
        page.section("The selection of a player", selection::ABOUT);
        page.function(&SELECTION_GET);
        page.function(&SELECTION_SET);
        page.event(&SELECTION_CHANGED);
        page.check(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api.md"));
    }
}
