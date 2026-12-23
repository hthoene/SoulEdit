//! The operations an expression is compiled to.

/// How many numbers an evaluation keeps: a power of two, so that a place never lies outside.
pub const REGISTERS: usize = 1024;

/// The place of a number while an expression runs.
pub type Register = u16;

/// The numbers while an expression runs.
pub type Registers = [f64; REGISTERS];

/// The place of a register in [`Registers`].
pub const fn place(register: Register) -> usize {
    register as usize % REGISTERS
}

/// One operation.
#[derive(Clone, Copy, Debug)]
pub struct Op {
    /// What it does.
    pub code: Code,
    /// The number of the function for [`Code::Call`] and [`Code::CallTwo`].
    pub function: u8,
    /// Where the result goes, or the operation a jump goes to.
    pub to: Register,
    /// The first value, or the first of several one after the other.
    pub a: Register,
    /// The second value.
    pub b: Register,
}

/// What an operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Copies a number.
    Move,
    /// `-a`
    Negate,
    /// `!a`
    Not,
    /// `~a`
    Complement,
    /// `a!`
    Factorial,
    /// 1 if a number counts as true, else 0.
    Truth,
    /// `a + b`
    Add,
    /// `a - b`
    Subtract,
    /// `a * b`
    Multiply,
    /// `a / b`
    Divide,
    /// `a % b`
    Remainder,
    /// `a ^ b`
    Power,
    /// `a << b`
    Left,
    /// `a >> b`
    Right,
    /// `a < b`
    Less,
    /// `a <= b`
    LessOrEqual,
    /// `a == b`
    Equal,
    /// `a != b`
    Unequal,
    /// `a ~= b`
    Near,
    /// The larger number.
    Max,
    /// The smaller number.
    Min,
    /// A function of one number.
    Call,
    /// A function of two numbers.
    CallTwo,
    /// Goes on somewhere else.
    Jump,
    /// Goes on somewhere else if `a` is not true.
    JumpUnless,
    /// Counts a pass of a loop in `a`, which has `b` operations.
    Pass,
    /// Ends with the value `a`.
    Return,
    /// `random()`
    Random,
    /// `randint(a)`
    RandomBelow,
    /// `perlin`, with its values from `a` on.
    Perlin,
    /// `voronoi`, with its values from `a` on.
    Voronoi,
    /// `ridgedmulti`, with its values from `a` on.
    Ridged,
    /// `query`, with its values from `a` on. Puts what it found in place of the last two.
    Query,
    /// `queryRel`, in the same way.
    QueryRelative,
    /// `queryAbs`, in the same way.
    QueryAbsolute,
    /// `megabuf(a)`
    Load,
    /// `megabuf(a, b)`
    Store,
    /// `closest`, with its values from `a` on.
    Closest,
    /// `gmegabuf(a)`
    LoadShared,
    /// `gmegabuf(a, b)`
    StoreShared,
    /// `gclosest`, with its values from `a` on.
    ClosestShared,
}

impl Code {
    /// Whether it puts a number into `to` and nothing else.
    pub const fn has_result(self) -> bool {
        !matches!(
            self,
            Self::Jump | Self::JumpUnless | Self::Pass | Self::Return
        )
    }
}

/// Above 0 is true.
pub fn truth(value: f64) -> f64 {
    f64::from(u8::from(value > 0.0))
}

/// The result of an operation that only depends on its two values.
#[inline(always)]
#[allow(
    clippy::inline_always,
    reason = "makes one jump out of this `match` and the one around its call"
)]
#[allow(clippy::float_cmp, reason = "`==` and `!=` are exact, `~=` is not")]
pub fn compute(op: Op, a: f64, b: f64) -> f64 {
    let is = |condition: bool| f64::from(u8::from(condition));
    match op.code {
        Code::Move => a,
        Code::Negate => -a,
        Code::Not => 1.0 - truth(a),
        Code::Complement => f64::from(!integer(a)),
        Code::Factorial => factorial(a),
        Code::Truth => truth(a),
        Code::Add => a + b,
        Code::Subtract => a - b,
        Code::Multiply => a * b,
        Code::Divide => a / b,
        Code::Remainder => a % b,
        Code::Power => a.powf(b),
        Code::Left => f64::from(integer(a).wrapping_shl(integer(b).cast_unsigned())),
        Code::Right => f64::from(integer(a).wrapping_shr(integer(b).cast_unsigned())),
        Code::Less => is(a < b),
        Code::LessOrEqual => is(a <= b),
        Code::Equal => is(a == b),
        Code::Unequal => is(a != b),
        Code::Near => is((a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0) || a == b),
        // Unlike the methods of `f64`, both hand on what is no number.
        Code::Max => {
            if a > b || a.is_nan() {
                a
            } else {
                b
            }
        }
        Code::Min => {
            if a < b || a.is_nan() {
                a
            } else {
                b
            }
        }
        Code::Call => super::functions::one(op.function)(a),
        Code::CallTwo => super::functions::two(op.function)(a, b),
        _ => f64::NAN,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
const fn integer(value: f64) -> i32 {
    value as i32
}

/// The factorial of the whole part; of a number below 0 there is none.
fn factorial(value: f64) -> f64 {
    if value.is_nan() || value < 0.0 {
        return f64::NAN;
    }
    let mut product = 1.0;
    let mut factor = 2.0;
    while factor <= value && product < f64::INFINITY {
        product *= factor;
        factor += 1.0;
    }
    product
}
