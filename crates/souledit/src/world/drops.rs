//! What blocks drop that are broken for a player.

use souledit_core::common::pos::ChunkPos;
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::{StateId, StateSet};
use soulkit_server::sdk::abi::item_stack;
use soulkit_server::sdk::{
    BlockPos, Ctx, ErrorCode, ItemStack, Key, Result, Uuid, Vec3, World, WorldHandle, raw,
};

/// How many of an item without such a component make a stack.
const STACK: u32 = 64;
/// Ticks until an item can be picked up, as for blocks broken by hand.
const PICKUP_DELAY: u32 = 10;

/// Items that lie where the blocks were, once these are gone.
#[derive(Debug, Default)]
pub struct Drops(Vec<Pile>);

/// All items of one kind; one place is enough for them.
#[derive(Debug)]
struct Pile {
    at: Vec3,
    stack: ItemStack,
    count: u32,
}

impl Drops {
    /// What the blocks that new content replaces drop, broken with what the player holds. Nothing
    /// changes yet. `with_data` are the states that may hold items.
    pub fn of(
        (ctx, world): (&Ctx<'_>, WorldHandle),
        chunk: ChunkPos,
        sections: &[SectionContent],
        breaker: Uuid,
        with_data: &StateSet,
    ) -> Result<Self> {
        let mut drops = Self::default();
        if World(world).game_rule("block_drops")? == "false" {
            return Ok(drops);
        }
        // Without a tool if the player has left meanwhile.
        let tool = ctx.player(breaker).slot("weapon.mainhand").ok();
        let tool = tool.as_ref().map_or(item_stack::EMPTY, ItemStack::handle);
        let owner = ctx.world(world);
        for section in sections {
            let at = chunk.section(section.y);
            for block in section
                .blocks
                .blocks_where(|state| state != StateId::KEEP)
                .iter()
            {
                let at = at.block(block);
                let pos = BlockPos {
                    x: at.x,
                    y: at.y,
                    z: at.z,
                };
                let rolled =
                    raw::values(|out| raw::blocks::drops(ctx, world, pos, tool, breaker, out))?;
                let rolled = rolled.into_iter().map(ItemStack::from_handle);
                let mut holds_contents = false;
                for stack in rolled {
                    holds_contents |= has_contents(&stack)?;
                    drops.add(pos, stack)?;
                }
                let old = StateId::new(owner.block(pos)?.0);
                if !holds_contents && old.is_some_and(|old| with_data.contains(old)) {
                    let inside = match owner.block_entity_at(pos).contents() {
                        Ok(inside) => inside,
                        // It holds no items.
                        Err(e) if e.code() == ErrorCode::NotFound => Vec::new(),
                        Err(e) => return Err(e),
                    };
                    for stack in inside {
                        drops.add(pos, stack)?;
                    }
                }
            }
        }
        Ok(drops)
    }

    fn add(&mut self, pos: BlockPos, stack: ItemStack) -> Result<()> {
        if stack.is_empty() {
            return Ok(());
        }
        let count = stack.count()?;
        for pile in &mut self.0 {
            if pile.stack.same(&stack)? {
                pile.count = pile.count.saturating_add(count);
                return Ok(());
            }
        }
        let [x, y, z] = [pos.x, pos.y, pos.z].map(f64::from);
        let at = Vec3 {
            x: x + 0.5,
            y: y + 0.25,
            z: z + 0.5,
        };
        self.0.push(Pile { at, stack, count });
        Ok(())
    }

    /// Puts the items into the world.
    pub fn fall(self, ctx: &Ctx<'_>, world: WorldHandle) -> Result<()> {
        let kind = Key::of("minecraft:item")?;
        for Pile { at, stack, count } in self.0 {
            let most = stack.component("minecraft:max_stack_size");
            let most = most.ok().and_then(|most| most.parse().ok());
            let most = most.unwrap_or(STACK).max(1);
            let mut left = count;
            while left > 0 {
                let part = left.min(most);
                stack.set_count(part)?;
                let item = stack.to_snbt()?;
                let nbt = format!("{{Item:{item},PickupDelay:{PICKUP_DELAY}s}}");
                ctx.world(world).spawn(kind, at, 0.0, 0.0, &nbt)?;
                left -= part;
            }
        }
        Ok(())
    }
}

/// Whether an item carries what was in its block, as a shulker box does.
fn has_contents(stack: &ItemStack) -> Result<bool> {
    match stack.component("minecraft:container") {
        Ok(contents) => Ok(contents != "[]"),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
