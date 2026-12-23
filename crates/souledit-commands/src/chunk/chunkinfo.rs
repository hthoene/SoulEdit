//! `/chunkinfo`: tells about the chunk the player is in.

use soulkit::message::{Message, Tone};

use super::region_file;
use crate::{ChunkState, Command, Outcome};

const TICKS_PER_SECOND: u64 = 20;

pub const COMMAND: Command = Command::with(&["chunkinfo"], "souledit.chunk.info", |_, call| {
        let at = call.host.position();
        let at = at.ok_or_else(|| Message::new("common.players-only"))?;
        let chunk = at.section().chunk();
        let facts = call.host.chunk(chunk);
        let facts = facts.ok_or_else(|| Message::new("chunk.chunkinfo.not-loaded"))?;
        let state = Message::new(match facts.state {
            ChunkState::Loaded => "chunk.chunkinfo.state-loaded",
            ChunkState::BlocksTick => "chunk.chunkinfo.state-blocks",
            ChunkState::AllTicks => "chunk.chunkinfo.state-all",
        });
        Ok(Outcome::Later(Box::new(move |_| {
            let title = Message::new("chunk.chunkinfo.title");
            let mut lines = vec![
                title.arg(chunk.x).arg(chunk.z).tone(Tone::Accent),
                Message::new("chunk.chunkinfo.file").arg(region_file(chunk)),
                state,
                Message::new("chunk.chunkinfo.block-entities").arg(facts.block_entities),
                Message::new("chunk.chunkinfo.entities").arg(facts.entities),
            ];
            if let Some(ticks) = (facts.inhabited)() {
                let seconds = ticks / TICKS_PER_SECOND;
                let time = Message::new("chunk.chunkinfo.time")
                    .arg((seconds / 3_600).to_string())
                    .arg((seconds / 60 % 60).to_string())
                    .arg((seconds % 60).to_string());
                lines.push(Message::new("chunk.chunkinfo.inhabited").arg(time));
            }
            lines
        })))
    })
.text("chunk.chunkinfo")
.player();

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn all_facts_are_told() {
        let server = Server::new("chunkinfo");
        assert_eq!(
            server.type_line("/chunkinfo"),
            [
                "Chunk 0, -1",
                "Region file: r.0.-1.mca",
                "Blocks and entities tick.",
                "Block entities: 3",
                "Entities: 12",
                "Time players spent here: 2 h 5 min 7 s",
            ]
        );
    }
}
