//! What the next click with a brush would do, made out before it.

use souledit_core::common::pos::BlockPos;
use souledit_core::trace::Sight;

use super::{Brush, Purpose, Question, Stroked, Viewing, above, choosing, paint, plugin, viewing};
use crate::session::{Aim, Binding, Loaded, Preview};
use crate::{Call, Failure, Host, NewEdit};

/// A brush whose next click somebody watches.
#[derive(Debug)]
pub struct Aimed {
    /// `None` if nobody can say where it works.
    viewing: Option<Viewing>,
    sight: Option<Sight>,
    /// Whether another direction of the view changes what it does, even at the same target.
    pub follows_view: bool,
}

/// What the next click does.
#[derive(Debug)]
pub enum Planned {
    /// Nothing, as nothing is aimed at.
    Nothing,
    /// Something that nobody can show, here.
    Target(BlockPos),
    /// What a plugin says about its brush, here.
    Ask(Box<Question<Option<NewEdit>>>, BlockPos),
    /// This edit, here.
    Edit(Box<NewEdit>, BlockPos),
}

impl Aimed {
    /// No brush.
    pub const NOTHING: Self = Self {
        viewing: None,
        sight: None,
        follows_view: false,
    };

    /// Whether it still looks at the same block, and this block is still the same. Asks the server
    /// only for this one view.
    pub fn is_same(&self, host: &dyn Host) -> bool {
        self.viewing.as_ref().and_then(|v| v.sight(host)) == self.sight
    }

    /// Makes out where a brush works and what the next click does there, as [`stroke`](super::stroke)
    /// does it.
    pub fn new(call: &Call<'_>, brush: &'static Brush, binding: &Binding) -> (Self, Planned) {
        let follows_view = brush.follows_view || matches!(binding.target, Aim::Pitch | Aim::Height);
        let Ok((viewing, mut context)) = viewing(call, binding) else {
            return (Self::NOTHING, Planned::Nothing);
        };
        let sight = viewing.sight(call.host);
        let aimed = Self {
            viewing: Some(viewing),
            sight,
            follows_view,
        };
        let Some(sight) = sight else {
            return (aimed, Planned::Nothing);
        };
        let sight = above(call, sight, binding.target_offset);
        context.clicked = sight.state.or(context.clicked);
        let forgets = matches!(binding.loaded, Some(Loaded::Object(..))) || brush.uses_points;
        let is_unknown = binding.preview != Preview::Blocks
            || forgets && call.host.is_sneaking()
            || choosing::is_missing(binding)
            || match binding.loaded {
                Some(Loaded::Pending(_)) => true,
                Some(_) => false,
                None => brush.loads.is_some(),
            };
        let planned = if is_unknown {
            None
        } else {
            // What is wrong the click tells.
            plan(call, brush, binding, (sight, context)).ok().flatten()
        };
        (aimed, planned.unwrap_or(Planned::Target(sight.at)))
    }
}

/// What a click does, `None` if nobody can show it.
fn plan(
    call: &Call<'_>,
    brush: &'static Brush,
    binding: &Binding,
    (sight, context): (Sight, souledit_core::common::context::Context),
) -> Result<Option<Planned>, Failure> {
    let world = call.host.world();
    let world = world.ok_or_else(|| soulkit::message::Message::new("common.players-only"))?;
    call.clicks(sight.at);
    let own = (binding, Purpose::Rehearsal);
    let stroked = paint(call, (brush, brush.stroke), own, (sight, world), context)?;
    if let Some(used) = stroked.asks {
        let click = plugin::Click::new(call, (brush, &used), binding, sight);
        let then = move |host: &dyn Host, reply| {
            let edit = click.go_on(host, reply, Purpose::Rehearsal, shown);
            edit.ok().flatten().flatten()
        };
        let then = Box::new(then);
        let question = Box::new(Question { used, then });
        return Ok(Some(Planned::Ask(question, sight.at)));
    }
    let edit = shown(call, stroked)?;
    Ok(edit.map(|edit| Planned::Edit(Box::new(edit), sight.at)))
}

/// The edit of a click if it is one that only changes blocks.
fn shown(call: &Call<'_>, stroked: Stroked) -> Result<Option<NewEdit>, Failure> {
    if !call.take_missing().is_empty() {
        // The click fetches them.
        return Ok(None);
    }
    if stroked.reads.is_some() || stroked.entities.is_some() || !stroked.commands.is_empty() {
        return Ok(None);
    }
    let edit = stroked.edit;
    let edit = edit.map(|(region, operation)| call.placed_click_edit(region, operation));
    edit.transpose()
}
