//! Names of blocks, tags and biomes, and lists of state values.

use std::collections::BTreeSet;

use super::reader::offered;
use super::{BlockContent, Held, NoBlock, ParseError, ParseErrorKind, Reader, Word};
use crate::common::biome::BiomeId;
use crate::common::state::{Block, BlockId, Property, StateId, StateTable};

/// Values that some properties of a block shall have: `[facing=west,half=top]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateFilter {
    pairs: Vec<(Box<str>, Box<str>)>,
}

impl StateFilter {
    /// Whether nothing is asked for.
    pub const fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Whether a state of `block` has all the values.
    pub fn matches(&self, block: &Block, state: StateId) -> bool {
        self.values(block)
            .all(|(property, value)| property.is_some_and(|p| block.value(state, p) == Some(value)))
    }

    /// Whether a state of `block` has those of the values whose property the block has.
    pub fn matches_where_known(&self, block: &Block, state: StateId) -> bool {
        self.values(block)
            .all(|(property, value)| property.is_none_or(|p| block.value(state, p) == Some(value)))
    }

    /// The state of `block` with those of the values that the block can have.
    #[must_use]
    pub fn put_into(&self, block: &Block, state: StateId) -> StateId {
        self.values(block).fold(state, |state, (property, value)| {
            property
                .and_then(|p| block.with(state, p, value))
                .unwrap_or(state)
        })
    }

    fn values<'a>(
        &'a self,
        block: &'a Block,
    ) -> impl Iterator<Item = (Option<&'a Property>, &'a str)> {
        let pairs = self.pairs.iter();
        pairs.map(|(name, value)| (block.property(name), &**value))
    }
}

/// The blocks a list of values can be meant for.
fn candidates(table: &StateTable, of: Option<BlockId>) -> &[Block] {
    of.map_or(table.blocks(), |id| std::slice::from_ref(table.block(id)))
}

fn property_names(blocks: &[Block]) -> Vec<String> {
    let names = blocks.iter().flat_map(Block::properties);
    let names: BTreeSet<_> = names.map(Property::name).collect();
    names.into_iter().map(str::to_owned).collect()
}

fn property_values(blocks: &[Block], name: &str) -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for property in blocks.iter().filter_map(|b| b.property(name)) {
        for value in property.values() {
            if !values.iter().any(|known| known == value) {
                values.push(value.to_owned());
            }
        }
    }
    values
}

impl Reader<'_> {
    /// The block at the place a word names, if it names one instead of a block.
    pub(crate) fn find_held(
        &self,
        word: &Word<'_>,
    ) -> Result<Option<(Held, BlockContent)>, ParseError> {
        let Some(held) = Held::named(word.text) else {
            return Ok(None);
        };
        let context = self.context();
        match context.held(held) {
            Ok(content) => Ok(Some((held, content))),
            // What comes behind it does not depend on it.
            Err(_) if self.is_asked() => {
                let state = context.states.states().next();
                Ok(state.map(|state| (held, BlockContent { state, data: None })))
            }
            Err(why) => Err(word.error(match why {
                NoBlock::Empty => ParseErrorKind::NothingHeld(held),
                NoBlock::NoPlayer => ParseErrorKind::NoHands,
                NoBlock::OutOfReach => ParseErrorKind::FirstPositionAway,
            })),
        }
    }

    /// Offers the names of the places for the word.
    pub(crate) fn offer_held(&mut self, word: &Word<'_>) {
        self.offer(word.at.start, |_, texts| {
            texts.extend(["hand", "offhand", "pos1"].map(str::to_owned));
            texts.extend((1..=9).map(|slot| format!("slot{slot}")));
        });
    }

    /// The block of a word.
    pub(crate) fn find_block(&self, word: &Word<'_>) -> Result<BlockId, ParseError> {
        let name = word.lower();
        if name.is_empty() {
            return Err(self.error_here(ParseErrorKind::NoName));
        }
        let table = &self.context().states;
        table.find(&name).ok_or_else(|| {
            let number = name.chars().all(|c| c.is_ascii_digit() || c == ':');
            word.error(if number {
                ParseErrorKind::BlockNumber(name)
            } else {
                ParseErrorKind::UnknownBlock(name)
            })
        })
    }

    /// Reads the id of a block.
    pub fn block(&mut self) -> Result<BlockId, ParseError> {
        let word = self.id();
        self.offer_blocks(&word);
        self.find_block(&word)
    }

    /// Offers all blocks for a word.
    pub(crate) fn offer_blocks(&mut self, word: &Word<'_>) {
        self.offer(word.at.start, |context, texts| {
            let blocks = context.states.blocks().iter();
            texts.extend(blocks.map(|b| offered(b.name(), word.text).into_owned()));
        });
    }

    /// Reads the id of a tag, without the signs before it, and answers its blocks, at least one.
    pub fn tag(&mut self) -> Result<&[BlockId], ParseError> {
        let word = self.id();
        self.offer(word.at.start, |context, texts| {
            texts.extend(context.states.tags().map(|t| offered(t, word.text).into()));
        });
        let name = word.lower();
        if name.is_empty() {
            return Err(self.error_here(ParseErrorKind::NoName));
        }
        match self.context().states.tag(&name) {
            None => Err(word.error(ParseErrorKind::UnknownTag(name))),
            Some([]) => Err(word.error(ParseErrorKind::EmptyTag(name))),
            Some(blocks) => Ok(blocks),
        }
    }

    /// Reads the id of a biome.
    pub fn biome(&mut self) -> Result<BiomeId, ParseError> {
        let word = self.id();
        self.offer(word.at.start, |context, texts| {
            let names = context.biomes.names().iter();
            texts.extend(names.map(|name| offered(name, word.text).into()));
        });
        let name = word.lower();
        if name.is_empty() {
            return Err(self.error_here(ParseErrorKind::NoName));
        }
        let biome = self.context().biomes.find(&name);
        biome.ok_or_else(|| word.error(ParseErrorKind::UnknownBiome(name)))
    }

    /// Reads the id of a tag of biomes, without the sign before it.
    pub fn biome_tag(&mut self) -> Result<&[BiomeId], ParseError> {
        let word = self.id();
        self.offer(word.at.start, |context, texts| {
            texts.extend(context.biomes.tags().map(|t| offered(t, word.text).into()));
        });
        let name = word.lower();
        let biomes = self.context().biomes.tag(&name);
        biomes.ok_or_else(|| word.error(ParseErrorKind::UnknownBiomeTag(name)))
    }

    /// Reads values of properties if a bracket comes next, for a certain block or for any.
    pub fn states(&mut self, of: Option<BlockId>) -> Result<StateFilter, ParseError> {
        let mut filter = StateFilter::default();
        if self.peek() != Some('[') {
            return Ok(filter);
        }
        self.bracket(|reader| {
            loop {
                reader.skip_spaces();
                let (name, value) = reader.pair(of, &filter)?;
                filter.pairs.push((name.into(), value.into()));
                reader.skip_spaces();
                if !reader.eat(",") {
                    return Ok(());
                }
            }
        })?;
        Ok(filter)
    }

    fn pair(
        &mut self,
        of: Option<BlockId>,
        before: &StateFilter,
    ) -> Result<(String, String), ParseError> {
        let blocks = candidates(&self.context().states, of);
        let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let word = self.word(part);
        let name = word.lower();
        let used = |name: &str| before.pairs.iter().any(|(other, _)| **other == *name);
        self.offer(word.at.start, |_, texts| {
            let names = property_names(blocks).into_iter();
            texts.extend(names.filter(|n| !used(n)).map(|name| format!("{name}=")));
        });
        if used(&name) {
            return Err(word.error(ParseErrorKind::RepeatedProperty(name)));
        }
        if !blocks.iter().any(|block| block.property(&name).is_some()) {
            return Err(word.error(ParseErrorKind::UnknownProperty {
                block: of.map(|id| self.context().states.block(id).name().to_owned()),
                property: name,
                known: property_names(blocks),
            }));
        }
        self.skip_spaces();
        self.expect('=')?;
        self.skip_spaces();
        let word = self.word(part);
        let value = word.lower();
        self.offer(word.at.start, |_, texts| {
            texts.extend(property_values(blocks, &name));
        });
        let known = property_values(blocks, &name);
        if !known.contains(&value) {
            return Err(word.error(ParseErrorKind::UnknownValue {
                property: name,
                value,
                known,
            }));
        }
        Ok((name, value))
    }
}
