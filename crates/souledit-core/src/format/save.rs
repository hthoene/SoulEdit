//! From a clipboard to a file.

use std::fmt;
use std::io::Write;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::GzEncoder;

use super::parts::full;
use super::view::View;
use super::{Format, FormatError, SECTIONS, Writes};
use crate::clipboard::{Content, HeldClipboard, Room, Straightening};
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
    /// Where the blocks of a clipboard go in between that stands at an angle.
    pub room: Room,
}

/// A clipboard on its way to a file.
pub struct Saving {
    blocks: Blocks,
    format: &'static Format,
    /// `None` until all blocks are counted.
    writes: Option<Box<dyn Writes>>,
    /// `None` once it is over.
    out: Option<Out>,
}

/// The blocks to save.
enum Blocks {
    /// They stand at an angle, which no format can say.
    Slanted(Box<Slanted>),
    Straight(Box<View>),
}

struct Slanted {
    straightening: Straightening,
    states: Arc<StateTable>,
    biomes: Arc<BiomeTable>,
    time_ms: i64,
}

impl Saving {
    /// Begins to save a clipboard.
    pub fn new(order: SaveOrder) -> Result<Self, FormatError> {
        let (states, biomes, time_ms) = (order.states, order.biomes, order.time_ms);
        let blocks = if order.held.pose.slant().is_some() {
            Blocks::Slanted(Box::new(Slanted {
                straightening: Straightening::new(order.held, &states, order.room).map_err(full)?,
                states,
                biomes,
                time_ms,
            }))
        } else {
            let view = View::new(order.held, states, biomes, time_ms)?;
            Blocks::Straight(Box::new(view))
        };
        let writer = order.format.write.as_ref();
        let root = writer.map_or("", |writer| writer.root);
        let packed = GzEncoder::new(order.file, Compression::fast());
        Ok(Self {
            blocks,
            format: order.format,
            writes: None,
            out: Some(StreamWriter::open(packed, root)?),
        })
    }

    /// Goes on for a millisecond or less. Answers the file once all is written; it is still to be
    /// closed. After that, and after an error, there is nothing more to do.
    pub fn step(&mut self) -> Result<Option<Box<dyn Write + Send>>, FormatError> {
        let view = match &mut self.blocks {
            Blocks::Straight(view) => view,
            Blocks::Slanted(slanted) => {
                if let Some(held) = slanted.straightening.step(SECTIONS).map_err(full)? {
                    let (states, biomes) = (&slanted.states, &slanted.biomes);
                    let (states, biomes) = (Arc::clone(states), Arc::clone(biomes));
                    let view = View::new(held, states, biomes, slanted.time_ms)?;
                    self.blocks = Blocks::Straight(Box::new(view));
                }
                return Ok(None);
            }
        };
        let Some(writes) = &mut self.writes else {
            if view.count()? {
                let writer = self.format.write.as_ref().ok_or(FormatError::NoRoom)?;
                self.writes = Some((writer.begin)(view)?);
            }
            return Ok(None);
        };
        let out = self.out.as_mut().ok_or(FormatError::NoRoom)?;
        if !writes.step(view, out)? {
            return Ok(None);
        }
        out.end()?;
        let out = self.out.take().ok_or(FormatError::NoRoom)?;
        Ok(Some(out.finish()?.finish()?))
    }

    /// The number of blocks in the file, once it is known.
    pub fn block_count(&self) -> u64 {
        match &self.blocks {
            Blocks::Straight(view) => view.content().map_or(0, Content::blocks),
            Blocks::Slanted(_) => 0,
        }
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
