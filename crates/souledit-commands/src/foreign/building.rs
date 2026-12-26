//! What agents build: several parts as one edit, and a look at a place before.

use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, OnceLock};

use souledit_core::clipboard::{Content, HeldClipboard};
use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::Shape;
use souledit_core::common::state::Block;
use souledit_core::op::{
    BlockOperation, EntityOperation, Fill, Operation, Sequence, SeveralEntities, StateCounts,
    Survey,
};
use souledit_core::pattern::named::SetBiome;
use souledit_core::pattern::{Drawing, Drawn, Pattern};
use soulkit::message::Message;

use super::request::{Change, new_edit, read_mask, read_pattern};
use super::{Around, ForeignEdit, Pasting, Plugin, Refused};
use crate::clipboard::air;
use crate::edit::Region;
use crate::limits::Limit;
use crate::schematic::{SchematicName, failed, format_of};
use crate::session::Sender;

/// Files and folders that are looked through for schematics.
const MOST_SEEN: usize = 20_000;

/// A part of a build.
#[derive(Clone, Debug)]
pub struct BuildPart {
    /// What to do.
    pub making: Making,
    /// Which blocks to replace, as a player types it; all without one.
    pub mask: Option<String>,
    /// The biome the blocks of a shape get. Before the pattern, so that the mask sees what is there.
    pub biome: Option<String>,
}

/// What a part of a build does.
#[derive(Clone, Debug)]
pub enum Making {
    /// Puts a pattern on a shape, if there is one.
    Fill(Arc<dyn Shape>, Option<String>),
    /// Puts a pattern at each letter of a drawing. They stand in the order of its legend.
    Draw(Arc<Drawing>, Vec<String>),
    /// Puts a clipboard of the same plugin or agent. Its mask says which of its blocks.
    Paste(Pasting),
}

/// Where a part is, what it does to blocks one after the other, and the entities it adds.
type PartOf = (
    Region,
    Vec<Box<dyn BlockOperation>>,
    Option<Box<dyn EntityOperation>>,
);

/// The blocks of an area by their names, the most frequent first, once the edit is over.
pub type Counted = Arc<OnceLock<Vec<(String, u64)>>>;

impl Around<'_> {
    /// Several parts as one operation.
    pub(super) fn build(
        &self,
        plugin: &Plugin,
        world: String,
        parts: Vec<BuildPart>,
    ) -> Result<Change, Refused> {
        let mut volume = 0_u64;
        let mut outside = false;
        let mut steps = Vec::new();
        let mut entities = Vec::new();
        let (most, mut count) = (self.most(Limit::Entities), 0);
        for (number, part) in parts.into_iter().enumerate() {
            let in_part = |why| Refused::InPart(number, Box::new(why));
            if let Making::Paste(pasting) = &part.making
                && pasting.entities
            {
                count += self.entities_of(plugin, pasting).map_err(in_part)?;
                if count > most {
                    let what =
                        format!("{count} entities are more than the {most} an edit may create");
                    return Err(in_part(Refused::Limit(what, Some(most))));
                }
            }
            let (region, some, added) = self.part(plugin, &world, part, most).map_err(in_part)?;
            volume = volume.saturating_add(region.shape.bounds().volume());
            self.check_size(volume)?;
            outside |= region.outside;
            steps.extend(some);
            entities.extend(added);
        }
        let all = Sequence::new(steps);
        let all = all.ok_or_else(|| Refused::Wrong("steps", "there is none".to_owned()))?;
        let region = Region {
            world,
            shape: Arc::new(all.bounds()),
            outside,
        };
        let entities = SeveralEntities::new(entities).map(|all| Box::new(all) as _);
        Ok((region, Operation::Block(Box::new(all)), entities))
    }

    fn entities_of(&self, plugin: &Plugin, pasting: &Pasting) -> Result<u64, Refused> {
        let held = self
            .clipboards
            .held(plugin, &pasting.clipboard, self.now_ms)?;
        Ok(held.clipboard.content().map_or(0, Content::entity_count))
    }

    fn part(
        &self,
        plugin: &Plugin,
        world: &str,
        BuildPart {
            making,
            mask,
            biome,
        }: BuildPart,
        most: u64,
    ) -> Result<PartOf, Refused> {
        let (shape, legend) = match making {
            Making::Fill(shape, pattern) => (shape, (None, pattern.into_iter().collect())),
            Making::Draw(drawing, legend) => {
                let shape = Arc::clone(&drawing) as Arc<dyn Shape>;
                (shape, (Some(drawing), legend))
            }
            Making::Paste(pasting) => {
                let pasting = Pasting {
                    world: world.to_owned(),
                    mask,
                    ..pasting
                };
                return match self.paste(plugin, pasting, most)? {
                    (region, Operation::Block(step), added) => Ok((region, vec![step], added)),
                    _ => Err(Refused::Failed("this cannot be pasted here".to_owned())),
                };
            }
        };
        let context = self.context(world, Arc::clone(&shape), None);
        let region = self.inside(world.to_owned(), shape)?;
        let mask = || -> Result<_, Refused> {
            let mask = mask.as_ref().map(|mask| read_mask(mask, &context));
            Ok(mask
                .transpose()?
                .map(|mask| mask.into_mask(&context.states)))
        };
        let mut steps = Vec::<Box<dyn BlockOperation>>::new();
        if let Some(name) = biome {
            let biome = context.biomes.find(&name);
            let missing = || Refused::Wrong("biome", format!("there is no biome {name}"));
            steps.push(Box::new(Fill {
                shape: Arc::clone(&region.shape),
                mask: mask()?,
                pattern: Box::new(SetBiome(biome.ok_or_else(missing)?)),
                shared: Arc::clone(&context.shared),
            }));
        }
        let (drawing, legend) = legend;
        let legend = legend.iter().map(|text| read_pattern(text, &context));
        let mut legend = legend.collect::<Result<Vec<_>, _>>()?;
        let pattern: Option<Box<dyn Pattern>> = match drawing {
            Some(drawing) => Some(Box::new(Drawn { drawing, legend })),
            None => legend.pop(),
        };
        if let Some(pattern) = pattern {
            steps.push(Box::new(Fill {
                shape: Arc::clone(&region.shape),
                mask: mask()?,
                pattern,
                shared: Arc::clone(&context.shared),
            }));
        }
        if steps.is_empty() {
            return Err(Refused::Wrong("pattern", "it is missing".to_owned()));
        }
        Ok((region, steps, None))
    }

    fn check_size(&self, volume: u64) -> Result<(), Refused> {
        let most = self.most(Limit::Volume);
        if volume <= most {
            return Ok(());
        }
        let what = format!("{volume} blocks are more than the {most} one edit may look at");
        Err(Refused::Limit(what, Some(most)))
    }

    /// Counts the blocks of a box, those that match a mask. The answer is there when the edit is over.
    pub fn count(
        &self,
        world: String,
        area: BlockBox,
        mask: Option<&str>,
    ) -> Result<(ForeignEdit, Counted), Refused> {
        let shape: Arc<dyn Shape> = Arc::new(area);
        let context = self.context(&world, Arc::clone(&shape), None);
        let region = self.inside(world, shape)?;
        self.check_size(region.shape.bounds().volume())?;
        let mask = mask.map(|mask| read_mask(mask, &context)).transpose()?;
        let survey = Survey {
            shape: Arc::clone(&region.shape),
            mask: mask.map(|mask| mask.into_mask(&context.states)),
            air: air(&context.states).map_err(|_| Refused::Failed("there is no air".to_owned()))?,
            look: StateCounts::default(),
            shared: Arc::clone(&context.shared),
        };
        let counted = Counted::default();
        let (found, states) = (Arc::clone(&counted), Arc::clone(&context.states));
        let operation = survey.then(move |counts, _| {
            let mut names = BTreeMap::<&str, u64>::new();
            for (state, count) in counts.iter() {
                let name = states.block_of(state).map_or("", Block::name);
                *names.entry(name).or_default() += count;
            }
            let mut names: Vec<_> = names.into_iter().map(|(n, c)| (n.to_owned(), c)).collect();
            names.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
            // Nobody else fills it.
            let _ = found.set(names);
        });
        let edit = ForeignEdit {
            edit: new_edit(region, operation, None),
            keeping: None,
            player: None,
            protected_for: None,
            payer: None,
            told: None,
            is_cut: false,
        };
        Ok((edit, counted))
    }

    /// The schematics of the server whose names have a part, in their order, at most so many, and
    /// whether there may be more. Touches files.
    pub fn schematics(&self, part: &str, most: usize) -> Result<(Vec<String>, bool), Message> {
        let shelf = self.state.shelf(Sender::Console, |_| true);
        let part = part.to_lowercase();
        let (mut found, mut seen) = (Vec::new(), 0);
        let mut folders = vec![shelf.top().to_owned()];
        while let Some(folder) = folders.pop() {
            let entries = match fs::read_dir(shelf.path(&folder)?) {
                Ok(entries) => entries,
                Err(error)
                    if folder == shelf.top() && error.kind() != std::io::ErrorKind::NotFound =>
                {
                    return Err(failed(&error));
                }
                // Gone meanwhile, or nobody may read it.
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                seen += 1;
                if seen > MOST_SEEN {
                    found.sort_unstable();
                    found.truncate(most);
                    return Ok((found, true));
                }
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let key = format!("{folder}{name}");
                // What nobody can type, and links that are not followed, are not there.
                let is_named = SchematicName::parse(&key).is_ok();
                let data = shelf.path(&key).ok().filter(|_| is_named).map(fs::metadata);
                match data {
                    Some(Ok(data)) if data.is_dir() => folders.push(format!("{key}/")),
                    Some(Ok(data)) if data.is_file() && format_of(&key).is_some() => {
                        let shown = shelf.shown(&key);
                        if shown.to_lowercase().contains(&part) {
                            found.push(shown.to_owned());
                        }
                    }
                    _ => {}
                }
            }
        }
        found.sort_unstable();
        let is_cut = found.len() > most;
        found.truncate(most);
        Ok((found, is_cut))
    }

    /// The box a clipboard would cover.
    pub fn covered(&self, plugin: &Plugin, pasting: &Pasting) -> Result<BlockBox, Refused> {
        let held: HeldClipboard = self
            .clipboards
            .held(plugin, &pasting.clipboard, self.now_ms)?;
        super::request::turned(pasting, &held, 0).map(|held| held.bounds_at(pasting.at))
    }
}
