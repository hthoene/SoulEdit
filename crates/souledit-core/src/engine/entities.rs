//! The entities of an edit: found and removed before its blocks change, added after that.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use super::compute::guarded;
use super::memory::{Memory, Permit};
use super::plan::ChunkArea;
use super::{Allowed, EntityChange, EntityTruth, Failure, Forbidden, RecordError, Recorder};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::BlockSet;
use crate::op::{EntityOperation, Within};
use crate::world::{Entity, WorldAccess, WorldError};

/// Entities that a step adds at most: the server takes some 15 µs for a full one.
const ADDED_AT_ONCE: usize = 64;

/// What an edit does with entities, and how far it is.
#[derive(Debug)]
pub(super) struct EntityWork {
    /// Away while a job works with it.
    operation: Option<Box<dyn EntityOperation>>,
    within: Within,
    waits_for_search: bool,
    asks_who_went: bool,
    /// Whether entities may be created.
    may_create: bool,
    /// The chunks in which it looks for entities. Those that are loaded are known only then.
    chunks: Option<Chunks>,
    phase: Phase,
    /// Entities it has removed or added.
    pub changed: u64,
    /// Entities it may not remove or add.
    pub left_out: u64,
    /// For the entities it has found.
    permit: Option<Permit>,
}

#[derive(Debug)]
enum Chunks {
    All(ChunkArea),
    Loaded(Vec<ChunkPos>),
}

#[derive(Debug)]
enum Phase {
    /// Reads the entities of one chunk after another.
    Look {
        next: u64,
        found: Vec<Entity>,
    },
    /// Ready for the job that shows the entities to the operation before its search, or that job
    /// is under way.
    Show(Vec<Entity>),
    /// The search goes on.
    Search,
    /// Ready for the job that finds out what to remove or to add, or that job is under way.
    Plan {
        change: EntityChange,
        found: Vec<Entity>,
    },
    /// Removes or adds them.
    Change {
        change: EntityChange,
        left: VecDeque<Entity>,
        /// What differs from what the recorder knows.
        truths: Vec<EntityTruth>,
        /// Those that were removed, as they were then.
        went: Vec<Entity>,
    },
    /// Ready for the job that records the truths, or that job is under way.
    Correct {
        change: EntityChange,
        truths: Vec<EntityTruth>,
        went: Vec<Entity>,
    },
    /// The blocks change.
    Blocks,
    Over,
}

/// A job for the entities of an edit.
#[derive(Debug)]
pub(super) struct EntityJob {
    operation: Box<dyn EntityOperation>,
    pub recorder: Option<Box<dyn Recorder>>,
    allowed: Option<Arc<dyn Allowed>>,
    forbidden: Option<Arc<Forbidden>>,
    change: EntityChange,
    task: Task,
    may_create: bool,
    left_out: u64,
}

#[derive(Debug)]
enum Task {
    /// Gets those that were found.
    Show(Vec<Entity>),
    /// Gets those that were found and leaves those to remove or to add.
    Plan {
        within: Option<Vec<Entity>>,
        entities: Vec<Entity>,
    },
    Correct {
        truths: Vec<EntityTruth>,
        went: Vec<Entity>,
    },
}

impl Chunks {
    fn len(&self) -> u64 {
        match self {
            Self::All(area) => area.len(),
            Self::Loaded(chunks) => chunks.len() as u64,
        }
    }

    fn get(&self, number: u64) -> Option<ChunkPos> {
        match self {
            Self::All(area) => (number < area.len()).then(|| area.chunk(number)),
            Self::Loaded(chunks) => chunks.get(usize::try_from(number).ok()?).copied(),
        }
    }
}

impl EntityWork {
    pub fn new(operation: Box<dyn EntityOperation>, may_create: bool) -> Self {
        let within = operation.within();
        let waits_for_search = operation.waits_for_search();
        Self {
            waits_for_search,
            asks_who_went: operation.asks_who_went(),
            may_create,
            operation: Some(operation),
            within,
            chunks: match within {
                Within::Blocks(bounds) => Some(Chunks::All(ChunkArea::of(&bounds))),
                Within::Loaded(_) | Within::Nowhere => None,
            },
            phase: if within == Within::Nowhere {
                if waits_for_search {
                    Phase::Search
                } else {
                    Phase::Plan {
                        change: EntityChange::Removed,
                        found: Vec::new(),
                    }
                }
            } else {
                Phase::Look {
                    next: 0,
                    found: Vec::new(),
                }
            },
            changed: 0,
            left_out: 0,
            permit: None,
        }
    }

    /// Whether the blocks may change now.
    pub const fn lets_blocks_change(&self) -> bool {
        matches!(self.phase, Phase::Blocks)
    }

    /// Whether a search may go on now.
    pub const fn lets_search(&self) -> bool {
        matches!(self.phase, Phase::Search | Phase::Blocks)
    }

    /// The search is over; if it is not one to wait for, nothing changes.
    pub fn search_is_done(&mut self) {
        if matches!(self.phase, Phase::Search) {
            self.phase = Phase::Plan {
                change: EntityChange::Removed,
                found: Vec::new(),
            };
        }
    }

    pub const fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over)
    }

    /// Whether later edits have to leave the entities of a chunk alone.
    pub fn holds(&self, chunk: ChunkPos) -> bool {
        let bounds = match self.within {
            Within::Blocks(bounds) | Within::Loaded(bounds) => bounds,
            Within::Nowhere => return false,
        };
        !self.is_over() && ChunkArea::of(&bounds).contains(chunk)
    }

    /// Whether the next step is one on the world's thread.
    pub const fn has_step(&self) -> bool {
        matches!(self.phase, Phase::Look { .. } | Phase::Change { .. })
    }

    /// The chunk that this step needs, if it is known already.
    pub fn next_chunk(&self) -> Option<ChunkPos> {
        match &self.phase {
            Phase::Look { next, .. } => self.chunks.as_ref()?.get(*next),
            Phase::Change { left, .. } => left.front().map(Entity::chunk),
            _ => None,
        }
    }

    /// The chunks it needs next, in this order. One may come several times.
    pub fn next_chunks(&self) -> Box<dyn Iterator<Item = ChunkPos> + '_> {
        match (&self.phase, &self.chunks) {
            (Phase::Look { next, .. }, Some(Chunks::All(area))) => {
                Box::new((*next..area.len()).map(|number| area.chunk(number)))
            }
            (Phase::Change { left, .. }, _) => Box::new(left.iter().map(Entity::chunk)),
            _ => Box::new(std::iter::empty()),
        }
    }

    /// All blocks are written.
    pub fn blocks_are_done(&mut self) {
        self.phase = Phase::Plan {
            change: EntityChange::Added,
            found: Vec::new(),
        };
    }

    /// Nothing more is removed or added. The history learns what was not done.
    pub fn end(&mut self) {
        self.phase = match std::mem::replace(&mut self.phase, Phase::Over) {
            Phase::Change {
                change,
                left,
                mut truths,
                went,
            } => {
                truths.extend(
                    left.iter()
                        .map(|entity| EntityTruth::Untouched(entity.uuid)),
                );
                Phase::Correct {
                    change,
                    truths,
                    went,
                }
            }
            phase @ Phase::Correct { .. } => phase,
            // What a job plans that is under way does not come to be.
            phase @ (Phase::Show(_) | Phase::Plan { .. }) if self.operation.is_none() => phase,
            _ => Phase::Over,
        };
    }

    /// A step on the world's thread. `missing` are the chunks that will not come. If one is not
    /// loaded, the step can be repeated once it is.
    pub fn step(
        &mut self,
        world: &mut impl WorldAccess,
        memory: &Arc<Memory>,
        missing: &HashSet<ChunkPos>,
    ) -> Result<(), WorldError> {
        match &mut self.phase {
            Phase::Look { next, found } => {
                let (bounds, only_loaded) = match self.within {
                    Within::Blocks(bounds) => (bounds, false),
                    Within::Loaded(bounds) => (bounds, true),
                    Within::Nowhere => return Ok(()),
                };
                let chunks = self.chunks.get_or_insert_with(|| {
                    let area = ChunkArea::of(&bounds);
                    let mut loaded = world.loaded_chunks();
                    loaded.retain(|&chunk| area.contains(chunk));
                    Chunks::Loaded(loaded)
                });
                if let Some(chunk) = chunks.get(*next)
                    && !missing.contains(&chunk)
                {
                    match world.entities(chunk) {
                        Ok(entities) => {
                            let before = found.len();
                            found.extend(within(entities, &bounds));
                            let bytes = found[before..].iter().map(Entity::bytes).sum();
                            let permit = self.permit.get_or_insert_with(|| memory.take(0));
                            permit.add(bytes);
                        }
                        Err(WorldError::NotLoaded(_)) if only_loaded => {}
                        Err(error) => return Err(error),
                    }
                }
                *next += 1;
                if *next >= chunks.len() {
                    let found = std::mem::take(found);
                    self.phase = if self.waits_for_search {
                        Phase::Show(found)
                    } else {
                        Phase::Plan {
                            change: EntityChange::Removed,
                            found,
                        }
                    };
                }
            }
            Phase::Change {
                change,
                left,
                truths,
                went,
            } => {
                let chunk = left.front().map(Entity::chunk);
                let of_chunk = left.iter().take_while(|e| Some(e.chunk()) == chunk);
                let count = match change {
                    // Each step reads the whole chunk again.
                    EntityChange::Removed => of_chunk.count(),
                    EntityChange::Added => of_chunk.take(ADDED_AT_ONCE).count(),
                };
                let entities: Vec<_> = left.drain(..count).collect();
                let answers = change_some(*change, world, &entities);
                let (mut again, mut result) = (Vec::new(), Ok(()));
                for (planned, answer) in entities.into_iter().zip(answers) {
                    let truth = match answer {
                        Err(WorldError::NotLoaded(chunk)) if missing.contains(&chunk) => {
                            Some(EntityTruth::Untouched(planned.uuid))
                        }
                        Err(error) => {
                            again.push(planned);
                            result = Err(error);
                            continue;
                        }
                        Ok(truth) => truth,
                    };
                    self.changed += u64::from(matches!(truth, None | Some(EntityTruth::Was(_))));
                    if self.asks_who_went && *change == EntityChange::Removed {
                        went.extend(match &truth {
                            None => Some(planned),
                            Some(EntityTruth::Was(was)) => Some(was.clone()),
                            Some(_) => None,
                        });
                    }
                    truths.extend(truth);
                }
                for entity in again.into_iter().rev() {
                    left.push_front(entity);
                }
                result?;
                if left.is_empty() {
                    self.phase = Phase::Correct {
                        change: *change,
                        truths: std::mem::take(truths),
                        went: std::mem::take(went),
                    };
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The next job, if it is time for one. An edit without history has no recorder.
    pub fn job(
        &mut self,
        recorder: &mut Option<Box<dyn Recorder>>,
        allowed: Option<&Arc<dyn Allowed>>,
        forbidden: Option<&Arc<Forbidden>>,
    ) -> Option<EntityJob> {
        if !matches!(
            self.phase,
            Phase::Show(_) | Phase::Plan { .. } | Phase::Correct { .. }
        ) {
            return None;
        }
        let operation = self.operation.take()?;
        let (change, task) = match &mut self.phase {
            Phase::Show(found) => (EntityChange::Removed, Task::Show(std::mem::take(found))),
            Phase::Correct {
                change,
                truths,
                went,
            } => {
                let (truths, went) = (std::mem::take(truths), std::mem::take(went));
                (*change, Task::Correct { truths, went })
            }
            Phase::Plan { change, found } => {
                let is_look = *change == EntityChange::Removed
                    && self.within != Within::Nowhere
                    && !self.waits_for_search;
                let task = Task::Plan {
                    within: is_look.then(|| std::mem::take(found)),
                    entities: Vec::new(),
                };
                (*change, task)
            }
            _ => return None,
        };
        Some(EntityJob {
            operation,
            recorder: recorder.take(),
            allowed: allowed.cloned(),
            forbidden: forbidden.cloned(),
            change,
            task,
            may_create: self.may_create,
            left_out: 0,
        })
    }

    /// Takes a job back, without its recorder.
    pub fn done(&mut self, job: EntityJob, is_ending: bool) {
        self.operation = Some(job.operation);
        self.left_out += job.left_out;
        let change = job.change;
        let next = match change {
            EntityChange::Removed => Phase::Blocks,
            EntityChange::Added => Phase::Over,
        };
        self.phase = match job.task {
            Task::Show(_) => Phase::Search,
            Task::Plan { mut entities, .. } if !entities.is_empty() => {
                // Those of a chunk one after another, so that few are needed at a time.
                entities.sort_by_key(|entity| {
                    let ChunkPos { x, z } = entity.chunk();
                    (x, z)
                });
                Phase::Change {
                    change,
                    left: entities.into(),
                    truths: Vec::new(),
                    went: Vec::new(),
                }
            }
            _ => next,
        };
        if is_ending {
            self.end();
        }
    }
}

/// Removes or adds entities and answers for each what the recorder does not know yet.
fn change_some(
    change: EntityChange,
    world: &mut impl WorldAccess,
    entities: &[Entity],
) -> Vec<Result<Option<EntityTruth>, WorldError>> {
    match change {
        EntityChange::Removed => {
            let truth = |(entity, was): (&Entity, Result<Option<Entity>, _>)| {
                Ok(match was? {
                    Some(was) => (was != *entity).then_some(EntityTruth::Was(was)),
                    None => Some(EntityTruth::Gone(entity.uuid)),
                })
            };
            let answers = world.remove_entities(entities);
            entities.iter().zip(answers).map(truth).collect()
        }
        EntityChange::Added => {
            let truth = |(entity, is_added): (&Entity, Result<bool, _>)| {
                Ok((!is_added?).then_some(EntityTruth::Untouched(entity.uuid)))
            };
            let answers = world.add_entities(entities);
            entities.iter().zip(answers).map(truth).collect()
        }
    }
}

fn within(entities: Vec<Entity>, bounds: &BlockBox) -> impl Iterator<Item = Entity> {
    let is_within = |entity: &Entity| bounds.contains(entity.block());
    entities.into_iter().filter(is_within)
}

impl EntityJob {
    pub fn run(mut self) -> (Self, Result<(), Failure>) {
        let result = guarded(|| self.work()).and_then(|result| result.map_err(Failure::Record));
        if result.is_err()
            && let Task::Plan { entities, .. } = &mut self.task
        {
            entities.clear();
        }
        (self, result)
    }

    fn work(&mut self) -> Result<(), RecordError> {
        match &mut self.task {
            Task::Show(found) => self.operation.found(std::mem::take(found)),
            Task::Plan { within, entities } => {
                if let Some(found) = within.take() {
                    self.operation.found(found);
                }
                *entities = match self.change {
                    EntityChange::Removed => self.operation.removed()?,
                    EntityChange::Added if !self.may_create && self.operation.creates() => {
                        Vec::new()
                    }
                    EntityChange::Added => self.operation.added()?,
                };
                let mut ids = HashSet::new();
                entities.retain(|entity| ids.insert(entity.uuid));
                if let Some(allowed) = self.allowed.as_deref() {
                    let before = entities.len();
                    let goes = self.change == EntityChange::Removed;
                    entities.retain(|entity| {
                        is_allowed(allowed, entity) && (!goes || allowed.may_remove(entity))
                    });
                    self.left_out = (before - entities.len()) as u64;
                }
                if self.change == EntityChange::Added
                    && let Some(forbidden) = self.forbidden.as_deref()
                {
                    let before = entities.len();
                    entities.retain(|entity| !forbidden.is_carried_by(entity));
                    self.left_out += (before - entities.len()) as u64;
                }
                if let Some(recorder) = &mut self.recorder
                    && !entities.is_empty()
                {
                    recorder.record_entities(self.change, entities)?;
                    recorder.flush()?;
                }
            }
            Task::Correct { truths, went } => {
                if let Some(recorder) = &mut self.recorder
                    && !truths.is_empty()
                {
                    recorder.correct_entities(self.change, truths)?;
                    recorder.flush()?;
                }
                if !went.is_empty() {
                    self.operation.went(std::mem::take(went));
                }
            }
        }
        Ok(())
    }
}

fn is_allowed(allowed: &dyn Allowed, entity: &Entity) -> bool {
    let block = entity.block();
    let mut set = BlockSet::EMPTY;
    set.insert(block.index());
    allowed.retain(block.section(), &mut set);
    !set.is_empty()
}
