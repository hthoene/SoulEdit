//! What `/arena` does with clipboards.

use std::ops::ControlFlow;

use souledit_api::clipboard::{self, About, Copy, Load, Placed, Save};
use souledit_api::{Edit, Fault, Section, section};
use soulkit_server::sdk::{self, BlockPos, BlockState, Ctx, data_dir, prelude::*};

use crate::{ARENA, Deed, OVERWORLD, arena, fill, order, short, tell, with_fields};

/// Does something with the clipboard of this name.
pub fn run(ctx: &Ctx<'_>, deed: Deed, name: &str, fields: &str) -> Result<String, Fault> {
    let field = |name| value(fields, name);
    let is_set = |name| field(name).is_some();
    let place = |name| field(name).map(place).transpose();
    let player = || Ok::<_, Fault>(Player::find(field("player").unwrap_or_default())?.uuid());
    let taken = |id| {
        order(id);
        Ok(format!("taken as {}", short(id)))
    };
    match deed {
        Deed::Load => {
            let load = match field("bytes") {
                // A schematic that lies in the own folder, which SoulEdit need not be able to read.
                Some(file) => {
                    let bytes = std::fs::read(data_dir()?.join(file))
                        .map_err(|e| Error::msg(e.to_string()))?;
                    Load::bytes(name, bytes)
                }
                None => Load::file(name, field("file").unwrap_or(name)),
            };
            taken(load.start(ctx, tell)?)
        }
        Deed::Save => {
            let mut save = Save::new(name, field("file").unwrap_or(name));
            if let Some(format) = field("format") {
                save = save.format(format);
            }
            if is_set("overwrite") {
                save = save.overwriting();
            }
            taken(save.start(ctx, tell)?)
        }
        Deed::Copy => {
            let [min, mut max] = ARENA;
            // So that it takes its time.
            if let Some(high) = field("high") {
                let y = high.parse().unwrap_or(max.y);
                max = spot(max.x + 240, y, max.z + 240);
            }
            let mut copy = Copy::new(name, arena([min, max]));
            if let Some(mask) = field("mask") {
                copy = copy.only(mask);
            }
            if is_set("entities") {
                copy = copy.with_entities();
            }
            taken(copy.start(ctx, tell)?)
        }
        Deed::Paste => {
            let at = place("at")?.unwrap_or(ARENA[0]);
            let paste = Edit::paste(name, OVERWORLD, at);
            fill(ctx, with_fields(paste, fields)?)
        }
        // Here the text is the block.
        Deed::Blocks => {
            let sections = vec![one(name, fields)?];
            fill(ctx, with_fields(Edit::blocks(OVERWORLD, sections), fields)?)
        }
        Deed::Make => {
            let size = place("size")?.unwrap_or(spot(16, 16, 16));
            clipboard::make(ctx, name, size, place("origin")?).map(|made| about(&made))
        }
        Deed::Put => {
            let one = one(field("block").unwrap_or("stone"), fields)?;
            clipboard::put(ctx, name, [one])?;
            Ok("it is in".to_owned())
        }
        Deed::Read => {
            let (mut sections, mut blocks, mut solid) = (0, 0, 0);
            let air = BlockState::parse("air")?;
            clipboard::read(ctx, name, |placed| {
                let there = (0..section::BLOCKS).filter_map(|index| placed.section.get(index));
                for state in there {
                    blocks += 1;
                    solid += u32::from(state != air);
                }
                sections += 1;
                ControlFlow::Continue(())
            })?;
            Ok(format!(
                "{sections} sections, {blocks} blocks, {solid} of them no air"
            ))
        }
        Deed::Give => {
            clipboard::give(ctx, name, player()?)?;
            Ok("it is theirs".to_owned())
        }
        Deed::Take => {
            let taken = clipboard::take(ctx, name, player()?)?;
            Ok(format!(
                "{}, one of {}",
                about(&taken.clipboard),
                taken.count
            ))
        }
        Deed::Forget => {
            clipboard::forget(ctx, name)?;
            Ok("it is gone".to_owned())
        }
        // The others are not about clipboards.
        _ => {
            let all = clipboard::list(ctx)?;
            let all: Vec<_> = all.iter().map(about).collect();
            Ok(format!("{} clipboards: {}", all.len(), all.join("; ")))
        }
    }
}

/// What there is to say of a clipboard.
pub fn about(about: &About) -> String {
    let BlockPos { x, y, z } = about.size;
    let BlockPos { x: a, y: b, z: c } = about.origin;
    let state = if about.open { "open" } else { "closed" };
    let name = &about.name;
    let (blocks, entities) = (about.blocks, about.entities);
    format!("{name} {x}x{y}x{z}, origin {a} {b} {c}, {blocks} blocks, {entities} entities, {state}")
}

/// A section of one block, with `half` only its lower half, at `section=x,y,z`.
fn one(block: &str, fields: &str) -> Result<Placed, Fault> {
    let state = BlockState::parse(block)?;
    let section = if value(fields, "half").is_some() {
        Section::from_fn(|index| (index < section::BLOCKS / 2).then_some(state))
    } else {
        Section::of(state)
    };
    let at = value(fields, "section").map(place).transpose()?;
    let at = at.unwrap_or(spot(0, 0, 0));
    Ok(Placed { at, section })
}

/// What is typed after `name=`.
fn value<'f>(fields: &'f str, name: &str) -> Option<&'f str> {
    let mut fields = fields.split_whitespace();
    fields.find_map(|field| {
        let (this, value) = field.split_once('=').unwrap_or((field, "true"));
        (this == name).then_some(value)
    })
}

const fn spot(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { x, y, z }
}

fn place(text: &str) -> Result<BlockPos, Fault> {
    let numbers: Result<Vec<i32>, _> = text.split(',').map(str::parse).collect();
    match numbers.as_deref() {
        Ok(&[x, y, z]) => Ok(spot(x, y, z)),
        _ => Err(sdk::Error::msg(format!("{text} is no x,y,z")).into()),
    }
}
