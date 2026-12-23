//! A world in memory with a clock and workers under the test's control. For tests and benchmarks
//! only.

mod executor;
mod states;
mod world;

pub use executor::{SimClock, SimExecutor};
pub use states::states;
pub use world::SimWorld;
