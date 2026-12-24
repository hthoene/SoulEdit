//! The clipboards somebody holds: one, or those of a folder with schematics.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::{Clipboard, HeldClipboard, Missing};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::slant::{Pose, Slant};
use souledit_core::common::state::{Axis, Direction, Turn};

/// What a player has in the clipboard. All of it is shared, so a copy costs nothing.
#[derive(Clone, Debug)]
pub struct Clipboards {
    /// The one that stands for all where a single one is needed. Its blocks are there, or a copy
    /// brings them.
    first: HeldClipboard,
    /// The key of the schematic it comes from.
    key: Option<String>,
    /// More of them, all from files.
    more: Arc<[Shelved]>,
    /// Whether each paste turns by a random quarter turn.
    at_random: bool,
}

/// One of several clipboards. Its blocks stay in its file until it is pasted.
#[derive(Clone, Debug)]
pub struct Shelved {
    /// Where it comes from.
    pub file: Arc<FromFile>,
    /// How it is turned.
    pub pose: Pose,
}

/// A schematic of which place and size are known, but the blocks only while they are needed.
#[derive(Debug)]
pub struct FromFile {
    /// The key of the file.
    pub key: String,
    /// How the file was when it was looked at.
    pub stamp: Stamp,
    /// Its original place, and the block that lies where it is pasted.
    pub place: (BlockBox, BlockPos),
    blocks: Mutex<Option<Arc<Clipboard>>>,
    /// Whether the file is of no use any more.
    is_lost: AtomicBool,
}

/// What changes when somebody writes a file anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Stamp {
    bytes: u64,
    /// Nanoseconds since 1970.
    changed_ns: u64,
}

/// The clipboard that a paste takes.
#[derive(Clone, Debug)]
pub struct Pick {
    /// It, turned as it is to be pasted.
    pub held: HeldClipboard,
    /// Its schematic, if it is one of several.
    pub key: Option<String>,
    /// Where its blocks have to be read, if they are not there.
    pub file: Option<Arc<FromFile>>,
}

impl Clipboards {
    /// A single one, with the key of the schematic it comes from.
    pub fn one(first: HeldClipboard, key: Option<String>) -> Self {
        Self {
            first,
            key,
            more: Arc::default(),
            at_random: false,
        }
    }

    /// The same with more of them; `at_random` turns each paste.
    #[must_use]
    pub fn with(self, more: Vec<Shelved>, at_random: bool) -> Self {
        Self {
            more: more.into(),
            at_random,
            ..self
        }
    }

    /// The first one.
    pub const fn first(&self) -> &HeldClipboard {
        &self.first
    }

    /// The key of the schematic that the first one comes from.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Whether each paste turns at random.
    pub const fn is_at_random(&self) -> bool {
        self.at_random
    }

    /// All but the first one.
    pub fn more(&self) -> impl Iterator<Item = &Shelved> {
        let mut more = self.more.iter();
        std::iter::from_fn(move || more.find(|shelved| !shelved.file.is_lost()))
    }

    /// Whether there are several.
    pub fn are_several(&self) -> bool {
        self.more().next().is_some()
    }

    /// The keys of all schematics among them.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        let more = self.more().map(|shelved| shelved.file.key.as_str());
        self.key().into_iter().chain(more)
    }

    /// Turns or mirrors all of them further.
    pub fn turn(&mut self, further: Pose) {
        self.first = self.first.turned(further);
        let turned = |shelved: &Shelved| Shelved {
            file: Arc::clone(&shelved.file),
            pose: shelved.pose.then(further),
        };
        self.more = self.more().map(turned).collect();
    }

    /// The schematic with one key has got another one.
    pub fn rename(&mut self, from: &str, to: String) {
        if self.key() == Some(from) {
            self.key = Some(to);
        }
    }

    /// Without the first one: the blocks that were read of another one take its place. `None` if the
    /// file is not among them.
    pub fn with_first(&self, file: &Arc<FromFile>, blocks: Arc<Clipboard>) -> Option<Self> {
        let is_it = |shelved: &&Shelved| Arc::ptr_eq(&shelved.file, file);
        let pose = self.more().find(is_it)?.pose;
        let first = HeldClipboard {
            clipboard: blocks,
            pose,
        };
        let others = self.more().filter(|shelved| !is_it(shelved));
        let first = Self::one(first, Some(file.key.clone()));
        Some(first.with(others.cloned().collect(), self.at_random))
    }

    /// Without the schematic with a key, which is not the first one.
    #[must_use]
    pub fn without(&self, key: &str) -> Self {
        let others = self.more().filter(|shelved| shelved.file.key != key);
        self.clone().with(others.cloned().collect(), self.at_random)
    }

    /// One of them by random bits.
    pub fn pick(&self, random: u64) -> Pick {
        let count = self.more().count() as u64 + 1;
        // The highest bits are for the turn.
        let number = usize::try_from((random & (u64::MAX >> 2)) % count).unwrap_or(0);
        let chosen = number.checked_sub(1).and_then(|n| self.more().nth(n));
        let mut pick = match chosen {
            Some(Shelved { file, pose }) => Pick {
                held: HeldClipboard {
                    clipboard: file.clipboard(),
                    pose: *pose,
                },
                key: Some(file.key.clone()),
                file: Some(Arc::clone(file)),
            },
            None => Pick {
                held: self.first.clone(),
                key: self.key.clone().filter(|_| count > 1),
                file: None,
            },
        };
        if self.at_random {
            let quarters = i32::try_from(random >> 62).unwrap_or(0);
            pick.held = pick.held.turned(Turn::around(Axis::Y, quarters));
        }
        pick
    }
}

impl FromFile {
    /// A schematic whose blocks are still to be read.
    pub const fn new(key: String, stamp: Stamp, place: (BlockBox, BlockPos)) -> Self {
        Self {
            key,
            stamp,
            place,
            blocks: Mutex::new(None),
            is_lost: AtomicBool::new(false),
        }
    }

    fn blocks(&self) -> std::sync::MutexGuard<'_, Option<Arc<Clipboard>>> {
        self.blocks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Its blocks. Perhaps they are still to be read.
    pub fn clipboard(&self) -> Arc<Clipboard> {
        let mut blocks = self.blocks();
        let usable = blocks
            .take()
            .filter(|clipboard| matches!(clipboard.content(), Ok(_) | Err(Missing::Pending)));
        let (bounds, origin) = self.place;
        let usable = usable.unwrap_or_else(|| Arc::new(Clipboard::new(bounds, origin)));
        Arc::clone(blocks.insert(usable))
    }

    /// Lets go of the blocks if nobody uses them; they are read again when they are needed. `false`
    /// if somebody does.
    pub fn put_back(&self) -> bool {
        let mut blocks = self.blocks();
        let is_free = |all: &Arc<Clipboard>| Arc::strong_count(all) == 1;
        let is_idle = blocks.as_ref().is_none_or(is_free);
        if is_idle {
            *blocks = None;
        }
        is_idle
    }

    /// The file cannot be read any more: nobody picks it from now on.
    pub fn lose(&self) {
        self.is_lost.store(true, Relaxed);
    }

    fn is_lost(&self) -> bool {
        self.is_lost.load(Relaxed)
    }
}

impl Stamp {
    /// How a file is now. Touches files.
    pub fn of(path: &PathBuf) -> io::Result<Self> {
        let data = fs::metadata(path)?;
        let since = data.modified()?.duration_since(SystemTime::UNIX_EPOCH);
        let nanos = since.unwrap_or(Duration::ZERO).as_nanos();
        Ok(Self {
            bytes: data.len(),
            changed_ns: u64::try_from(nanos).unwrap_or(u64::MAX),
        })
    }
}

/// All clipboards but the first one, as the file of a session names them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct StoredMore {
    /// Whether each paste turns at random.
    at_random: bool,
    files: Vec<StoredFile>,
}

/// A schematic whose blocks stay in its file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct StoredFile {
    key: String,
    #[serde(flatten)]
    stamp: Stamp,
    min: [i32; 3],
    max: [i32; 3],
    origin: [i32; 3],
    #[serde(flatten)]
    pose: StoredPose,
}

/// How a clipboard is turned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct StoredPose {
    /// The sides that east, up and south come closest to.
    turn: [String; 3],
    /// Where they really point to, if not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slant: Option<[[f64; 3]; 3]>,
}

impl StoredMore {
    /// What there is to name besides the first one.
    pub fn of(all: &Clipboards) -> Option<Self> {
        let numbers = |at: BlockPos| [at.x, at.y, at.z];
        let files = all.more().map(|Shelved { file, pose }| StoredFile {
            key: file.key.clone(),
            stamp: file.stamp,
            min: numbers(file.place.0.min()),
            max: numbers(file.place.0.max()),
            origin: numbers(file.place.1),
            pose: StoredPose::of(pose),
        });
        let files: Vec<_> = files.collect();
        (!files.is_empty() || all.at_random).then_some(Self {
            at_random: all.at_random,
            files,
        })
    }

    /// The clipboards that the file means, behind the first one.
    pub fn behind(self, first: Clipboards) -> Clipboards {
        let block = |[x, y, z]: [i32; 3]| BlockPos::new(x, y, z);
        let files = self.files.into_iter().filter_map(|file| {
            let pose = file.pose.read()?;
            let place = (
                BlockBox::new(block(file.min), block(file.max)),
                block(file.origin),
            );
            Some(Shelved {
                file: Arc::new(FromFile::new(file.key, file.stamp, place)),
                pose,
            })
        });
        first.with(files.collect(), self.at_random)
    }
}

impl StoredPose {
    pub fn of(pose: &Pose) -> Self {
        Self {
            turn: pose.turn().images().map(|side| side.name().to_owned()),
            slant: pose.slant().map(Slant::images),
        }
    }

    /// The pose that was written so.
    pub fn read(&self) -> Option<Pose> {
        if let Some(images) = self.slant {
            return Slant::from_images(images).map(Pose::from);
        }
        let mut images = [Direction::East; 3];
        for (image, name) in images.iter_mut().zip(&self.turn) {
            *image = Direction::parse(name)?;
        }
        Turn::from_images(images).map(Pose::from)
    }
}
