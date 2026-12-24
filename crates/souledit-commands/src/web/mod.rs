//! Files from the web and to it. Off until an operator names servers in `[web]`, and only in the
//! native build: the crate `souledit-web` implements [`Web`], the WASM build has none.
//!
//! Whatever takes a file by its name takes an address too once its argument is `OrWeb` and its
//! task begins with an `Incoming`. A pattern does with `full_copy::Fetching`. All rules are here and
//! in `souledit-web`, none in the commands:
//!
//! 1. The player has [`PERMISSION`], the address is one of `web.allowed-hosts`, and not too many
//!    are at it already (`Download::new`).
//! 2. The name of the server leads to public addresses only, and the connection goes to one of those
//!    that were looked at. Its certificate is right. The same for each redirect, which stays on
//!    the server.
//! 3. Size and time have bounds, and `//cancel` ends it at once.
//! 4. The file has no name on the disk any more when the first byte comes.
//! 5. It is read as one a player has put on the server, with a lower bound for what is unpacked. If
//!    the player lacks `souledit.nbt`, all that could run commands stays out (`Opened` says so).
//! 6. Others can come once it is read, so that its memory counts.

mod address;
mod download;
mod origin;
mod stop;
#[cfg(test)]
mod tests;
mod transmission;

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;
use std::{fmt, io};

use soulkit::message::{Message, Tone};

pub use souledit_core::common::harmless;

pub use address::{Address, AddressRule, AllowedHost, HostRule, is_public};
pub(crate) use origin::{Incoming, OrWeb, Origin};
pub use stop::Stop;
pub(crate) use transmission::Transmission;

use crate::schematic::failed;
use crate::{Call, settings};

/// The permission to load files from web addresses.
pub const PERMISSION: &str = "souledit.web";

/// Who talks to servers in the web. It waits for them, so it needs a thread of its own.
pub trait Web: fmt::Debug + Send + Sync {
    /// Fetches a file. `each` gets to know how many bytes are there.
    fn fetch(
        &self,
        from: &Address,
        bounds: &Bounds,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), WebError>;

    /// Sends a file, from its beginning, and answers what the server says to it.
    fn send(&self, to: &Address, bounds: &Bounds, what: Upload) -> Result<String, WebError>;
}

/// How far a transfer may go.
#[derive(Clone, Debug)]
pub struct Bounds {
    /// The most bytes of the file.
    pub bytes: u64,
    /// The time for everything, redirects included.
    pub time: Duration,
    /// A file with certificates to trust besides those of the system.
    pub certificates: Option<PathBuf>,
    /// Ends it from outside.
    pub stop: Arc<Stop>,
}

/// A file to send.
#[derive(Debug)]
pub struct Upload {
    /// Its name, with extension.
    pub name: String,
    /// The name of its format.
    pub format: &'static str,
    /// What is in it.
    pub file: File,
}

/// Why a transfer came to nothing. What only the operator may know stands in the log instead.
#[derive(Debug)]
pub enum WebError {
    /// It was ended from outside.
    Stopped,
    /// There is no such server, none that may be asked, or no connection to it.
    Unreachable,
    /// The server does not prove who it is.
    Certificate,
    /// It names another place that is not to be asked, or one after the other.
    Redirect,
    /// It answers with this number instead of a file.
    Status(u16),
    /// The file has more bytes than allowed.
    TooLarge,
    /// It takes too long.
    TimedOut,
    /// The answer ends too early or is none.
    Cut,
    /// The file cannot be written or read here.
    Disk(io::Error),
}

impl WebError {
    /// What a player is told.
    pub(crate) fn told(&self, server: &Address, bounds: &Bounds) -> Message {
        let about = |key: &'static str| Message::new(key).arg(server.host().to_owned());
        let what = match self {
            Self::Stopped => Message::new("schematic.cancelled"),
            Self::Unreachable => about("web.unreachable"),
            Self::Certificate => about("web.certificate"),
            Self::Redirect => about("web.redirect"),
            Self::Status(number) => about("web.status").arg(u32::from(*number)),
            Self::TooLarge => Message::new("web.too-large").arg(bounds.bytes >> 20),
            Self::TimedOut => about("web.timed-out").arg(bounds.time.as_secs()),
            Self::Cut => about("web.cut"),
            Self::Disk(error) => return failed(error),
        };
        what.tone(Tone::Error)
    }
}

/// The transfers of all players.
#[derive(Debug)]
pub struct Transfers {
    /// Where files lie meanwhile.
    folder: PathBuf,
    running: AtomicU32,
    /// Makes the names of the files.
    next: AtomicU64,
}

/// One transfer runs as long as this exists.
#[derive(Debug)]
pub(crate) struct Turn(Arc<Transfers>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Relaxed);
    }
}

impl Transfers {
    /// None yet. Deletes what a crash has left in the folder. Touches files.
    pub fn new(folder: PathBuf) -> Self {
        for left in fs::read_dir(&folder).into_iter().flatten().flatten() {
            // One that stays does no harm: nobody reads it.
            let _ = fs::remove_file(left.path());
        }
        Self {
            folder,
            running: AtomicU32::new(0),
            next: AtomicU64::new(0),
        }
    }

    fn begin(self: &Arc<Self>, most: u32) -> Result<Turn, Message> {
        let turn = Turn(Arc::clone(self));
        if self.running.fetch_add(1, Relaxed) >= most {
            // Dropping the turn takes it back.
            return Err(Message::new("web.busy"));
        }
        Ok(turn)
    }

    /// A file without a name, which is gone as soon as nobody uses it, whatever happens.
    pub(crate) fn file(&self) -> io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        let name = format!("{}.part", self.next.fetch_add(1, Relaxed));
        let path = self.folder.join(name);
        let mut options = OpenOptions::new();
        let file = options
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        fs::remove_file(path)?;
        Ok(file)
    }
}

/// Who talks to the web, unless this build cannot.
fn web(call: &Call<'_>) -> Result<Arc<dyn Web>, Message> {
    let web = call.host.web();
    web.ok_or_else(|| Message::new("web.native-only"))
}

/// The bounds that the settings name. The file with certificates counts from the folder of the
/// plugin.
fn bounds(settings: &settings::Web, home: &Path, stop: Arc<Stop>) -> Bounds {
    let certificates = Some(&settings.certificates).filter(|path| !path.is_empty());
    Bounds {
        bytes: u64::from(settings.max_file_mb) << 20,
        time: Duration::from_secs(settings.timeout_seconds.into()),
        certificates: certificates.map(|path| home.join(path)),
        stop,
    }
}
