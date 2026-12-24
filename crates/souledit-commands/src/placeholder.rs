//! The placeholders `%souledit_…%`: what other plugins show of a player's work.
//!
//! A new one is a line in [`ALL`]. They are read from any thread, also in a tick, so none looks at
//! the world or waits for an edit.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::SelectionKind;

use crate::exchange::selected;
use crate::limits::{Limit, UNLIMITED};
use crate::session::{Session, Slot};
use crate::{Host, RunningEdit, State};

/// Round shapes in a box of at most so many blocks are counted at once, which takes some
/// microseconds. Larger ones can take milliseconds.
const QUICK: u64 = 1 << 18;

/// Whose placeholder is asked for.
#[derive(Clone, Copy)]
#[expect(missing_debug_implementations, reason = "it holds a server")]
pub struct Asked<'a> {
    /// The server for the player.
    pub host: &'a dyn Host,
    /// The settings.
    pub state: &'a State,
    /// The session of the player; `None` for nobody and until its file is read.
    pub slot: Option<&'a Arc<Slot>>,
    /// Does something in the background.
    pub later: &'a dyn Fn(Box<dyn FnOnce() + Send>),
}

/// One of the placeholders.
#[derive(Clone, Copy, Debug)]
pub struct Placeholder {
    /// Its name behind `souledit_`.
    pub name: &'static str,
    /// A value it can have.
    pub example: &'static str,
    /// What it tells, for the reference.
    pub about: &'static str,
    /// `None` where nothing can be said.
    read: fn(&Asked<'_>) -> Option<String>,
}

const fn new(
    name: &'static str,
    example: &'static str,
    about: &'static str,
    read: fn(&Asked<'_>) -> Option<String>,
) -> Placeholder {
    Placeholder {
        name,
        example,
        about,
        read,
    }
}

/// Before the name of a limit.
pub const LIMIT: &str = "limit_";

/// All but the limits.
pub const ALL: &[Placeholder] = &[
    new(
        "selection_shape",
        "cuboid",
        "The shape of the selection, as `//sel` names it.",
        |asked| {
            let world = asked.world()?;
            asked.session(|session| Some(session.selections.get(&world)?.kind().name().to_owned()))
        },
    ),
    new(
        "selection_size",
        "10x5x8",
        "How far it reaches along x, y and z.",
        |asked| Some(size(&asked.measured()?.bounds)),
    ),
    new(
        "selection_width",
        "10",
        "How far it reaches along x.",
        |asked| Some(asked.measured()?.bounds.size()[0].to_string()),
    ),
    new(
        "selection_height",
        "5",
        "How far it reaches along y.",
        |asked| Some(asked.measured()?.bounds.size()[1].to_string()),
    ),
    new(
        "selection_length",
        "8",
        "How far it reaches along z.",
        |asked| Some(asked.measured()?.bounds.size()[2].to_string()),
    ),
    new(
        "selection_volume",
        "400",
        "How many blocks are selected. Large round shapes are counted in the background when \
         somebody first asks; it is empty until then.",
        |asked| Some(asked.measured()?.volume?.to_string()),
    ),
    new(
        "selection",
        "cuboid minecraft:overworld 0,64,0 9,68,7",
        "The selection for other plugins, see the \
         [specification](specification.md#63-for-other-plugins).",
        |asked| {
            let world = asked.world()?;
            asked.session(|session| Some(selected(&session.selections, &world)?.to_string()))
        },
    ),
    new(
        "world",
        "minecraft:the_nether",
        "The world chosen with `//world`; empty without one.",
        |asked| asked.session(|session| session.world.clone()),
    ),
    new(
        "edit_progress",
        "42",
        "How far the running edit is, in percent. While it only reads, how far that is.",
        |asked| Some(asked.edit()?.percent.to_string()),
    ),
    new(
        "edit_changed",
        "1250000",
        "The blocks it has changed so far.",
        |asked| Some(asked.edit()?.changed.to_string()),
    ),
    new(
        "edit_seconds",
        "3",
        "The seconds since it has begun.",
        |asked| Some(asked.edit()?.seconds.to_string()),
    ),
    new(
        "edit_speed",
        "416666",
        "The blocks it has changed per second on average.",
        |asked| {
            let edit = asked.edit()?;
            Some((edit.changed / edit.seconds.max(1)).to_string())
        },
    ),
    new(
        "edits_waiting",
        "2",
        "How many edits of the player wait behind the running one.",
        |asked| Some(asked.host.waiting(asked.slot?.sender()).to_string()),
    ),
    new(
        "last_changed",
        "21504",
        "The blocks changed by the player's last edit, undo or redo that has changed any.",
        |asked| Some(asked.slot?.last_changed().to_string()),
    ),
    new(
        "clipboard_size",
        "12x4x12",
        "How large the clipboard is along x, y and z, as it is turned now.",
        |asked| {
            let held = asked.session(|session| session.clipboard().cloned())?;
            Some(size(&held.bounds_at(BlockPos::new(0, 0, 0))))
        },
    ),
    new(
        "clipboard_volume",
        "310",
        "How many blocks it has.",
        |asked| {
            let held = asked.session(|session| session.clipboard().cloned())?;
            Some(held.clipboard.content().ok()?.blocks().to_string())
        },
    ),
    new("fast", "true", "Whether `//fast` is on.", |asked| {
        asked.session(|session| Some(session.fast.to_string()))
    }),
    new(
        "superpickaxe",
        "false",
        "Whether the super pickaxe is on.",
        |asked| asked.session(|session| Some(session.pickaxe.is_on.to_string())),
    ),
    new(
        "server_running",
        "3",
        "How many edits run on the server, of all players.",
        |asked| Some(asked.host.activity().running.len().to_string()),
    ),
    new(
        "server_waiting",
        "1",
        "How many edits wait on the server.",
        |asked| Some(asked.host.activity().waiting.to_string()),
    ),
    new(
        "server_speed",
        "2400000",
        "The blocks all edits change per second.",
        |asked| Some(asked.host.activity().blocks_per_second.to_string()),
    ),
];

/// The value of the placeholder with this name, given without `souledit_`: empty where nothing can
/// be said, `None` for one that does not exist.
pub fn read(name: &str, asked: &Asked<'_>) -> Option<String> {
    let value = if let Some(limit) = name.strip_prefix(LIMIT) {
        let limit = Limit::by_short_name(limit)?;
        asked.limit(limit)
    } else {
        let placeholder = ALL.iter().find(|one| one.name == name)?;
        (placeholder.read)(asked)
    };
    Some(value.unwrap_or_default())
}

/// How large a selection is.
#[derive(Clone, Debug)]
pub struct Measured {
    world: String,
    /// [`Selections::version`](crate::session::Selections::version) at that time.
    version: u64,
    bounds: BlockBox,
    /// `None` while it is counted.
    volume: Option<u64>,
}

impl Asked<'_> {
    fn session<T>(&self, read: impl FnOnce(&Session) -> Option<T>) -> Option<T> {
        self.slot?.with(read)
    }

    /// The world the commands of the player work in.
    fn world(&self) -> Option<String> {
        let chosen = self.session(|session| session.world.clone());
        chosen.or_else(|| self.host.world())
    }

    fn edit(&self) -> Option<RunningEdit> {
        self.host.edit_of(self.slot?.sender())
    }

    /// As [`Call::change_limit`](crate::Call::change_limit) for the blocks of an edit; -1 for none.
    fn limit(&self, limit: Limit) -> Option<String> {
        let own = self.slot?.with(|session| session.change_limit);
        let own = own.filter(|_| limit == Limit::Changes);
        let groups = self.state.settings().limits.of(|node| self.host.may(node));
        Some(match groups.get(limit).min(own.unwrap_or(UNLIMITED)) {
            UNLIMITED => "-1".to_owned(),
            value => value.to_string(),
        })
    }

    /// How large the selection is, measured once after each change.
    fn measured(&self) -> Option<Measured> {
        let (slot, world) = (self.slot?, self.world()?);
        let version = slot.with(|session| session.selections.version());
        let is_current = |known: &Measured| known.version == version && known.world == world;
        if let Some(known) = slot.measured().clone().filter(is_current) {
            return Some(known);
        }
        let selection = self.session(|session| session.selections.get(&world).cloned())?;
        let (kind, shape) = (selection.kind(), selection.region().ok()?);
        let bounds = shape.bounds();
        let is_slow = matches!(
            kind,
            SelectionKind::Ellipsoid | SelectionKind::Sphere | SelectionKind::Convex
        );
        let is_quick = !is_slow || bounds.volume() <= QUICK;
        let measured = Measured {
            world,
            version,
            bounds,
            volume: is_quick.then(|| shape.volume()),
        };
        *slot.measured() = Some(measured.clone());
        if !is_quick {
            let slot = Arc::clone(slot);
            (self.later)(Box::new(move || {
                let volume = shape.volume();
                let mut now = slot.measured();
                let is_same = |now: &&mut Measured| now.version == version && now.bounds == bounds;
                if let Some(now) = now.as_mut().filter(is_same) {
                    now.volume = Some(volume);
                }
            }));
        }
        Some(measured)
    }
}

fn size(bounds: &BlockBox) -> String {
    let [x, y, z] = bounds.size();
    format!("{x}x{y}x{z}")
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::testing::Server;
    use crate::{Activity, session::Sender};

    type Jobs = RefCell<Vec<Box<dyn FnOnce() + Send>>>;

    fn ask(server: &Server, jobs: &Jobs, name: &str) -> Option<String> {
        let slot = server.state.sessions.ready(server.sender);
        let asked = Asked {
            host: server,
            state: &server.state,
            slot: slot.as_ref(),
            later: &|job| jobs.borrow_mut().push(job),
        };
        read(name, &asked)
    }

    #[test]
    fn a_player_reads_their_own_values() {
        let mut server = Server::new("placeholders");
        let jobs = Jobs::default();
        let check = |server: &Server, expected: &[(&str, &str)]| {
            for (name, expected) in expected {
                let value = ask(server, &jobs, name);
                assert_eq!(value.as_deref(), Some(*expected), "{name}");
            }
        };
        assert_eq!(ask(&server, &jobs, "colour"), None);
        assert_eq!(ask(&server, &jobs, "limit_colour"), None);
        check(
            &server,
            &[
                ("selection_size", ""),
                ("selection_volume", ""),
                ("clipboard_size", ""),
                ("edit_progress", ""),
                ("edits_waiting", "0"),
                ("last_changed", "0"),
                ("fast", "false"),
                ("limit_changes", "-1"),
                ("limit_history_days", "7"),
                ("server_running", "0"),
            ],
        );

        server.type_line("//pos1 0,0,0");
        server.type_line("//pos2 9,4,-7");
        server.type_line("//limit 20");
        server.denied.push(crate::limits::UNRESTRICTED);
        server.waiting = 2;
        let edit = |whose, changed| RunningEdit {
            whose,
            name: None,
            world: String::new(),
            is_reading: false,
            percent: 42,
            changed,
            seconds: 2,
        };
        server.activity = Activity {
            running: vec![edit(Sender::Console, 7), edit(server.sender, 9)],
            ..Activity::default()
        };
        check(
            &server,
            &[
                ("selection_shape", "cuboid"),
                ("selection_size", "10x5x8"),
                ("selection_height", "5"),
                ("selection_volume", "400"),
                ("edit_progress", "42"),
                ("edit_changed", "9"),
                ("edit_speed", "4"),
                ("edits_waiting", "2"),
                ("limit_changes", "20"),
                ("limit_brush_radius", "6"),
                ("server_running", "2"),
            ],
        );
    }

    #[test]
    fn a_large_round_selection_is_counted_beside_whoever_asks() {
        let server = Server::new("placeholders-volume");
        let jobs = Jobs::default();
        for line in ["//sel sphere", "//pos1 0,0,0", "//pos2 2,0,0"] {
            server.type_line(line);
        }
        assert_eq!(ask(&server, &jobs, "selection_volume").unwrap(), "81");
        server.type_line("//pos2 99,0,0");
        for _ in 0..2 {
            assert_eq!(ask(&server, &jobs, "selection_volume").unwrap(), "");
        }
        assert_eq!(ask(&server, &jobs, "selection_width").unwrap(), "199");
        assert_eq!(jobs.borrow().len(), 1);
        jobs.take().into_iter().for_each(|job| job());
        let volume = ask(&server, &jobs, "selection_volume").unwrap();
        assert!(
            (4_000_000..4_200_000).contains(&volume.parse().unwrap()),
            "{volume}"
        );
    }
}
