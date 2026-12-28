//! What other plugins send and get, from and to the types without a server.

use souledit_api::{self as api, clipboard};
use souledit_commands::foreign::{
    About, CopyRequest, EditRequest, Ended, Ending, Entered, Keeper, Kind, Part, Pasting, Placed,
    Plugin, Refused, Source, Status, Step,
};
use souledit_core::common::pos::{BlockPos, SectionPos};
use souledit_core::common::state::Axis;
use souledit_core::foreign::Filled;
use soulkit::message::Message;
use soulkit::selection::Area;
use soulkit_api::{Fault, Reason, Taken};
use soulkit_server::Texts;
use soulkit_server::api::area;
use soulkit_server::sdk::{Error, ErrorCode, Uuid};

/// A mistake of the calling plugin in this field.
pub fn wrong(field: &str, what: &str) -> Fault {
    Error::new(
        ErrorCode::InvalidArgument,
        format!("the field {field}: {what}"),
    )
    .into()
}

/// The edit that is asked for.
pub fn request(edit: api::Edit) -> Result<EditRequest, Fault> {
    let keeper = edit.history.as_ref().map(|whose| match whose {
        api::Whose::Player => Keeper::Player,
        api::Whose::Nobody => Keeper::Nobody,
        _ => Keeper::Plugin,
    });
    Ok(EditRequest {
        id: edit.id.to_u128(),
        player: edit.player.map(Uuid::to_u128),
        protect: edit.protect,
        pay: edit.pay,
        limit: edit.limit,
        keeper,
        tell: edit.tell.then_some(true),
        step: step(edit)?,
    })
}

/// What a click with a brush of another plugin does, or what is wrong with the answer.
pub fn painted(edit: api::Edit) -> Result<Step, String> {
    let given = [
        ("player", edit.player.is_some()),
        ("protect", edit.protect.is_some()),
        ("pay", edit.pay.is_some()),
        ("limit", edit.limit.is_some()),
        ("history", edit.history.is_some()),
        ("tell", edit.tell),
    ];
    if let Some((field, _)) = given.into_iter().find(|&(_, is_given)| is_given) {
        return Err(format!("{field}: it means nothing for a brush"));
    }
    step(edit).map_err(|fault| fault.to_string())
}

/// What an edit does.
fn step(edit: api::Edit) -> Result<Step, Fault> {
    let given = [
        ("area", edit.area.is_some()),
        ("pattern", edit.pattern.is_some()),
        ("mask", edit.mask.is_some()),
        ("clipboard", edit.clipboard.is_some()),
        ("world", edit.world.is_some()),
        ("at", edit.at.is_some()),
        ("flip", edit.flip.is_some()),
        ("turn", edit.turn.is_some()),
        ("air", edit.air.is_some()),
        ("entities", edit.entities.is_some()),
        ("biomes", edit.biomes.is_some()),
        ("sections", edit.sections.is_some()),
    ];
    let (needed, others): (&[&str], &[&str]) = match edit.r#do {
        api::Step::Paste => (
            &["clipboard", "world", "at"],
            &["flip", "turn", "air", "entities", "biomes", "mask"],
        ),
        api::Step::Blocks => (&["world", "sections"], &[]),
        // Other words have not come this far.
        _ => (&["area", "pattern"], &["mask", "clipboard"]),
    };
    let what = edit.r#do.word();
    for (field, is_given) in given {
        if is_given && !needed.contains(&field) && !others.contains(&field) {
            return Err(wrong(field, &format!("it means nothing for {what}")));
        }
        if !is_given && needed.contains(&field) {
            return Err(wrong(field, &format!("{what} needs it")));
        }
    }
    let missing = |field| wrong(field, "it is missing");
    Ok(match edit.r#do {
        api::Step::Paste => Step::Paste(Pasting {
            clipboard: edit.clipboard.ok_or_else(|| missing("clipboard"))?,
            world: edit.world.ok_or_else(|| missing("world"))?,
            at: block(edit.at.ok_or_else(|| missing("at"))?),
            flip: edit.flip.map(|axis| match axis {
                api::Axis::Y => Axis::Y,
                api::Axis::Z => Axis::Z,
                _ => Axis::X,
            }),
            turn: edit.turn.unwrap_or(0.0),
            air: edit.air.unwrap_or(true),
            entities: edit.entities.unwrap_or(false),
            biomes: edit.biomes.unwrap_or(false),
            mask: edit.mask,
        }),
        api::Step::Blocks => Step::Blocks {
            world: edit.world.ok_or_else(|| missing("world"))?,
            sections: sections(edit.sections.ok_or_else(|| missing("sections"))?),
        },
        _ => {
            let shape = edit.area.ok_or_else(|| missing("area"))?;
            let (world, area) = place(&shape)?;
            Step::Set {
                world,
                area,
                pattern: edit.pattern.ok_or_else(|| missing("pattern"))?,
                mask: edit.mask,
                clipboard: edit.clipboard,
            }
        }
    })
}

fn place(shape: &api::Shape) -> Result<(String, Area), Fault> {
    let (world, area) = area(shape).ok_or_else(|| wrong("area", "nobody knows this shape"))?;
    Ok((world.to_owned(), area))
}

/// A block as the core knows it.
pub const fn block(at: api::sdk::BlockPos) -> BlockPos {
    BlockPos::new(at.x, at.y, at.z)
}

const fn sent(at: BlockPos) -> api::sdk::BlockPos {
    let BlockPos { x, y, z } = at;
    api::sdk::BlockPos { x, y, z }
}

/// Sections that a plugin sends.
pub fn sections(sections: Vec<clipboard::Placed>) -> Vec<Placed> {
    let sections = sections.into_iter().map(|placed| {
        let (palette, blocks) = placed.section.into_raw();
        let at = SectionPos::new(placed.at.x, placed.at.y, placed.at.z);
        (at, Filled { palette, blocks })
    });
    sections.collect()
}

/// Sections that a plugin gets.
pub fn part(part: Part) -> Result<clipboard::Part, Fault> {
    let sections = part.sections.into_iter().map(|(at, filled)| {
        let section = api::Section::from_raw(filled.palette, filled.blocks);
        let section = section.map_err(Error::from)?;
        let at = sent(BlockPos::new(at.x, at.y, at.z));
        Ok(clipboard::Placed { at, section })
    });
    let sections: Result<Vec<_>, Fault> = sections.collect();
    Ok(clipboard::Part::new(sections?, part.next))
}

/// The size of a clipboard that a plugin wants.
pub fn size(size: api::sdk::BlockPos) -> Result<[u32; 3], Fault> {
    let side = |side: i32| {
        let side = u32::try_from(side).ok().filter(|&side| side > 0);
        side.ok_or_else(|| wrong("size", "each side is at least 1"))
    };
    Ok([side(size.x)?, side(size.y)?, side(size.z)?])
}

/// What is known of a clipboard.
pub fn about(about: About) -> clipboard::About {
    let side = |side: u32| i32::try_from(side).unwrap_or(i32::MAX);
    let [x, y, z] = about.size.map(side);
    let size = api::sdk::BlockPos { x, y, z };
    let mut sent = clipboard::About::new(about.name, size, sent(about.origin));
    sent.blocks = about.blocks;
    sent.entities = about.entities;
    sent.open = about.is_open;
    sent
}

/// Where a schematic comes from.
pub fn source(file: Option<String>, bytes: Option<api::Bytes>) -> Result<Source, Fault> {
    match (file, bytes) {
        (Some(file), None) => Ok(Source::File(file)),
        (None, Some(bytes)) => Ok(Source::Bytes(bytes.0)),
        (None, None) => Err(wrong("file", "either this or bytes has to be there")),
        (Some(_), Some(_)) => Err(wrong("bytes", "either this or file, not both")),
    }
}

/// What a plugin wants to copy.
pub fn copy(copy: clipboard::Copy) -> Result<CopyRequest, Fault> {
    let (world, area) = place(&copy.area)?;
    Ok(CopyRequest {
        name: copy.name,
        world,
        area,
        origin: copy.origin.map(block),
        mask: copy.mask,
        entities: copy.entities,
        biomes: copy.biomes,
    })
}

/// `SoulEdit` has not started yet.
pub fn not_ready() -> soulkit_api::Refused {
    soulkit_api::Refused::new(Reason::Stopping, "SoulEdit has not started yet")
}

/// Why an order or a text is not taken.
pub fn fault(texts: &Texts, refused: &Refused) -> Fault {
    let because = |reason, text: String| soulkit_api::Refused::new(reason, text);
    if let Refused::InPart(number, why) = refused {
        return match fault(texts, why) {
            Fault::Refused(mut refused) => {
                refused.text = format!("steps[{number}]: {}", refused.text);
                refused.into()
            }
            Fault::Failed(error) => {
                let text = error.message().unwrap_or("it cannot be done");
                Error::new(error.code(), format!("steps[{number}]: {text}")).into()
            }
            other => other,
        };
    }
    let refused = match refused {
        Refused::NeedsPlayer(field) => return wrong(field, "this needs a player"),
        Refused::Wrong(field, what) => return wrong(field, what),
        Refused::NotFound(what) => soulkit_api::Refused::not_found(what),
        Refused::Limit(what, most) => {
            let refused = because(Reason::Limit, what.clone());
            match most {
                Some(most) => refused.with("limit", *most),
                None => refused,
            }
        }
        Refused::Closed => because(
            Reason::Closed,
            "nothing more can be put into this clipboard".to_owned(),
        ),
        Refused::BadFile(why) => {
            because(Reason::Unreadable, texts.plain(why)).with("field", "file".to_owned())
        }
        Refused::InPart(_, why) => return fault(texts, why),
        Refused::Failed(what) => return Error::msg(what.clone()).into(),
        Refused::BadArea(why) => return wrong("area", &texts.plain(why)),
        Refused::NotLoaded(world) => because(
            Reason::NotLoaded,
            format!("the world {world} is not loaded"),
        ),
        Refused::Unreadable { kind, at, what } => {
            let field = kind.field();
            let count = |chars: usize| u64::try_from(chars).unwrap_or(u64::MAX);
            because(
                Reason::Unreadable,
                format!("the {field} cannot be read: {}", texts.plain(what)),
            )
            .with("field", field.to_owned())
            .with("at", count(at.start))
            .with("length", count(at.len()))
        }
        Refused::Offline => because(Reason::Offline, "the player is not in the game".to_owned()),
        Refused::Loading => because(
            Reason::Busy,
            texts.plain(&Message::new("common.player-loading")),
        ),
        Refused::TooMany(most) => because(
            Reason::Limit,
            format!("{most} orders are open, more may not be"),
        )
        .with("limit", u64::try_from(*most).unwrap_or(u64::MAX)),
        Refused::Stopping => because(Reason::Stopping, "SoulEdit is about to stop".to_owned()),
    };
    refused.into()
}

/// How far an order of this plugin is.
pub fn progress(texts: &Texts, by: &Plugin, status: Status) -> api::Progress {
    match status {
        Status::Waiting => api::Progress::new(api::State::Waiting, 0, [0, 0]),
        Status::Running {
            changed,
            done,
            chunks,
        } => api::Progress::new(api::State::Running, changed, [done, chunks]),
        Status::Ended(ended) => api::Progress::ended(done(texts, by, ended)),
    }
}

/// What the call for an order answers.
pub fn taken(texts: &Texts, by: &Plugin, entered: Entered) -> Taken<api::Done> {
    let end = match entered {
        Entered::Taken { .. } => None,
        Entered::Known(status) => progress(texts, by, status).end,
    };
    Taken { end }
}

/// The end of an order, as the event tells it.
pub fn done(texts: &Texts, by: &Plugin, ended: Ended) -> api::Done {
    let kind = match ended.kind {
        Kind::Set => api::Kind::Set,
        Kind::Paste => api::Kind::Paste,
        Kind::Blocks => api::Kind::Blocks,
        Kind::Copy => api::Kind::Copy,
        Kind::Load => api::Kind::Load,
        Kind::Save => api::Kind::Save,
        Kind::Undo => api::Kind::Undo,
        Kind::Redo => api::Kind::Redo,
    };
    let (end, text) = match ended.end {
        Ending::Done => {
            let remarks = ended.found.remarks.iter().map(|remark| texts.plain(remark));
            let remarks: Vec<_> = remarks.collect();
            let text = (!remarks.is_empty()).then(|| remarks.join(" "));
            (api::End::Done, text)
        }
        Ending::Cancelled => (api::End::Cancelled, None),
        Ending::Limit => (api::End::Limit, None),
        Ending::Stopped => (api::End::Stopped, None),
        Ending::Failed(why) => (api::End::Failed, Some(texts.plain(&why))),
    };
    let mut done = api::Done::new(Uuid::from_u128(ended.id), by.id().to_owned(), kind, end);
    done.player = ended.player.map(Uuid::from_u128);
    done.text = text;
    done.changed = ended.changed;
    done.left_out = ended.left_out;
    done.unpaid = ended.unpaid;
    done.not_loaded = ended.not_loaded;
    done.took_ms = ended.took_ms;
    done.clipboard = ended.found.clipboard.map(about);
    done.file = ended.found.file;
    done
}
