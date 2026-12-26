//! The masks of `//gmask` and `//gsmask`: they limit every edit of a session, in one place, see
//! [`Call::new_edit`](crate::Call::new_edit).

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use souledit_core::common::context::{Captured, Context};
use souledit_core::common::pos::SectionPos;
use souledit_core::common::section::BlockSet;
use souledit_core::common::shared::{self, Shared};
use souledit_core::engine::{End, Summary};
use souledit_core::mask::{Mask, MaskPlan};
use souledit_core::op::{Operation, Reach};
use souledit_core::world::{Later, OldWorld};
use soulkit::command::Kind;
use soulkit::command::caller::WithOwn;
use soulkit::message::{Message, Tone};

use crate::blocks::BlockMask;
use crate::brush::capture;
use crate::run::context_of;
use crate::{Answer, Call, Failure, Outcome};

/// What a session limits all of its edits to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct GlobalMasks {
    /// The blocks they may change.
    pub target: Option<GlobalMask>,
    /// The blocks they may place.
    pub source: Option<GlobalMask>,
}

/// A mask as typed. It is read again for every edit, so that each has its own random choices.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct GlobalMask {
    /// What was typed.
    pub text: String,
    /// What was there when it was set. It does not outlive the server; what is there at the edit
    /// counts then.
    #[serde(skip)]
    captured: Option<Captured>,
}

/// One of the two masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// `//gmask`: looks at the world before the edit.
    Target,
    /// `//gsmask`: looks at the blocks that are placed.
    Source,
}

impl Which {
    const fn command(self) -> &'static str {
        match self {
            Self::Target => "//gmask",
            Self::Source => "//gsmask",
        }
    }
}

impl GlobalMasks {
    const fn get(&self, which: Which) -> Option<&GlobalMask> {
        match which {
            Which::Target => self.target.as_ref(),
            Which::Source => self.source.as_ref(),
        }
    }

    /// The operation as these masks allow it, for somebody who does not type it themself. What they
    /// refer to is looked up at the edit.
    pub(crate) fn limit<E>(
        &self,
        mut operation: Operation,
        context: &Context,
        read: impl Fn(&str) -> Result<MaskPlan, E>,
    ) -> Result<Operation, E> {
        for which in [Which::Target, Which::Source] {
            if let Some(mask) = self.get(which) {
                let mask = Arc::from(read(&mask.text)?.into_mask(&context.states));
                operation = match which {
                    Which::Target => operation.masked(mask),
                    Which::Source => operation.placing(mask),
                };
            }
        }
        Ok(operation)
    }
}

/// Which global masks have kept blocks out of an edit.
#[derive(Debug, Default)]
pub struct KeptOut(Vec<(Which, String, Arc<AtomicBool>)>);

impl KeptOut {
    /// What is told if a global mask is the reason why an edit has changed nothing.
    pub fn told(&self, summary: &Summary) -> Option<Message> {
        if summary.end != End::Done || summary.changed > 0 || summary.left_out > 0 {
            return None;
        }
        let mut masks = self.0.iter();
        let (which, text, _) = masks.find(|(.., has_refused)| has_refused.load(Relaxed))?;
        let command = Message::typed(which.command());
        let told = Message::new(match which {
            Which::Target => "common.edit.global-mask.kept-out",
            Which::Source => "common.edit.global-mask.not-placed",
        });
        Some(told.arg(&**text).arg(command).tone(Tone::Error))
    }
}

/// A global mask in one edit. Notes when it refuses a block.
#[derive(Debug)]
struct Limit {
    mask: Box<dyn Mask>,
    has_refused: Arc<AtomicBool>,
    shared: Arc<Shared>,
}

impl Mask for Limit {
    fn reach(&self) -> Reach {
        self.mask.reach()
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        if self.has_refused.load(Relaxed) {
            return self.mask.retain(at, old, set);
        }
        let asked = set.clone();
        self.mask.retain(at, old, set);
        // Without an answer of another plugin nothing is refused yet.
        if *set != asked && !old.later().is_some_and(Later::is_asked) {
            self.has_refused.store(true, Relaxed);
        }
    }

    fn failure(&self) -> Option<&shared::Failure> {
        self.shared.failure()
    }
}

/// Sets or removes a mask of the session. Its text has been checked.
pub fn set(call: &Call<'_>, which: Which, text: Option<String>) -> Answer {
    let (set, removed) = match which {
        Which::Target => ("general.gmask.set", "general.gmask.removed"),
        Which::Source => ("general.gsmask.set", "general.gsmask.removed"),
    };
    let done = match &text {
        Some(text) => Message::new(set).arg(&**text),
        None => Message::new(removed),
    };
    let captured = text.as_deref().map(|text| capture(call, text));
    let captured = captured.transpose()?;
    let mask = text.map(|text| GlobalMask { text, captured });
    call.session.change(|session| match which {
        Which::Target => session.global_masks.target = mask,
        Which::Source => session.global_masks.source = mask,
    });
    Ok(Outcome::reply(done))
}

impl Call<'_> {
    /// The operation as the global masks of the session allow it.
    pub(crate) fn under_global_masks(
        &self,
        mut operation: Operation,
    ) -> Result<(Operation, KeptOut), Failure> {
        let mut kept_out = KeptOut::default();
        let masks = self.session.with(|session| {
            let masks = &session.global_masks;
            let is_set = masks.target.is_some() || masks.source.is_some();
            is_set.then(|| masks.clone())
        });
        let Some(masks) = masks else {
            return Ok((operation, kept_out));
        };
        let mut caller = WithOwn {
            caller: self.host,
            own: self.host.own().within(self.context()?.apart()),
        };
        for which in [Which::Target, Which::Source] {
            let Some(GlobalMask { text, captured }) = masks.get(which) else {
                continue;
            };
            let captured = self.captured(captured.as_ref(), text)?;
            if let Some(context) = &mut caller.own.context {
                context.captured = captured;
            }
            let plan = Kind::parse(&BlockMask, text, &caller).map_err(|fault| {
                let what = Message::new("common.edit.global-mask.unusable");
                what.arg(which.command()).arg(&**text).arg(fault.what)
            })?;
            let Context { states, shared, .. } = context_of(&caller)?;
            let has_refused = Arc::new(AtomicBool::new(false));
            let limit = Arc::new(Limit {
                mask: plan.into_mask(states),
                has_refused: Arc::clone(&has_refused),
                shared: Arc::clone(shared),
            });
            operation = match which {
                Which::Target => operation.masked(limit),
                Which::Source => operation.placing(limit),
            };
            kept_out.0.push((which, text.clone(), has_refused));
        }
        Ok((operation, kept_out))
    }
}
