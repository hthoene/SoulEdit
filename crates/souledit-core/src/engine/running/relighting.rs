//! An edit that changes no blocks and has the light of its chunks computed anew.

use std::ops::Range;

use super::Running;
use crate::common::pos::ChunkPos;
use crate::world::{WorldAccess, WorldError};

impl Running {
    /// The numbers of the chunks whose light is still to be asked for, if that is what it does.
    pub(super) fn light(&self) -> Option<Range<u64>> {
        self.updates.as_ref()?.light()
    }

    /// These chunks.
    pub(super) fn next_to_light(&self) -> Option<Box<dyn Iterator<Item = ChunkPos> + '_>> {
        let work = self.updates.as_ref()?;
        let chunks = work.light()?.map(|number| self.plan.chunk(number));
        Some(Box::new(chunks.filter(|&chunk| work.lights(chunk))))
    }

    /// Asks for the light of the next chunk once it is loaded.
    pub fn relight(&mut self, world: &mut impl WorldAccess) -> Result<(), WorldError> {
        let Some(numbers) = self.light() else {
            return Ok(());
        };
        let chunk = self.plan.chunk(numbers.start);
        let Some(work) = &mut self.updates else {
            return Ok(());
        };
        if work.lights(chunk) {
            if self.missing.contains(&chunk) {
                self.not_loaded.insert(chunk);
            } else if !world.is_loaded(chunk) {
                self.loads = true;
                self.waits_to_read = true;
                return Ok(());
            } else if world.relight(chunk)? {
                work.updated += 1;
            } else {
                // Some are done with the next slice.
                self.waits_to_read = true;
                return Ok(());
            }
        }
        work.skip_light(1);
        Ok(())
    }
}
