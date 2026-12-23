//! What `//generate` and `//generatebiome` have in common.

use std::sync::Arc;

use souledit_core::expr::Formula;
use souledit_core::op::{ByNumber, Generate, Operation};
use souledit_core::pattern::Pattern;

use crate::expression::{Coordinates, fault};
use crate::{Answer, Call};

/// The variables with which a formula chooses the block, with what they start with.
pub type Chosen = [(&'static str, f64); 2];

/// What was typed.
#[derive(Debug)]
pub struct Given {
    /// The formula.
    pub expression: String,
    /// The coordinates it calculates with.
    pub coordinates: Coordinates,
    /// Whether only the outer layer is wanted.
    pub is_hollow: bool,
}

/// Puts a pattern on the blocks of the selection for which the formula is above 0.
pub fn generate(
    call: &Call<'_>,
    given: &Given,
    pattern: Box<dyn Pattern>,
    chosen: Option<Chosen>,
) -> Answer {
    let region = call.region()?;
    let selected = call
        .session
        .with(|session| session.selections.shape(&region.world))?;
    let origin = || call.placement(&region.world);
    let space = given.coordinates.space(&selected.bounds(), origin)?;
    let context = call.context()?;
    let variables = chosen.as_ref().map_or(&[][..], |chosen| chosen);
    let formula = Formula::parse(&given.expression, space, variables, context);
    let formula = formula.map_err(|error| fault(error).what)?;
    let by_number = chosen.filter(|chosen| chosen.iter().any(|(name, _)| formula.names(name)));
    let generate = Generate {
        shape: Arc::clone(&region.shape),
        is_hollow: given.is_hollow,
        pattern,
        by_number: by_number.map(|chosen| ByNumber {
            numbers: context.old_numbers(),
            start: chosen.map(|(_, start)| start),
            forbidden: context.forbidden.clone(),
        }),
        shared: Arc::clone(&context.shared),
        formula,
    };
    call.edit(region, Operation::Block(Box::new(generate)))
}
