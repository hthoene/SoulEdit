//! The content of sections: working form ([`Section`]), form for keeping ([`PackedSection`]), sets
//! of blocks ([`BlockSet`]) and reused buffers ([`SectionPool`]).

mod block_set;
mod content;
mod packed;
mod paletted;

pub use block_set::BlockSet;
pub use content::{BlockEntity, SectionContent, SectionPool};
pub(crate) use packed::PackedContent;
pub use packed::PackedSection;
pub use paletted::{MAX_CHOICES, Section, SectionError};
