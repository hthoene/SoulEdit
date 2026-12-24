//! A file on its way from the web.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;

use soulkit::message::Message;

use super::{Address, Bounds, PERMISSION, Transfers, Turn, Web, WebError, bounds, web};
use crate::blocks::DATA;
use crate::edit::file_size;
use crate::schematic::{Opened, Running};
use crate::{Call, Failure};

/// A file on its way from the web, for a player who may load it.
pub(crate) struct Download {
    from: Address,
    bounds: Bounds,
    /// The most bytes of what is in the file once it is unpacked.
    max_unpacked: u64,
    web: Arc<dyn Web>,
    transfers: Arc<Transfers>,
    /// Whether what could run commands stays out.
    without_commands: bool,
    /// Goes on with the file until that is read.
    turn: Option<Arc<Turn>>,
    result: Option<Result<File, WebError>>,
}

impl Download {
    /// Checks that the sender may load this file and that nobody has to wait for it too long.
    pub fn new(call: &Call<'_>, from: Address, running: &Running) -> Result<Self, Failure> {
        let web = web(call)?;
        if !call.host.may(PERMISSION) {
            return Err(Message::new("web.not-allowed").into());
        }
        let settings = &call.settings.web;
        if settings.allowed_hosts.is_empty() {
            return Err(Message::new("web.off").into());
        }
        if !settings.allowed_hosts.iter().any(|host| host.covers(&from)) {
            let what = Message::new("web.other-host").arg(from.host().to_owned());
            return Err(what.into());
        }
        let transfers = &call.state.transfers;
        Ok(Self {
            from,
            bounds: bounds(settings, call.state.folder(), running.stop()),
            max_unpacked: u64::from(settings.max_unpacked_mb) << 20,
            web,
            without_commands: !call.host.may(DATA),
            turn: Some(running.turn(|| transfers.begin(settings.max_transfers))?),
            transfers: Arc::clone(transfers),
            result: None,
        })
    }

    /// What the file is called there.
    pub fn name(&self) -> &str {
        self.from.file_name()
    }

    /// Fetches the file; `false` if it does not come. Waits for the server.
    pub fn wait(&mut self, show: &mut dyn FnMut(Message)) -> bool {
        self.result.insert(self.fetch(show)).is_ok()
    }

    fn fetch(&self, show: &mut dyn FnMut(Message)) -> Result<File, WebError> {
        let mut file = self.transfers.file().map_err(WebError::Disk)?;
        let mut each = |bytes: u64| show(Message::new("web.fetching").arg(file_size(bytes)));
        self.web
            .fetch(&self.from, &self.bounds, &mut file, &mut each)?;
        file.rewind().map_err(WebError::Disk)?;
        Ok(file)
    }

    /// The file, once it was waited for.
    pub fn take(&mut self) -> Result<Opened, Message> {
        // Nobody has waited: there is no thread for it.
        let result = self.result.take().unwrap_or(Err(WebError::Unreachable));
        let file = result.map_err(|error| error.told(&self.from, &self.bounds))?;
        let turn = self.turn.take();
        Ok(Opened {
            file: Box::new(Fetched { file, _turn: turn }),
            max_unpacked: self.max_unpacked,
            without_commands: self.without_commands,
        })
    }
}

/// A file that has come and is read. Others wait until that is over: it takes memory and time.
struct Fetched {
    file: File,
    _turn: Option<Arc<Turn>>,
}

impl Read for Fetched {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.file.read(into)
    }
}

impl Seek for Fetched {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl fmt::Debug for Download {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Download").field(&self.from).finish()
    }
}
