//! Single blocks in patterns: `chest[facing=west]{Items:[]}`, `oak_sign|Hello`, `hand`, `pos1`.

use super::single::WithData;
use super::{PatternPlan, named};
use crate::common::nbt::{Compound, EncodedCompound, Limits, Tag, parse_prefix};
use crate::common::state::{Fact, StateId};
use crate::parse::{Held, ParseError, ParseErrorKind, Reader, Word};

/// The most memory the data of one block may take.
const DATA_LIMITS: Limits = Limits::of_bytes(1 << 20);

/// Lines on one side of a sign.
const SIGN_LINES: usize = 4;

/// Reads a block with all that can stand behind it.
pub(super) fn block(reader: &mut Reader<'_>) -> Result<PatternPlan, ParseError> {
    let word = reader.id();
    reader.offer_blocks(&word);
    reader.offer_names(word.at.start, named::ALL);
    reader.offer(word.at.start, |_, texts| {
        let slots = (1..=9).map(|slot| format!("slot{slot}"));
        texts.extend(["hand", "offhand", "pos1"].map(str::to_owned));
        texts.extend(slots);
    });
    if word.text.is_empty() {
        return Err(reader.error_here(match reader.peek() {
            None | Some(']' | ',') => ParseErrorKind::NoPattern,
            Some(c) => ParseErrorKind::Unexpected(c),
        }));
    }
    let context = reader.context();
    let table = &context.states;
    let (mut state, mut data) = if let Some(held) = held(&word) {
        let content = context.held(held);
        let content = content.ok_or_else(|| word.error(ParseErrorKind::NothingHeld(held)))?;
        (content.state, content.data.clone())
    } else {
        let id = reader.find_block(&word)?;
        (table.block(id).default_state(), None)
    };
    check_allowed(reader, word.at.start, state)?;
    let kind = table.block_of(state);
    let id = kind.and_then(|block| table.find(block.name()));
    let filter = reader.states(id)?;
    if let Some(block) = kind {
        state = filter.put_into(block, state);
    }
    let name = || kind.map_or(String::new(), |block| block.name().to_owned());
    if let Some(open @ ('{' | '|')) = reader.peek() {
        let mut compound = match &data {
            Some(data) => data
                .decode(DATA_LIMITS)
                .map_err(|_| word.error(ParseErrorKind::DataTooLarge))?,
            None => Compound::new(),
        };
        let start = reader.at();
        if open == '{' {
            if !table.with_fact(Fact::BlockEntity).contains(state) {
                return Err(word.error(ParseErrorKind::NoBlockEntity(name())));
            }
            merge(&mut compound, &snbt(reader)?);
        }
        if reader.peek() == Some('|') {
            merge(&mut compound, &text(reader, &name())?);
        }
        let encoded = EncodedCompound::new(&compound);
        data = Some(encoded.map_err(|_| reader.error_since(start, ParseErrorKind::DataTooLarge))?);
    }
    Ok(match data {
        Some(data) => PatternPlan::other(WithData { state, data }),
        None => PatternPlan::state(state),
    })
}

/// Refuses the block read since `start` if the configuration forbids it.
pub(super) fn check_allowed(
    reader: &Reader<'_>,
    start: usize,
    state: StateId,
) -> Result<(), ParseError> {
    let context = reader.context();
    if !context.forbidden.contains(state) {
        return Ok(());
    }
    let block = context.states.block_of(state);
    let name = block.map_or(String::new(), |block| block.name().to_owned());
    Err(reader.error_since(start, ParseErrorKind::Forbidden(name)))
}

/// The place a word names instead of a block.
fn held(word: &Word<'_>) -> Option<Held> {
    Some(match &*word.lower() {
        "hand" => Held::Hand,
        "offhand" => Held::OffHand,
        "pos1" => Held::FirstPosition,
        name => {
            let slot = name.strip_prefix("slot")?.parse().ok()?;
            (1..=9).contains(&slot).then_some(Held::Slot(slot))?
        }
    })
}

fn snbt(reader: &mut Reader<'_>) -> Result<Compound, ParseError> {
    if !reader.context().allows_data {
        return Err(reader.error_here(ParseErrorKind::DataNotAllowed));
    }
    let start = reader.at();
    match parse_prefix(reader.rest(), DATA_LIMITS) {
        Ok((Tag::Compound(compound), end)) => {
            reader.back_to(start + end);
            Ok(compound)
        }
        Ok(_) => Err(reader.error_here(ParseErrorKind::Expected('{'))),
        Err(error) => Err(ParseError {
            at: start + error.at..start + error.at,
            kind: ParseErrorKind::Snbt(error.kind),
        }),
    }
}

/// Puts the entries of `from` into `into`, compounds inside each other as well.
fn merge(into: &mut Compound, from: &Compound) {
    for (name, value) in from.iter() {
        if let (Some(Tag::Compound(inner)), Tag::Compound(value)) = (into.get_mut(name), value) {
            merge(inner, value);
        } else {
            into.insert(name, value.clone());
        }
    }
}

/// Reads the texts behind `|` and makes the data of the block from them: the lines of a sign, the
/// owner of a head or the creature of a spawner.
fn text(reader: &mut Reader<'_>, block: &str) -> Result<Compound, ParseError> {
    let short = block.rsplit(':').next().unwrap_or(block);
    let sign = short.ends_with("_sign");
    if !sign && !matches!(short, "player_head" | "player_wall_head" | "spawner") {
        return Err(reader.error_here(ParseErrorKind::NoText(block.to_owned())));
    }
    let most = if sign { SIGN_LINES } else { 1 };
    let mut lines = Vec::new();
    while reader.peek() == Some('|') {
        if lines.len() == most {
            return Err(reader.error_here(ParseErrorKind::TooManyLines(most)));
        }
        reader.expect('|')?;
        let start = reader.at();
        lines.push(line(reader));
        if short == "spawner" {
            reader.offer(start, |context, texts| {
                texts.extend(context.entity_types.iter().map(ToString::to_string));
            });
        }
    }
    let compound = |name: &str, value| Compound::from_iter([(Box::from(name), value)]);
    if sign {
        lines.resize(SIGN_LINES, String::new());
        let messages = Tag::List(lines.into_iter().map(Tag::String).collect());
        let side = compound("messages", messages);
        return Ok(compound("front_text", Tag::Compound(side)));
    }
    let name = lines.pop().unwrap_or_default();
    if short != "spawner" {
        let profile = compound("name", Tag::String(name));
        return Ok(compound("profile", Tag::Compound(profile)));
    }
    let end = reader.at();
    let entity = name.trim().to_ascii_lowercase();
    let known = reader.context().entity_types.iter();
    let short = |id: &str| id.strip_prefix("minecraft:") == Some(&entity);
    let mut found = known.filter(|id| ***id == *entity || short(id));
    let Some(id) = found.next() else {
        return Err(ParseError {
            at: end - name.len().min(end)..end,
            kind: ParseErrorKind::UnknownEntity(entity),
        });
    };
    let entity = compound("id", Tag::String(id.to_string()));
    let data = compound("entity", Tag::Compound(entity));
    Ok(compound("SpawnData", Tag::Compound(data)))
}

/// Reads one line of text. A backslash takes the next character as it is.
fn line(reader: &mut Reader<'_>) -> String {
    let start = reader.at();
    let mut line = String::new();
    let mut end = start;
    let mut chars = reader.rest().chars();
    while let Some(c) = chars.next().filter(|c| !matches!(c, '|' | ',' | ']')) {
        end += c.len_utf8();
        let c = if c == '\\' {
            chars.next().inspect(|c| end += c.len_utf8())
        } else {
            Some(c)
        };
        line.extend(c);
    }
    reader.back_to(end);
    line
}
