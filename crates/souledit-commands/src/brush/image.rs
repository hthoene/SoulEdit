//! The `<image>` of a brush.

use souledit_core::clipboard::Filter;
use souledit_core::common::state::Fact;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use super::loading::Wanted;
use crate::clipboard::held;
use crate::schematic::SchematicName;
use crate::{Call, Failure, SoulEdit};

/// What stands for the heights of the clipboard.
const CLIPBOARD: &str = "#clipboard";

/// The name of an image, or the clipboard.
#[derive(Clone, Copy, Debug)]
pub struct Image;

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFrom {
    /// The heights of what was copied.
    Clipboard,
    /// A file.
    File(SchematicName),
}

impl ImageFrom {
    /// What has to be read for it.
    pub fn wanted(self, call: &Call<'_>) -> Result<Wanted, Failure> {
        let held = match self {
            Self::File(name) => return Ok(Wanted::Image(name)),
            Self::Clipboard => held(call)?,
        };
        let states = &call.context()?.states;
        let filter = Filter {
            skipped: states.with_fact(Fact::Air).clone(),
            ..Filter::default()
        };
        Ok(Wanted::Heights(held.tile(states, filter)))
    }
}

impl Kind<SoulEdit> for Image {
    type Value = ImageFrom;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<ImageFrom, Fault> {
        if text.eq_ignore_ascii_case(CLIPBOARD) {
            return Ok(ImageFrom::Clipboard);
        }
        if text.contains("://") {
            return Err(Fault::all(text, Message::new("brush.image.no-address")));
        }
        let name = SchematicName::parse(text).map_err(|what| Fault::all(text, what))?;
        Ok(ImageFrom::File(name))
    }

    /// A number is rather the argument behind it.
    fn fits(&self, text: &str, _: &dyn Caller<SoulEdit>) -> bool {
        text.parse::<f64>().is_err()
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add(CLIPBOARD);
        if let Some(images) = &caller.own().images {
            for name in images.beginning_with(offers.typed, false) {
                offers.add(&name);
            }
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.image.kind")
    }
}
