//! The functions that only calculate.

use super::op::Code;

type One = fn(f64) -> f64;
type Two = fn(f64, f64) -> f64;

/// Functions of one number.
const ONE: &[(&str, One)] = &[
    ("abs", f64::abs),
    ("acos", f64::acos),
    ("asin", f64::asin),
    ("atan", f64::atan),
    ("cbrt", f64::cbrt),
    ("ceil", f64::ceil),
    ("cos", f64::cos),
    ("cosh", f64::cosh),
    ("exp", f64::exp),
    ("floor", f64::floor),
    ("ln", f64::ln),
    ("log", f64::ln),
    ("log10", f64::log10),
    ("rint", f64::round_ties_even),
    // A half goes up, also below 0.
    ("round", |value| (value + 0.5).floor()),
    ("sin", f64::sin),
    ("sinh", f64::sinh),
    ("sqrt", f64::sqrt),
    ("tan", f64::tan),
    ("tanh", f64::tanh),
];

/// Functions of two numbers.
const TWO: &[(&str, Two)] = &[("atan2", f64::atan2)];

/// A function that only calculates.
#[derive(Clone, Copy, Debug)]
pub struct Function {
    /// Its name.
    pub name: &'static str,
    /// The operation that calls it.
    pub code: Code,
    /// Its number for the operation.
    pub number: u8,
}

/// The function of a name.
pub fn find(name: &str) -> Option<Function> {
    let place = |place: usize| u8::try_from(place).ok();
    if let Some(at) = ONE.iter().position(|(own, _)| *own == name) {
        return Some(Function {
            name: ONE[at].0,
            code: Code::Call,
            number: place(at)?,
        });
    }
    let at = TWO.iter().position(|(own, _)| *own == name)?;
    Some(Function {
        name: TWO[at].0,
        code: Code::CallTwo,
        number: place(at)?,
    })
}

/// The function of one number with a number from [`find`].
pub fn one(number: u8) -> One {
    ONE.get(usize::from(number)).map_or(f64::abs, |own| own.1)
}

/// The function of two numbers with a number from [`find`].
pub fn two(number: u8) -> Two {
    TWO.get(usize::from(number)).map_or(f64::atan2, |own| own.1)
}
