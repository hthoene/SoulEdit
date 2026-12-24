//! The transform of `//gtransform`: it moves every edit of a session, in one place, see
//! [`Call::new_edit`](crate::Call::new_edit).

#[cfg(test)]
mod tests;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::common::context::Captured;
use souledit_core::op::Operation;
use souledit_core::transform::TransformPlan;
use soulkit::command::Kind;
use soulkit::command::caller::WithOwn;
use soulkit::message::Message;

use crate::blocks::BlockTransform;
use crate::edit::Region;
use crate::{Call, Failure};

/// A transform as typed. It is read again for every edit, so that each has its own random choices.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct GlobalTransform {
    /// What was typed.
    pub text: String,
    /// What was there when it was set. It does not outlive the server; what is there at the edit
    /// counts then.
    #[serde(skip)]
    pub(crate) captured: Option<Captured>,
}

impl Call<'_> {
    /// The transform of the session for one edit. It turns and scales around the block of the click,
    /// without one around the place where the sender builds.
    pub(crate) fn global_transform(&self) -> Result<Option<TransformPlan>, Failure> {
        let transform = self
            .session
            .with(|session| session.global_transform.clone());
        let Some(GlobalTransform { text, captured }) = transform else {
            return Ok(None);
        };
        let mut context = self.context()?.apart();
        context.captured = self.captured(captured.as_ref(), &text)?;
        context.origin = self.clicked().or(context.origin);
        let caller = WithOwn {
            caller: self.host,
            own: self.host.own().within(context),
        };
        let plan = Kind::parse(&BlockTransform, &text, &caller).map_err(|fault| {
            let what = Message::new("transform.unusable");
            what.arg(&*text).arg(fault.what)
        })?;
        Ok(Some(plan))
    }

    /// Where an edit lands and its operation, as a transform moves them. Limits count what comes of it.
    pub(crate) fn moved(
        &self,
        region: Region,
        operation: Operation,
        plan: &TransformPlan,
    ) -> Result<(Region, Operation), Failure> {
        let bounds = region.shape.bounds();
        let by: f64 = plan.stretch().iter().product();
        if by > 1.0 {
            self.check_volume(stretched(bounds.volume(), by))?;
        }
        if operation.reach().in_order {
            return Err(Message::new("transform.in-order").into());
        }
        let target = self.inside(region.world, Arc::new(plan.target(&bounds)))?;
        let Some(heights) = self.host.heights(&target.world) else {
            return Err(Message::new("common.edit.world-gone")
                .arg(target.world)
                .into());
        };
        let operation = operation
            .relocated(plan, &heights)
            .map_err(|_| Message::new("transform.too-scattered"))?;
        let region = Region {
            outside: region.outside || target.outside,
            ..target
        };
        Ok((region, operation))
    }
}

/// How many blocks a number of them becomes.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "about right is enough, and a cast to a smaller number stops at its limits"
)]
fn stretched(volume: u64, by: f64) -> u64 {
    (volume as f64 * by).ceil() as u64
}
