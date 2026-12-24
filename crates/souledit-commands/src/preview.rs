//! What a player sees of the next click with a brush: when it has to be made out anew, and which
//! false blocks the client has.

use std::collections::HashSet;
use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use soulkit::command::caller::View;

use crate::brush::rehearsing::{Aimed, Planned};
use crate::brush::{self, Question};
use crate::click::hand_with;
use crate::run::prepare;
use crate::session::{Preview, Sender, shows_preview};
use crate::settings::Settings;
use crate::{Hand, Host, NewEdit, State};

/// Follows where a player aims.
#[derive(Debug, Default)]
pub struct Watch {
    seen: Option<Seen>,
}

#[derive(Debug)]
struct Seen {
    around: Around,
    /// Only if it matters.
    view: Option<View>,
    aimed: Aimed,
}

/// What a click depends on besides the view.
#[derive(Debug)]
struct Around {
    world: Option<String>,
    at: Option<BlockPos>,
    is_sneaking: bool,
    held: [Option<String>; 2],
    /// Of the session.
    version: u64,
    settings: Arc<Settings>,
    /// How many edits of the world are over.
    edits: u64,
}

impl PartialEq for Around {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
            && self.edits == other.edits
            && self.at == other.at
            && self.is_sneaking == other.is_sneaking
            && self.world == other.world
            && self.held == other.held
            && Arc::ptr_eq(&self.settings, &other.settings)
    }
}

/// What a look has found.
#[derive(Debug)]
pub enum Next {
    /// No brush of the player shows anything any more.
    Off,
    /// Everything is as before.
    Same,
    /// Nothing is to be seen.
    Nothing,
    /// This block.
    Target(BlockPos),
    /// What a plugin says, or this block until it does.
    Ask(Box<Question<Option<NewEdit>>>, BlockPos),
    /// What this edit changes, or this block if nobody can say.
    Edit(Box<NewEdit>, BlockPos),
}

impl Watch {
    /// Looks once. `edits` is another number after each edit of the player's world.
    pub fn look(
        &mut self,
        sender: Sender,
        state: &Arc<State>,
        edits: u64,
        host: &dyn Host,
    ) -> Next {
        let slot = state.sessions.get(sender);
        if !slot.is_ready() || !slot.with(crate::session::Session::expects_previews) {
            return Next::Off;
        }
        let mut around = Around {
            world: host.world(),
            at: host.position(),
            is_sneaking: host.is_sneaking(),
            held: [Hand::Main, Hand::Off].map(|hand| host.held(hand)),
            version: slot.version(),
            settings: state.settings(),
            edits,
        };
        if let Some(seen) = &self.seen
            && seen.around == around
            && (seen.view.is_none() || seen.view == host.view())
            && seen.aimed.is_same(host)
        {
            return Next::Same;
        }
        let (aimed, planned) = plan(&around.held, sender, state, host);
        // Perhaps the next click has got its random choices only now.
        around.version = slot.version();
        self.seen = Some(Seen {
            around,
            view: host.view().filter(|_| aimed.follows_view),
            aimed,
        });
        match planned {
            Planned::Nothing => Next::Nothing,
            Planned::Target(at) => Next::Target(at),
            Planned::Ask(question, at) => Next::Ask(question, at),
            Planned::Edit(edit, at) => Next::Edit(edit, at),
        }
    }

    /// The next look finds everything new.
    pub fn forget(&mut self) {
        self.seen = None;
    }
}

/// What the next click with what the player holds does.
fn plan(
    [main, off]: &[Option<String>; 2],
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> (Aimed, Planned) {
    let nothing = (Aimed::NOTHING, Planned::Nothing);
    let is_on = |session: &crate::session::Session, item: &str| {
        session.bindings.get(item).is_some_and(shows_preview)
    };
    let hands = (main.as_deref(), off.as_deref());
    let item = match hand_with(hands, is_on, sender, state, host) {
        Some(Hand::Main) => main.as_ref(),
        Some(Hand::Off) => off.as_ref(),
        None => None,
    };
    let Some(item) = item else {
        return nothing;
    };
    let slot = state.sessions.get(sender);
    let binding = slot.with(|session| {
        let whole = session.bindings.get(item)?;
        Some(whole.side(whole.is_secondary_set).clone())
    });
    let Some(mut binding) = binding else {
        return nothing;
    };
    let Some(brush) = brush::find(&binding.brush, state) else {
        return nothing;
    };
    if binding.preview == Preview::Blocks {
        let seed = binding.seed.unwrap_or_else(|| {
            let seed = host.seed();
            slot.change(|session| {
                if let Some(whole) = session.bindings.get_mut(item) {
                    let is_secondary = whole.is_secondary_set;
                    whole.side_mut(is_secondary).seed = Some(seed);
                }
            });
            seed
        });
        host.set_seed(seed);
        binding.seed = Some(seed);
    }
    // Who may not use the brush sees nothing.
    match prepare(&brush.command, &binding.line, sender, state, host) {
        Ok(call) => Aimed::new(&call, brush, &binding),
        Err(_) => nothing,
    }
}

/// The false blocks that a client has instead of those of the world.
#[derive(Debug, Default)]
pub struct Picture {
    /// All that shall be seen.
    wanted: Vec<BlockPos>,
    /// Those that are: not where the player is, who would be stuck.
    shown: HashSet<BlockPos>,
}

/// What a client has to be told so that it sees the next picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The false block comes here.
    pub show: Vec<BlockPos>,
    /// That of the world comes back here.
    pub restore: Vec<BlockPos>,
}

impl Picture {
    /// Another picture. `anew`: the client may have got blocks of the world in place of false ones.
    pub fn draw(&mut self, wanted: Vec<BlockPos>, body: &BlockBox, anew: bool) -> Changes {
        self.wanted = wanted;
        let before = if anew {
            std::mem::take(&mut self.shown)
        } else {
            HashSet::new()
        };
        let mut changes = self.stand(body);
        let gone = before.difference(&self.shown).copied();
        changes.restore.extend(gone);
        changes
    }

    /// The same picture, but the player is here now.
    pub fn stand(&mut self, body: &BlockBox) -> Changes {
        let wanted = self.wanted.iter().copied();
        let next: HashSet<_> = wanted.filter(|&at| !body.contains(at)).collect();
        let changes = Changes {
            show: next.difference(&self.shown).copied().collect(),
            restore: self.shown.difference(&next).copied().collect(),
        };
        self.shown = next;
        changes
    }

    /// The client has no false blocks any more, because it has another world.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Where the client has false blocks.
    pub fn shown(&self) -> impl Iterator<Item = BlockPos> + '_ {
        self.shown.iter().copied()
    }
}

/// The blocks in which a player is, or will be before the next look, with the feet here.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast stops at the ends of the world"
)]
pub fn body([x, y, z]: [f64; 3]) -> BlockBox {
    let corner = |x: f64, y: f64, z: f64| {
        let [x, y, z] = [x, y, z].map(|n| n.floor() as i32);
        BlockPos::new(x, y, z)
    };
    // The ground stays, or nobody would see what a brush does there.
    BlockBox::new(
        corner(x - 0.8, y + 0.01, z - 0.8),
        corner(x + 0.8, y + 2.3, z + 0.8),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: [f64; 3] = [100.0; 3];

    fn row(x: std::ops::Range<i32>) -> Vec<BlockPos> {
        x.map(|x| BlockPos::new(x, 64, 0)).collect()
    }

    /// Tells a client what has changed and checks that it sees the picture and nothing else false.
    #[track_caller]
    fn told(client: &mut HashSet<BlockPos>, changes: &Changes, picture: &Picture) {
        for at in &changes.restore {
            assert!(client.remove(at), "{at:?} is no false block");
        }
        client.extend(&changes.show);
        assert_eq!(*client, picture.shown().collect());
    }

    #[test]
    fn a_client_gets_only_what_differs_and_keeps_nothing_false() {
        let (mut picture, mut client) = (Picture::default(), HashSet::new());
        let changes = picture.draw(row(0..5), &body(FAR), false);
        assert_eq!((changes.show.len(), changes.restore.len()), (5, 0));
        told(&mut client, &changes, &picture);
        let changes = picture.draw(row(2..7), &body(FAR), false);
        assert_eq!((changes.show.len(), changes.restore.len()), (2, 2));
        told(&mut client, &changes, &picture);
        // The player walks into it, sees it anew there, and walks on.
        let inside = body([4.5, 63.5, 0.5]);
        told(&mut client, &picture.stand(&inside), &picture);
        assert_eq!(client.len(), 2);
        let mut changes = picture.draw(row(3..8), &inside, true);
        changes.show.sort_unstable_by_key(|at| at.x);
        assert_eq!(changes.show, row(6..8));
        assert_eq!(changes.restore, row(2..3));
        client.retain(|at| at.x != 6);
        told(&mut client, &changes, &picture);
        told(&mut client, &picture.stand(&body(FAR)), &picture);
        assert_eq!(client.len(), 5);
        told(
            &mut client,
            &picture.draw(Vec::new(), &body(FAR), false),
            &picture,
        );
        assert!(client.is_empty());
    }

    #[test]
    fn the_ground_under_a_player_is_seen_and_the_blocks_around_the_body_are_not() {
        let body = body([0.5, 64.0, 0.5]);
        assert!(!body.contains(BlockPos::new(0, 63, 0)));
        assert!(body.contains(BlockPos::new(0, 64, 0)) && body.contains(BlockPos::new(0, 65, 0)));
    }
}
