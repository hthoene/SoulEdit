//! From a clipboard to a file.

use std::fmt;
use std::io::Write;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::GzEncoder;

use super::view::View;
use super::{Format, FormatError, Writes};
use crate::clipboard::HeldClipboard;
use crate::common::biome::BiomeTable;
use crate::common::nbt::StreamWriter;
use crate::common::state::StateTable;

/// Where the content of a file goes.
pub type Out = StreamWriter<GzEncoder<Box<dyn Write + Send>>>;

/// What to save.
pub struct SaveOrder {
    /// The new file. Many small parts are written, but none smaller than a few KiB.
    pub file: Box<dyn Write + Send>,
    /// Its format.
    pub format: &'static Format,
    /// The blocks. They are saved as they are turned now.
    pub held: HeldClipboard,
    /// The block states of this server.
    pub states: Arc<StateTable>,
    /// Its biomes.
    pub biomes: Arc<BiomeTable>,
    /// Now, in milliseconds since 1970.
    pub time_ms: i64,
}

/// A clipboard on its way to a file.
pub struct Saving {
    view: View,
    format: &'static Format,
    /// `None` until all blocks are counted.
    writes: Option<Box<dyn Writes>>,
    /// `None` once it is over.
    out: Option<Out>,
}

impl Saving {
    /// Begins to save a clipboard.
    pub fn new(order: SaveOrder) -> Result<Self, FormatError> {
        let view = View::new(order.held, order.states, order.biomes, order.time_ms)?;
        let writer = order.format.write.as_ref();
        let root = writer.map_or("", |writer| writer.root);
        let packed = GzEncoder::new(order.file, Compression::fast());
        Ok(Self {
            view,
            format: order.format,
            writes: None,
            out: Some(StreamWriter::open(packed, root)?),
        })
    }

    /// Goes on for a millisecond or less. Answers the file once all is written; it is still to be
    /// closed. After that, and after an error, there is nothing more to do.
    pub fn step(&mut self) -> Result<Option<Box<dyn Write + Send>>, FormatError> {
        let Some(writes) = &mut self.writes else {
            if self.view.count()? {
                let writer = self.format.write.as_ref().ok_or(FormatError::NoRoom)?;
                self.writes = Some((writer.begin)(&self.view)?);
            }
            return Ok(None);
        };
        let out = self.out.as_mut().ok_or(FormatError::NoRoom)?;
        if !writes.step(&self.view, out)? {
            return Ok(None);
        }
        out.end()?;
        let out = self.out.take().ok_or(FormatError::NoRoom)?;
        Ok(Some(out.finish()?.finish()?))
    }
}

impl fmt::Debug for Saving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Saving")
            .field("format", &self.format)
            .field("writes", &self.writes)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for SaveOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveOrder")
            .field("format", &self.format)
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
}
