//! Block states: the server's numbers, their names, properties and facts, sets of states, and how
//! states turn and mirror.

mod colors;
mod id;
mod matching;
mod measured;
mod old_numbers;
mod table;
mod turn;

pub use colors::{BlockColors, Color, Wanted};
pub use id::{StateId, StateSet};
pub use matching::{CHOICES, Matching};
pub use measured::{Look, Measured, TableFault};
pub use old_numbers::OldNumbers;
pub use table::{
    Block, BlockId, DataVersion, Fact, Property, StateError, StateInfo, StateTable,
    StateTableBuilder, TableError,
};
pub use turn::{Axis, Direction, Turn};
