//! Which chunks were deleted when: what can be brought back, and where an undo has nothing to do.

use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use souledit_core::common::pos::ChunkPos;
use soulkit::files;

/// The deletions of all worlds, in one file. It is read when first needed and does not exist
/// before the first deletion.
#[derive(Debug)]
pub struct Records {
    file: PathBuf,
    content: Mutex<Option<Content>>,
}

/// A deletion whose chunks the server still keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Deletion {
    /// What the server calls it.
    pub run: String,
    /// The id of the world.
    pub world: String,
    parts: Vec<Part>,
}

/// Chunks that went together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Part {
    /// When, in milliseconds since 1970.
    time_ms: u64,
    chunks: Vec<[i32; 2]>,
}

/// What edits have changed in these chunks from one moment to another is no longer in the world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Gone {
    world: String,
    from_ms: u64,
    until_ms: u64,
    chunks: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Content {
    /// The oldest first.
    deletions: Vec<Deletion>,
    gone: Vec<Gone>,
}

impl Deletion {
    /// Its chunks that were not brought back.
    pub fn chunks(&self) -> HashSet<ChunkPos> {
        let chunks = self.parts.iter().flat_map(|part| &part.chunks);
        chunks.copied().map(chunk).collect()
    }

    /// When it began, in milliseconds since 1970.
    pub fn time_ms(&self) -> u64 {
        self.parts.first().map_or(0, |part| part.time_ms)
    }
}

const fn chunk([x, z]: [i32; 2]) -> ChunkPos {
    ChunkPos::new(x, z)
}

const fn pair(at: ChunkPos) -> [i32; 2] {
    [at.x, at.z]
}

impl Records {
    /// Those in this file, which is not read yet.
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            content: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Content>> {
        self.content.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The content of the file. A damaged one is put aside and is an error once.
    fn read(&self, known: &mut Option<Content>) -> io::Result<Content> {
        if let Some(content) = known {
            return Ok(content.clone());
        }
        let content = match std::fs::read(&self.file) {
            Err(error) if error.kind() == ErrorKind::NotFound => Content::default(),
            read => match serde_json::from_slice(&read?) {
                Ok(content) => content,
                Err(error) => {
                    files::put_aside(&self.file)?;
                    return Err(error.into());
                }
            },
        };
        *known = Some(content.clone());
        Ok(content)
    }

    fn change<T>(&self, change: impl FnOnce(&mut Content) -> T) -> io::Result<T> {
        let mut known = self.lock();
        let before = self.read(&mut known)?;
        let mut content = before.clone();
        let answer = change(&mut content);
        if content != before {
            content.gone.retain(|gone| !gone.chunks.is_empty());
            files::write(&self.file, &serde_json::to_vec(&content)?)?;
            *known = Some(content);
        }
        Ok(answer)
    }

    /// The chunks of a world in which nothing is left of an edit of that time. Touches files.
    pub fn gone(&self, world: &str, time_ms: u64) -> io::Result<HashSet<ChunkPos>> {
        let mut known = self.lock();
        if known.is_none() {
            self.read(&mut known)?;
        }
        let all = known.iter().flat_map(|content| &content.gone);
        let matching = all
            .filter(|gone| gone.world == world && (gone.from_ms..gone.until_ms).contains(&time_ms));
        let chunks = matching.flat_map(|gone| &gone.chunks);
        Ok(chunks.copied().map(chunk).collect())
    }

    /// Chunks are about to be deleted, as a part of this deletion. Touches files.
    pub fn begin(
        &self,
        run: &str,
        world: &str,
        time_ms: u64,
        chunks: &[ChunkPos],
    ) -> io::Result<()> {
        let chunks: Vec<_> = chunks.iter().copied().map(pair).collect();
        self.change(|content| {
            let part = Part {
                time_ms,
                chunks: chunks.clone(),
            };
            let mut known = content.deletions.iter_mut();
            match known.find(|deletion| deletion.run == run) {
                Some(deletion) => deletion.parts.push(part),
                None => content.deletions.push(Deletion {
                    run: run.to_owned(),
                    world: world.to_owned(),
                    parts: vec![part],
                }),
            }
            content.gone.push(Gone {
                world: world.to_owned(),
                from_ms: 0,
                until_ms: time_ms,
                chunks,
            });
        })
    }

    /// Some of the chunks that [`begin`](Self::begin) has got last for a deletion have stayed.
    /// Touches files.
    pub fn stayed(&self, run: &str, stayed: &HashSet<ChunkPos>) -> io::Result<()> {
        self.change(|content| {
            let mut known = content.deletions.iter_mut();
            let deletion = known.find(|deletion| deletion.run == run);
            let part = deletion.and_then(|deletion| deletion.parts.last_mut());
            let gone = content.gone.last_mut().map(|gone| &mut gone.chunks);
            for chunks in part.map(|part| &mut part.chunks).into_iter().chain(gone) {
                chunks.retain(|&at| !stayed.contains(&chunk(at)));
            }
        })
    }

    /// Chunks of a deletion are back as they were before it. Touches files.
    pub fn returned(
        &self,
        run: &str,
        time_ms: u64,
        returned: &HashSet<ChunkPos>,
    ) -> io::Result<()> {
        self.change(|content| {
            let Content { deletions, gone } = content;
            let Some(deletion) = deletions.iter_mut().find(|deletion| deletion.run == run) else {
                return;
            };
            for part in &mut deletion.parts {
                let is_back = |at: &mut [i32; 2]| returned.contains(&chunk(*at));
                let back: Vec<_> = part.chunks.extract_if(.., is_back).collect();
                let known: HashSet<_> = back.iter().copied().collect();
                let later = gone.iter_mut();
                for gone in later
                    .filter(|gone| gone.world == deletion.world && gone.until_ms >= part.time_ms)
                {
                    gone.chunks.retain(|at| !known.contains(at));
                }
                gone.push(Gone {
                    world: deletion.world.clone(),
                    from_ms: part.time_ms,
                    until_ms: time_ms,
                    chunks: back,
                });
            }
        })
    }

    /// The deletions that can be taken back, the last one first. Touches files.
    pub fn deletions(&self) -> io::Result<Vec<Deletion>> {
        let content = self.read(&mut self.lock())?;
        Ok(content.deletions.into_iter().rev().collect())
    }

    /// The server no longer keeps the chunks of a deletion. Touches files.
    pub fn forget(&self, run: &str) -> io::Result<()> {
        self.change(|content| content.deletions.retain(|one| one.run != run))
    }

    /// No history goes back to before this moment. Touches files.
    pub fn forget_before(&self, time_ms: u64) -> io::Result<()> {
        self.change(|content| content.gone.retain(|gone| gone.until_ms >= time_ms))
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    const HERE: ChunkPos = ChunkPos::new(-3, 7);
    const BESIDE: ChunkPos = ChunkPos::new(-2, 7);

    fn is_gone(records: &Records, times: impl IntoIterator<Item = u64>) -> Vec<bool> {
        let gone = |time| records.gone("a", time).unwrap().contains(&HERE);
        times.into_iter().map(gone).collect()
    }

    #[test]
    fn edits_count_again_once_the_chunk_they_were_made_in_is_back() {
        let file = folder("deleted-chunks-records").join("deleted-chunks.json");
        let records = Records::new(file.clone());
        assert_eq!(is_gone(&records, [5]), [false]);
        assert!(!file.exists());
        records.begin("one", "a", 10, &[HERE, BESIDE]).unwrap();
        records.stayed("one", &[BESIDE].into()).unwrap();
        assert_eq!(is_gone(&records, [9, 10]), [true, false]);
        assert!(records.gone("b", 5).unwrap().is_empty());
        records.begin("two", "a", 20, &[HERE]).unwrap();
        assert_eq!(is_gone(&records, [5, 15, 20]), [true, true, false]);

        // The first one is taken back: what came between the two is gone.
        let records = Records::new(file);
        let first = records.deletions().unwrap().pop().unwrap();
        assert_eq!((first.chunks(), first.time_ms()), ([HERE].into(), 10));
        records.returned("one", 30, &[HERE].into()).unwrap();
        assert_eq!(
            is_gone(&records, [5, 15, 25, 30]),
            [false, true, true, false]
        );
        records.forget("one").unwrap();
        records.begin("three", "a", 40, &[HERE]).unwrap();
        assert_eq!(is_gone(&records, [5, 35, 40]), [true, true, false]);
        records.returned("three", 50, &[HERE].into()).unwrap();
        assert_eq!(
            is_gone(&records, [5, 15, 35, 45]),
            [false, true, false, true]
        );

        let runs: Vec<_> = records
            .deletions()
            .unwrap()
            .into_iter()
            .map(|d| d.run)
            .collect();
        assert_eq!(runs, ["three", "two"]);
        records.forget_before(45).unwrap();
        assert_eq!(is_gone(&records, [15, 45]), [false, true]);
    }

    #[test]
    fn a_damaged_file_is_an_error_once() {
        let file = folder("deleted-chunks-damaged").join("deleted-chunks.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{").unwrap();
        let records = Records::new(file);
        assert!(records.gone("a", 1).is_err());
        assert!(records.gone("a", 1).unwrap().is_empty());
    }
}
