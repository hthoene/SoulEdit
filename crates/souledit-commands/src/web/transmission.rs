//! A file on its way to a place of the operator.

use std::fs::File;
use std::io;
use std::sync::Arc;

use soulkit::message::Message;

use super::{Address, Bounds, Transfers, Upload, Web, WebError, bounds, web};
use crate::schematic::Running;
use crate::{Call, Failure};

/// The way to a place that the settings name.
#[derive(Debug)]
pub(crate) struct Transmission {
    to: Address,
    bounds: Bounds,
    web: Arc<dyn Web>,
    transfers: Arc<Transfers>,
    max_transfers: u32,
}

impl Transmission {
    /// To the place with a name or to the first one.
    pub fn new(
        call: &Call<'_>,
        destination: Option<&str>,
        running: &Running,
    ) -> Result<Self, Failure> {
        let web = web(call)?;
        let settings = &call.settings.web;
        let to = match destination {
            Some(name) => settings.destinations.get(name),
            None => settings.destinations.values().next(),
        };
        let to = to.ok_or_else(|| Message::new("schematic.share.no-destination"))?;
        let transfers = &call.state.transfers;
        Ok(Self {
            to: to.clone(),
            bounds: bounds(settings, call.state.folder(), running.stop()),
            web,
            transfers: Arc::clone(transfers),
            max_transfers: settings.max_transfers,
        })
    }

    /// A file to write into what is sent.
    pub fn file(&self) -> io::Result<File> {
        self.transfers.file()
    }

    /// The most bytes of the file.
    pub const fn most_bytes(&self) -> u64 {
        self.bounds.bytes
    }

    /// Sends a file and answers what the server says to it, if not too many are on their way. Waits
    /// for the server.
    pub fn send(&self, name: String, format: &'static str, file: File) -> Result<String, Message> {
        let _turn = self.transfers.begin(self.max_transfers)?;
        let what = Upload { name, format, file };
        let answer = self.web.send(&self.to, &self.bounds, what);
        answer.map_err(|error| self.told(&error))
    }

    /// What a player is told about an error.
    pub fn told(&self, error: &WebError) -> Message {
        error.told(&self.to, &self.bounds)
    }
}
