//! The images in the plugin's folder, and the `<image>` of a brush.

use std::fs::File;

use souledit_core::clipboard::Filter;
use souledit_core::common::state::Fact;
use souledit_core::picture::{PictureError, PixelRows};
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use super::loading::Wanted;
use crate::clipboard::held;
use crate::schematic::{SchematicName, failed};
use crate::web::{Incoming, OrWeb, Origin};
use crate::{Call, Failure, SoulEdit};

/// What stands for the heights of the clipboard.
const CLIPBOARD: &str = "#clipboard";

/// The name of an image.
#[derive(Clone, Copy, Debug)]
pub struct ImageName;

/// The name of an image, or the clipboard.
#[derive(Clone, Copy, Debug)]
pub struct Image;

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFrom {
    /// The heights of what was copied.
    Clipboard,
    /// A file.
    File(Origin),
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

/// Begins to read an image that may have so many pixels along each side. Touches files.
pub fn open(from: Incoming, most: u32) -> Result<PixelRows, Message> {
    let file = match from {
        Incoming::Here(shelf, name) => {
            let file = File::open(shelf.image(&name)?).map_err(|error| failed(&error))?;
            Box::new(file)
        }
        // The size and the memory of an image are bounded whatever is in it.
        Incoming::Web(mut download) => download.take()?.file,
    };
    PixelRows::open(Box::new(file), most).map_err(|error| wrong(&error, most))
}

/// What is wrong with an image that may have so many pixels along each side.
pub fn wrong(error: &PictureError, most: u32) -> Message {
    match error {
        PictureError::Damaged(why) => Message::new("brush.image.damaged").arg(why.clone()),
        PictureError::TooLarge([width, height]) => Message::new("brush.image.too-large")
            .arg(*width)
            .arg(*height)
            .arg(most),
        PictureError::MemoryFull => Message::new("brush.image.memory-full"),
    }
}

impl Kind<SoulEdit> for ImageName {
    type Value = SchematicName;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<SchematicName, Fault> {
        SchematicName::parse(text).map_err(|what| Fault::all(text, what))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        if let Some(images) = &caller.own().images {
            for name in images.beginning_with(offers.typed, false) {
                offers.add(&name);
            }
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.image.name")
    }
}

impl Kind<SoulEdit> for Image {
    type Value = ImageFrom;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<ImageFrom, Fault> {
        if text.eq_ignore_ascii_case(CLIPBOARD) {
            return Ok(ImageFrom::Clipboard);
        }
        OrWeb(ImageName).parse(text, caller).map(ImageFrom::File)
    }

    /// A number is rather the argument behind it.
    fn fits(&self, text: &str, _: &dyn Caller<SoulEdit>) -> bool {
        text.parse::<f64>().is_err()
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add(CLIPBOARD);
        ImageName.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("brush.image.kind")
    }
}
