//! `/listchunks`: lists the chunks of the region.

use std::sync::Arc;

use souledit_core::common::pos::ChunkPos;
use souledit_core::common::shape::Shape;
use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::message::{Message, Tone};

use super::region_file;
use crate::edit::grouped;
use crate::{Command, Outcome, SoulEdit};

/// Looks at no more chunks than this: 16,384 blocks square.
const MOST: u64 = 1 << 20;

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::with(&["listchunks"], "souledit.chunk.list", |given, call| {
        let input = Input::read(given)?;
        let region = call.region()?;
        let bounds = region.shape.bounds();
        let (low, high) = (bounds.min().section(), bounds.max().section());
        let along = |low: i32, high: i32| u64::from(high.abs_diff(low)) + 1;
        let count = along(low.x, high.x) * along(low.z, high.z);
        if count > MOST {
            let what = Message::new("chunk.listchunks.too-many");
            return Err(what.arg(grouped(count)).arg(grouped(MOST)).into());
        }
        let again = call.command.typed();
        Ok(Outcome::Later(Box::new(move |_| {
            let chunks = touched(&region.shape);
            let title = Message::new("chunk.listchunks.title").arg(grouped(chunks.len() as u64));
            page(title, &chunks, input.page, &again, |&at| {
                let line = Message::new("chunk.listchunks.line").arg(at.x).arg(at.z);
                line.arg(region_file(at))
            })
            .unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)])
        })))
    })
.text("chunk.listchunks")
.takes(Input::PARAMS);

/// The chunks in which the shape has blocks.
fn touched(shape: &Arc<dyn Shape>) -> Vec<ChunkPos> {
    let bounds = shape.bounds();
    let has_blocks = |chunk: &ChunkPos| {
        let mut heights = bounds.section_heights();
        heights.any(|y| !shape.blocks_in(chunk.section(y)).is_empty())
    };
    let chunks = shape
        .chunks()
        .unwrap_or_else(|| bounds.chunks().collect());
    chunks.into_iter().filter(has_blocks).collect()
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;
    use crate::testing::world::select;

    #[test]
    fn only_touched_chunks_are_listed() {
        let server = Server::new("listchunks");
        select(&server, [-1, 0, 0], [15, 5, 15]);
        assert_eq!(
            server.type_line("/listchunks"),
            ["Chunks: 2", "-1, 0 (r.-1.0.mca)", "0, 0 (r.0.0.mca)"]
        );
        // The corners of its box have no blocks.
        server.type_line("//sel cyl");
        server.type_line("//pos1 24,0,24");
        server.type_line("//pos2 52,0,52");
        let round = server.type_line("/listchunks");
        assert_eq!(round[0], "Chunks: 21", "{round:?}");
        select(&server, [0, 0, 0], [20_000, 0, 20_000]);
        assert!(server.type_line("/listchunks")[0].contains("1,048,576"));
    }
}
