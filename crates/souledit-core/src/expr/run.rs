//! Runs expressions.

use std::fmt;

use super::compile::FIRST_CONSTANT;
use super::op::{Code, REGISTERS, Registers, compute, place};
use super::space::nearest;
use super::{ExprError, ExprErrorKind, Expression, MAX_REPEATS, MAX_STEPS, Memory, Space};
use crate::common::noise;
use crate::common::pos::BlockPos;
use crate::common::random::PositionRandom;
use crate::common::state::OldNumbers;
use crate::world::OldWorld;

/// What one worker needs to run an expression. It is made once and takes no more memory after
/// that, except for the numbers of `megabuf` when they are first used.
#[derive(Clone)]
pub struct Frame {
    registers: Box<Registers>,
    memory: Memory,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Frame")
    }
}

impl Frame {
    /// The values of the variables from outside after a run, in the order of their names.
    pub fn variables(&self) -> &[f64] {
        &self.registers[..]
    }
}

/// Where an expression runs.
#[derive(Debug)]
pub struct Place<'a> {
    /// The block it runs for.
    pub at: BlockPos,
    /// Where its random numbers come from.
    pub random: PositionRandom,
    /// The blocks it can ask for.
    pub world: Option<Surroundings<'a>>,
    /// The memory of the whole edit.
    pub shared: &'a mut Memory,
}

/// The blocks an expression can ask for.
#[derive(Clone, Copy)]
pub struct Surroundings<'a> {
    /// The world before the edit.
    pub old: &'a dyn OldWorld,
    /// The coordinates of the expression.
    pub space: &'a Space,
    /// The old numbers of the blocks.
    pub numbers: &'a OldNumbers,
    /// How many blocks away it may look: the reach of the expression.
    pub reach: u32,
}

impl fmt::Debug for Surroundings<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Surroundings")
            .field("space", self.space)
            .field("reach", &self.reach)
            .finish_non_exhaustive()
    }
}

impl Surroundings<'_> {
    /// The old numbers of a block.
    fn look(&self, from: BlockPos, at: BlockPos) -> Result<[i16; 2], ExprErrorKind> {
        let away = [(from.x, at.x), (from.y, at.y), (from.z, at.z)];
        if away
            .iter()
            .any(|(from, at)| from.abs_diff(*at) > self.reach)
        {
            return Err(ExprErrorKind::TooFar);
        }
        // Above and below the world is air.
        let state = self.old.state(at);
        Ok(state.map_or([0; 2], |state| self.numbers.of(state)))
    }
}

/// The numbers of an expression that `random` gives out one after the other.
struct Dice {
    random: Option<PositionRandom>,
    thrown: i32,
}

impl Dice {
    /// A number from 0 up to but not including 1.
    fn throw(&mut self, place: &Place<'_>) -> f64 {
        let own = || PositionRandom::new(place.random.at(place.at));
        let random = self.random.get_or_insert_with(own);
        let bits = random.at(BlockPos::new(self.thrown, 0, 0));
        self.thrown = self.thrown.wrapping_add(1);
        #[allow(clippy::cast_precision_loss, reason = "53 bits fit")]
        let number = (bits >> 11) as f64;
        number / 9_007_199_254_740_992.0
    }
}

impl Expression {
    /// What a worker needs to run this expression.
    pub fn frame(&self) -> Frame {
        let mut registers = Box::new([0.0; REGISTERS]);
        let constants = registers.iter_mut().skip(FIRST_CONSTANT);
        for (place, constant) in constants.zip(&self.constants) {
            *place = *constant;
        }
        Frame {
            registers,
            memory: Memory::new(),
        }
    }

    /// Runs the expression with these values of the variables from outside, in the order of their
    /// names. `frame` is one of its own.
    pub fn run(
        &self,
        frame: &mut Frame,
        variables: &[f64],
        at: &mut Place<'_>,
    ) -> Result<f64, ExprError> {
        let Frame { registers, memory } = frame;
        let r = &mut **registers;
        r[..self.variables.len()].copy_from_slice(&self.variables);
        r[..variables.len()].copy_from_slice(variables);
        memory.clear();
        let mut dice = Dice {
            random: None,
            thrown: 0,
        };
        let mut steps = 0_u32;
        let mut next = 0;
        while let Some(&op) = self.ops.get(next) {
            let (a, b) = (r[place(op.a)], r[place(op.b)]);
            let row = place(op.a);
            next += 1;
            let result = match op.code {
                Code::Jump => {
                    next = usize::from(op.to);
                    continue;
                }
                Code::JumpUnless => {
                    if a > 0.0 {
                        continue;
                    }
                    next = usize::from(op.to);
                    continue;
                }
                Code::Return => return Ok(a),
                Code::Pass => {
                    r[row] = a + 1.0;
                    if r[row] > f64::from(MAX_REPEATS) {
                        return Err(self.error(next - 1, ExprErrorKind::TooManyRepeats));
                    }
                    steps += u32::from(op.b);
                    if steps > MAX_STEPS {
                        return Err(self.error(next - 1, ExprErrorKind::TooManySteps));
                    }
                    continue;
                }
                Code::Random => Ok(dice.throw(at)),
                Code::RandomBelow => Ok((dice.throw(at) * a.trunc().max(0.0)).floor()),
                Code::Perlin | Code::Voronoi | Code::Ridged => {
                    noise(op.code, &r[row..], &mut steps)
                }
                Code::Query | Code::QueryRelative | Code::QueryAbsolute => {
                    query(op.code, &mut r[row..], at)
                }
                Code::Load => memory.load(a).map_err(Into::into),
                Code::Store => memory.store(a, b).map(|()| b).map_err(Into::into),
                Code::Closest => closest(memory, &r[row..], &mut steps),
                Code::LoadShared => at.shared.load(a).map_err(Into::into),
                Code::StoreShared => at.shared.store(a, b).map(|()| b).map_err(Into::into),
                Code::ClosestShared => closest(at.shared, &r[row..], &mut steps),
                _ => {
                    r[place(op.to)] = compute(op, a, b);
                    continue;
                }
            };
            match result {
                Ok(result) => r[place(op.to)] = result,
                Err(kind) => return Err(self.error(next - 1, kind)),
            }
        }
        Ok(0.0)
    }
}

type Outcome = Result<f64, ExprErrorKind>;

fn count_steps(steps: &mut u32, more: u32) -> Result<(), ExprErrorKind> {
    *steps = steps.saturating_add(more);
    if *steps > MAX_STEPS {
        return Err(ExprErrorKind::TooManySteps);
    }
    Ok(())
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast to a smaller number stops at its limits"
)]
const fn whole(value: f64) -> u32 {
    value as u32
}

#[inline(never)]
fn noise(code: Code, values: &[f64], steps: &mut u32) -> Outcome {
    let &[seed, x, y, z, frequency, octaves, persistence, ..] = values else {
        return Ok(f64::NAN);
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast to a smaller number stops at its limits"
    )]
    let random = PositionRandom::new((seed as i64).cast_unsigned());
    let at = [x, y, z].map(|v| v * frequency);
    if code == Code::Voronoi {
        return Ok(noise::voronoi(random, at));
    }
    let octaves = whole(octaves).clamp(1, noise::MAX_OCTAVES);
    count_steps(steps, octaves)?;
    Ok(if code == Code::Perlin {
        noise::perlin(random, at, octaves, persistence)
    } else {
        noise::ridged(random, at, octaves)
    })
}

#[inline(never)]
fn query(code: Code, values: &mut [f64], place: &Place<'_>) -> Outcome {
    let ([x, y, z, wanted_kind, wanted_data, ..], Some(world)) = (values, &place.world) else {
        return Ok(0.0);
    };
    let at = [*x, *y, *z];
    let found = if at.iter().all(|v| v.is_finite()) {
        let at = match code {
            Code::Query => world.space.block(at),
            Code::QueryRelative => world.space.step(place.at, at),
            _ => nearest(at),
        };
        world.look(place.at, at)?
    } else {
        [OldNumbers::NONE; 2]
    };
    let [kind, data] = found.map(f64::from);
    #[allow(clippy::float_cmp, reason = "whole numbers")]
    let fits = |wanted: f64, found: f64| wanted.trunc() == -1.0 || wanted.trunc() == found;
    let matches = fits(*wanted_kind, kind) && fits(*wanted_data, data);
    *wanted_kind = kind;
    *wanted_data = data;
    Ok(f64::from(u8::from(matches)))
}

#[inline(never)]
fn closest(memory: &Memory, values: &[f64], steps: &mut u32) -> Outcome {
    let &[x, y, z, index, count, stride, ..] = values else {
        return Ok(-1.0);
    };
    let count = whole(count);
    count_steps(steps, count)?;
    Ok(memory.closest([x, y, z], index, count, stride)?)
}
