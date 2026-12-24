//! What other plugins send and get, from and to the types without a server.

use souledit_api as api;
use souledit_commands::foreign::{
    EditRequest, Ended, Ending, Entered, Keeper, Kind, Plugin, Refused, Status, Step,
};
use soulkit_api::{Fault, Reason, Taken};
use soulkit_server::Texts;
use soulkit_server::api::area;
use soulkit_server::sdk::{Error, ErrorCode, Uuid};

/// A mistake of the calling plugin in this field.
fn wrong(field: &str, what: &str) -> Fault {
    Error::new(
        ErrorCode::InvalidArgument,
        format!("the field {field}: {what}"),
    )
    .into()
}

/// The edit that is asked for.
pub fn request(edit: api::Edit) -> Result<EditRequest, Fault> {
    let missing = |field| wrong(field, "an edit that sets blocks needs it");
    // There is one step so far, and other words have not come this far.
    let shape = edit.area.ok_or_else(|| missing("area"))?;
    let (world, area) = area(&shape).ok_or_else(|| wrong("area", "nobody knows this shape"))?;
    Ok(EditRequest {
        id: edit.id.to_u128(),
        step: Step::Set {
            world: world.to_owned(),
            area,
            pattern: edit.pattern.ok_or_else(|| missing("pattern"))?,
            mask: edit.mask,
        },
        player: edit.player.map(Uuid::to_u128),
        protect: edit.protect,
        limit: edit.limit,
        keeper: edit.history.map(|whose| match whose {
            api::Whose::Player => Keeper::Player,
            api::Whose::Nobody => Keeper::Nobody,
            _ => Keeper::Plugin,
        }),
        tell: edit.tell.then_some(true),
    })
}

/// `SoulEdit` has not started yet.
pub fn not_ready() -> soulkit_api::Refused {
    soulkit_api::Refused::new(Reason::Stopping, "SoulEdit has not started yet")
}

/// Why an order or a text is not taken.
pub fn fault(texts: &Texts, refused: &Refused) -> Fault {
    let because = |reason, text: String| soulkit_api::Refused::new(reason, text);
    let refused = match refused {
        Refused::NeedsPlayer(field) => return wrong(field, "this needs a player"),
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
        Kind::Undo => api::Kind::Undo,
        Kind::Redo => api::Kind::Redo,
    };
    let (end, text) = match ended.end {
        Ending::Done => (api::End::Done, None),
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
    done.not_loaded = ended.not_loaded;
    done.took_ms = ended.took_ms;
    done
}
