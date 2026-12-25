//! Sizes whose default is cut to a limit of the sender.

use std::borrow::Cow;

use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::config::{Rule, Shape, Value};
use soulkit::message::Message;

use crate::SoulEdit;
use crate::limits::Limit;
use crate::settings::Settings;

/// A number that commands compare with a limit of the sender. One that is too large is refused
/// there; a default, which nobody has typed, is cut to the limit instead.
#[derive(Clone, Copy, Debug)]
pub struct Within<K> {
    kind: K,
    limit: Limit,
    /// So much is always allowed.
    own: f64,
}

/// A radius of generation and utility commands.
pub const fn within_radius<K>(kind: K) -> Within<K> {
    Within {
        kind,
        limit: Limit::Radius,
        own: 0.0,
    }
}

/// A size of a brush whose own one is always allowed.
pub const fn within_brush<K>(kind: K, own: f64) -> Within<K> {
    Within {
        kind,
        limit: Limit::BrushRadius,
        own,
    }
}

/// Passes of smoothing.
pub const fn within_passes<K>(kind: K) -> Within<K> {
    Within {
        kind,
        limit: Limit::Iterations,
        own: 0.0,
    }
}

/// A radius whose default is also cut to `butcher.max-radius`, which holds for everybody.
#[derive(Clone, Copy, Debug)]
pub struct Butchering<K>(pub K);

/// The most of `butcher.max-radius`, if there is one.
pub fn butcher_reach(settings: &Settings) -> Option<f64> {
    let most = settings.butcher.max_radius;
    (most >= 0).then(|| f64::from(most))
}

impl<K: Kind<SoulEdit>> Kind<SoulEdit> for Butchering<K> {
    type Value = K::Value;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<K::Value, Fault> {
        self.0.parse(text, caller)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        self.0.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        self.0.explain()
    }

    fn fits(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> bool {
        self.0.fits(text, caller)
    }

    fn left_out(
        &self,
        text: Cow<'static, str>,
        caller: &dyn Caller<SoulEdit>,
    ) -> Cow<'static, str> {
        let text = self.0.left_out(text, caller);
        let most = butcher_reach(&caller.own().settings);
        match (most, text.parse::<f64>()) {
            (Some(most), Ok(size)) if size > most || size < 0.0 => Cow::Owned(most.to_string()),
            _ => text,
        }
    }
}

impl<K: Rule<Value = String>> Rule for Butchering<K> {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        self.0.read(value)
    }

    fn write(&self, text: &String) -> String {
        self.0.write(text)
    }

    fn shape(&self) -> Shape {
        self.0.shape()
    }
}

impl<K: Kind<SoulEdit>> Kind<SoulEdit> for Within<K> {
    type Value = K::Value;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<K::Value, Fault> {
        self.kind.parse(text, caller)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        self.kind.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        self.kind.explain()
    }

    fn fits(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> bool {
        self.kind.fits(text, caller)
    }

    fn left_out(
        &self,
        text: Cow<'static, str>,
        caller: &dyn Caller<SoulEdit>,
    ) -> Cow<'static, str> {
        let Ok(size) = text.parse::<f64>() else {
            return text;
        };
        #[allow(clippy::cast_precision_loss, reason = "no size is as large as 2^52")]
        let too_large = |most: u64| size.abs() > (most as f64).max(self.own);
        let limits = &caller.own().settings.limits;
        // Groups are questions to the server, so only if one of them can matter.
        if !too_large(limits.least(self.limit)) {
            return text;
        }
        let most = limits.of(|node| caller.may(node)).get(self.limit);
        if !too_large(most) {
            return text;
        }
        #[allow(clippy::cast_precision_loss, reason = "no size is as large as 2^52")]
        let cut = (most as f64).max(self.own).copysign(size);
        Cow::Owned(cut.to_string())
    }
}

impl<K: Rule<Value = String>> Rule for Within<K> {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        self.kind.read(value)
    }

    fn write(&self, text: &String) -> String {
        self.kind.write(text)
    }

    fn shape(&self) -> Shape {
        self.kind.shape()
    }
}
