//! `/listchunks`: lists the chunks of the region.

use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::message::{Message, Tone};

use super::region_file;
use crate::deletion::{MOST, spread, touched};
use crate::edit::grouped;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::with(&["listchunks"], "souledit.chunk.list", |given, call| {
        let input = Input::read(given)?;
        let region = call.region()?;
        let count = spread(region.shape.bounds());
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
            ["Chunks: 2", "-1, 0 · r.-1.0", "0, 0 · r.0.0"]
        );
        // The corners of its box have no blocks.
        server.type_line("//sel cyl");
        server.type_line("//pos1 24,0,24");
        server.type_line("//pos2 52,0,52");
        let round = server.type_line("/listchunks");
        assert_eq!(round[0], "Chunks: 21 · page 1 of 3", "{round:?}");
        select(&server, [0, 0, 0], [20_000, 0, 20_000]);
        assert!(server.type_line("/listchunks")[0].contains("1,048,576"));
    }
}
