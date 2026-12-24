//! Arguments that name a file here or in the web.

use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use super::Address;
use super::download::Download;
use crate::schematic::{Running, SchematicName, Shelf};
use crate::{Call, Failure, SoulEdit};

/// Where a file comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A folder of the plugin.
    Here(SchematicName),
    /// The web.
    Web(Address),
}

impl Origin {
    /// Reads the name of a file or an address.
    pub fn parse(text: &str) -> Result<Self, Message> {
        if Address::is_meant(text) {
            Address::parse(text).map(Self::Web)
        } else {
            SchematicName::parse(text).map(Self::Here)
        }
    }

    /// As it can be typed.
    pub fn text(&self) -> String {
        match self {
            Self::Here(name) => name.text(),
            Self::Web(address) => address.to_string(),
        }
    }
}

/// What this kind takes as the name of a file, or a web address.
#[derive(Clone, Copy, Debug)]
pub struct OrWeb<K>(pub K);

impl<K: Kind<SoulEdit, Value = SchematicName>> Kind<SoulEdit> for OrWeb<K> {
    type Value = Origin;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Origin, Fault> {
        if Address::is_meant(text) {
            let address = Address::parse(text).map_err(|what| Fault::all(text, what))?;
            return Ok(Origin::Web(address));
        }
        self.0.parse(text, caller).map(Origin::Here)
    }

    /// A mistake in an address is told as one, instead of taking it for another argument.
    fn fits(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> bool {
        Address::is_meant(text) || self.0.fits(text, caller)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        self.0.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("web.kind").arg(self.0.explain())
    }
}

/// A file that a task is to read: one that is here, or one that comes first.
#[derive(Debug)]
pub(crate) enum Incoming {
    /// Where to find it.
    Here(Shelf, SchematicName),
    /// Its task has to wait for it.
    Web(Box<Download>),
}

impl Incoming {
    /// The file that somebody names, if they may have it.
    pub fn new(
        call: &Call<'_>,
        from: Origin,
        shelf: Shelf,
        running: &Running,
    ) -> Result<Self, Failure> {
        Ok(match from {
            Origin::Here(name) => Self::Here(shelf, name),
            Origin::Web(address) => Self::Web(Box::new(Download::new(call, address, running)?)),
        })
    }

    /// Whether [`wait`](Self::wait) has something to do.
    pub const fn is_away(&self) -> bool {
        matches!(self, Self::Web(_))
    }

    /// Fetches it if it is not here; `false` if it does not come. Waits for others.
    pub fn wait(&mut self, show: &mut dyn FnMut(Message)) -> bool {
        match self {
            Self::Here(..) => true,
            Self::Web(download) => download.wait(show),
        }
    }
}
