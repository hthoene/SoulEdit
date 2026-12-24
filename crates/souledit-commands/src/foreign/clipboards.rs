//! The clipboards of other plugins. Each has a name and belongs to the plugin that has made it.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_core::clipboard::{Content, HeldClipboard, Making, Missing, Read};
use souledit_core::common::pos::{BlockPos, SectionPos};
use souledit_core::common::section::{Section, SectionContent};
use souledit_core::foreign::Filled;

use super::request::is_near;
use super::{Around, Plugin, Refused};
use crate::limits::Limit;
use crate::session;

/// Clipboards of one plugin.
const MOST: usize = 256;
/// Characters of a name.
const MOST_NAMED: usize = 100;
/// Sections in one call.
pub(super) const MOST_SECTIONS: usize = 100;
/// Sections that a call looks at while it reads, most of which may be empty.
const MOST_READ: usize = 1_000;

/// A section and its place, counted in sections.
pub type Placed = (SectionPos, Filled);

/// What is known of a clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// Its name.
    pub name: String,
    /// Blocks along x, y and z.
    pub size: [u32; 3],
    /// The block that comes to lie where it is pasted, counted from the lowest corner.
    pub origin: BlockPos,
    /// Its blocks, air included; what is no part of it does not count.
    pub blocks: u64,
    /// Its entities.
    pub entities: u64,
    /// Whether it is still being filled.
    pub is_open: bool,
}

/// All of them.
#[derive(Debug, Default)]
pub struct Clipboards(Mutex<HashMap<Arc<str>, BTreeMap<String, Kept>>>);

#[derive(Debug)]
struct Kept {
    what: What,
    used_ms: u64,
}

#[derive(Debug)]
enum What {
    /// Sections still come.
    Open(Box<Making>),
    Held(HeldClipboard),
    /// Only while one becomes the other.
    Nothing,
}

/// What a part of a clipboard holds, and where the next one begins.
#[derive(Debug, Default)]
pub struct Part {
    /// Its sections that are not empty.
    pub sections: Vec<Placed>,
    /// The number to go on with; `None` at the end.
    pub next: Option<u64>,
}

impl About {
    /// What is known of a clipboard that is filled.
    pub fn of(name: &str, held: &HeldClipboard) -> Self {
        let bounds = held.bounds_at(BlockPos::new(0, 0, 0));
        let low = bounds.min();
        let content = held.clipboard.content().ok();
        Self {
            name: name.to_owned(),
            size: bounds.size(),
            origin: BlockPos::new(-low.x, -low.y, -low.z),
            blocks: content.map_or(0, Content::blocks),
            entities: content.map_or(0, Content::entity_count),
            is_open: false,
        }
    }
}

impl Kept {
    fn about(&self, name: &str) -> Option<About> {
        match &self.what {
            What::Open(making) => Some(About {
                name: name.to_owned(),
                size: making.bounds().size(),
                origin: making.origin(),
                blocks: 0,
                entities: 0,
                is_open: true,
            }),
            What::Held(held) => Some(About::of(name, held)),
            What::Nothing => None,
        }
    }
}

/// Whether a clipboard can be called like this.
pub(super) fn check_name(name: &str) -> Result<(), Refused> {
    let is_right = (1..=MOST_NAMED).contains(&name.chars().count());
    if is_right && !name.contains(char::is_control) {
        return Ok(());
    }
    Err(Refused::Wrong(
        "name",
        format!("a name has 1 to {MOST_NAMED} characters"),
    ))
}

/// Why a clipboard cannot be filled.
fn full(missing: Missing) -> Refused {
    let what = match missing {
        Missing::MemoryFull => "the memory for clipboards is full (clipboard.memory-mb)".to_owned(),
        missing => format!("the clipboard cannot be filled: {missing:?}"),
    };
    Refused::Limit(what, None)
}

impl Clipboards {
    fn all(&self) -> MutexGuard<'_, HashMap<Arc<str>, BTreeMap<String, Kept>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether another one fits; one with this name gives way.
    pub(super) fn check_room(&self, plugin: &Plugin, name: &str) -> Result<(), Refused> {
        check_name(name)?;
        let all = self.all();
        let own = all.get(plugin.id());
        let is_full = own.is_some_and(|own| own.len() >= MOST && !own.contains_key(name));
        if is_full {
            let what = format!("a plugin has at most {MOST} clipboards");
            return Err(Refused::Limit(what, Some(MOST as u64)));
        }
        Ok(())
    }

    fn insert(&self, plugin: &Plugin, name: String, what: What, used_ms: u64) {
        let mut all = self.all();
        let own = all.entry(Arc::clone(plugin.shared_id())).or_default();
        let old = own.insert(name, Kept { what, used_ms });
        drop(all);
        // This can take a moment.
        drop(old);
    }

    /// Keeps a clipboard under a name, in place of the one that had it.
    pub fn keep(&self, plugin: &Plugin, name: String, held: HeldClipboard, now_ms: u64) {
        self.insert(plugin, name, What::Held(held), now_ms);
    }

    /// The clipboard with a name. If sections could still come, none can any more.
    pub fn held(&self, plugin: &Plugin, name: &str, now_ms: u64) -> Result<HeldClipboard, Refused> {
        let mut all = self.all();
        let kept = all.get_mut(plugin.id()).and_then(|own| own.get_mut(name));
        let kept = kept.ok_or(Refused::NotFound("clipboard"))?;
        kept.used_ms = now_ms;
        if let What::Held(held) = &kept.what {
            return Ok(held.clone());
        }
        let What::Open(making) = std::mem::replace(&mut kept.what, What::Nothing) else {
            return Err(Refused::NotFound("clipboard"));
        };
        let held = HeldClipboard::new(Arc::new(making.finish().map_err(full)?));
        kept.what = What::Held(held.clone());
        Ok(held)
    }

    /// All clipboards of a plugin, by their names.
    pub fn list(&self, plugin: &Plugin) -> Vec<About> {
        let all = self.all();
        let own = all.get(plugin.id()).into_iter().flatten();
        own.filter_map(|(name, kept)| kept.about(name)).collect()
    }

    /// Lets go of a clipboard, if there is one with this name. Orders that use it go on.
    pub fn drop_one(&self, plugin: &Plugin, name: &str) {
        let mut all = self.all();
        let gone = all.get_mut(plugin.id()).and_then(|own| own.remove(name));
        drop(all);
        drop(gone);
    }

    /// The plugin is gone, and its clipboards with it.
    pub fn forget(&self, plugin: &Plugin) {
        let gone = self.all().remove(plugin.id());
        drop(gone);
    }

    /// Lets go of those that nobody has used for so long, and answers whether some are left.
    pub fn sweep(&self, now_ms: u64, keep_ms: u64) -> bool {
        let mut all = self.all();
        let mut gone = Vec::new();
        for own in all.values_mut() {
            let is_old =
                |_: &String, kept: &mut Kept| now_ms.saturating_sub(kept.used_ms) >= keep_ms;
            gone.extend(own.extract_if(.., is_old));
        }
        all.retain(|_, own| !own.is_empty());
        let are_left = !all.is_empty();
        drop(all);
        drop(gone);
        are_left
    }
}

impl Around<'_> {
    /// Begins a clipboard that is filled by the section.
    pub fn make(
        &self,
        plugin: &Plugin,
        name: String,
        (size, origin): ([u32; 3], BlockPos),
    ) -> Result<About, Refused> {
        self.clipboards.check_room(plugin, &name)?;
        if size.contains(&0) {
            return Err(Refused::Wrong("size", "each side is at least 1".to_owned()));
        }
        if !is_near(origin) {
            return Err(Refused::Wrong("origin", "it is too far away".to_owned()));
        }
        let volume = size.iter().map(|&side| u64::from(side));
        self.check_volume(volume.fold(1, u64::saturating_mul))?;
        let memory = self.state.room_for_copies().memory;
        let making = Box::new(Making::new(size, origin, memory).map_err(full)?);
        let kept = Kept {
            what: What::Open(making),
            used_ms: self.now_ms,
        };
        let about = kept.about(&name);
        self.clipboards.insert(plugin, name, kept.what, self.now_ms);
        about.ok_or(Refused::NotFound("clipboard"))
    }

    /// Fails if a clipboard may not have so many blocks.
    pub(super) fn check_volume(&self, volume: u64) -> Result<(), Refused> {
        let most = self.default_limits().get(Limit::Clipboard);
        if volume > most {
            let what = format!("{volume} blocks are more than the {most} a clipboard may have");
            return Err(Refused::Limit(what, Some(most)));
        }
        Ok(())
    }

    /// The blocks of sections, or what is wrong with them.
    pub(super) fn sections(
        &self,
        sections: Vec<Placed>,
    ) -> Result<Vec<(SectionPos, Section)>, Refused> {
        let wrong = |what: String| Refused::Wrong("sections", what);
        if sections.is_empty() || sections.len() > MOST_SECTIONS {
            return Err(wrong(format!("there have to be 1 to {MOST_SECTIONS}")));
        }
        let read = sections.into_iter().map(|(at, filled)| {
            let blocks = filled.section(&self.tables.states);
            let blocks = blocks
                .map_err(|what| wrong(format!("the one at {} {} {}: {what}", at.x, at.y, at.z)));
            Ok((at, blocks?))
        });
        read.collect()
    }

    /// Fills sections of a clipboard that is open.
    pub fn put(&self, plugin: &Plugin, name: &str, sections: Vec<Placed>) -> Result<(), Refused> {
        let sections = self.sections(sections)?;
        let mut all = self.clipboards.all();
        let kept = all.get_mut(plugin.id()).and_then(|own| own.get_mut(name));
        let kept = kept.ok_or(Refused::NotFound("clipboard"))?;
        kept.used_ms = self.now_ms;
        let What::Open(making) = &mut kept.what else {
            return Err(Refused::Closed);
        };
        if let Some((at, _)) = sections.iter().find(|(at, _)| !making.has(*at)) {
            let what = format!("{} {} {} lies outside the clipboard", at.x, at.y, at.z);
            return Err(Refused::Wrong("sections", what));
        }
        for (at, mut blocks) in sections {
            making.put(at, &mut blocks).map_err(full)?;
        }
        Ok(())
    }

    /// Reads sections of a clipboard as it would be pasted, from a number on that an earlier part has
    /// answered, but at most so many bytes. Touches files if they lie there.
    pub fn read(
        &self,
        plugin: &Plugin,
        name: &str,
        (after, most_bytes): (u64, usize),
    ) -> Result<Part, Refused> {
        let held = self.clipboards.held(plugin, name, self.now_ms)?;
        let reading = Read::new(&held, &self.tables.states);
        let first = usize::try_from(after).unwrap_or(usize::MAX);
        let end = reading.count().min(first.saturating_add(MOST_READ));
        let (mut part, mut bytes) = (Part::default(), 0);
        let mut content = SectionContent::keep(0);
        for number in first..end {
            let read = reading.section(number, &mut content);
            let read = read.map_err(|error| Refused::Failed(error.to_string()))?;
            let Some(at) = read else {
                continue;
            };
            let filled = Filled::of(&mut content.blocks);
            // Each number of a palette can take nine bytes on its way.
            bytes += filled.blocks.len() + 9 * filled.palette.len() + 100;
            if !part.sections.is_empty()
                && (bytes > most_bytes || part.sections.len() == MOST_SECTIONS)
            {
                part.next = Some(number as u64);
                return Ok(part);
            }
            part.sections.push((at, filled));
        }
        part.next = (end < reading.count() && end >= first).then_some(end as u64);
        Ok(part)
    }

    /// Makes a clipboard the only one of a player.
    pub fn give(&self, plugin: &Plugin, name: &str, player: u128) -> Result<(), Refused> {
        let slot = self.player(player)?;
        let held = self.clipboards.held(plugin, name, self.now_ms)?;
        let own = held.clipboard.for_another().map_err(full)?;
        let one = HeldClipboard {
            clipboard: Arc::new(own),
            ..held
        };
        let one = session::Clipboards::one(one, None);
        slot.change(|session| session.set_clipboards(Some(one)));
        Ok(())
    }

    /// Takes over the first clipboard of a player, as it is turned, and answers how many there are.
    pub fn take(
        &self,
        plugin: &Plugin,
        name: String,
        player: u128,
    ) -> Result<(About, usize), Refused> {
        self.clipboards.check_room(plugin, &name)?;
        let all = self.player(player)?;
        let all = all.with(|session| session.clipboards().cloned());
        let all = all.filter(|all| all.first().clipboard.content().is_ok());
        let all = all.ok_or(Refused::NotFound("clipboard"))?;
        let held = all.first().clone();
        let about = About::of(&name, &held);
        self.clipboards.keep(plugin, name, held, self.now_ms);
        Ok((about, 1 + all.more().count()))
    }
}
