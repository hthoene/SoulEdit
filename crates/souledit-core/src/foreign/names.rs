//! The names of patterns, masks and brushes that other plugins have added.

use std::sync::{Arc, Mutex, PoisonError};

use super::{Ask, Fault, Kind, NoAnswer, Wrong};
use crate::{mask, pattern};

/// The most patterns, masks and brushes of one plugin.
pub const MAX_OFFERS: usize = 256;
/// The most characters of a name.
pub const MAX_NAME: usize = 64;
/// So many different arguments of a name are remembered as right.
const MAX_ACCEPTED: usize = 64;

/// A pattern, mask or brush as its plugin describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    /// Its name without `#`: small letters, digits, `_` and `-`.
    pub name: String,
    /// The arguments as shown to players, `[distance][mask]`.
    pub usage: String,
    /// What it does, in one sentence.
    pub help: String,
    /// Whether a brush needs a pattern.
    pub takes_pattern: bool,
    /// The size of a brush when none is typed.
    pub size: f64,
}

/// All that one plugin offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offers {
    /// Its patterns.
    pub patterns: Vec<Offer>,
    /// Its masks.
    pub masks: Vec<Offer>,
    /// Its brushes.
    pub brushes: Vec<Offer>,
}

/// An offer that is not taken, for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// This is no name, or the plugin offers it twice.
    Name(Kind, String),
    /// So many are more than [`MAX_OFFERS`].
    TooMany(usize),
}

/// What other plugins have added. The first one to offer a name has it as `#name`, unless it is
/// one of ours; each has it as `#plugin:name` as well. Brushes are typed without `#`.
#[derive(Clone, Debug, Default)]
pub struct Names(Vec<Arc<Entry>>);

/// A pattern, mask or brush of another plugin.
#[derive(Debug)]
pub struct Entry {
    plugin: Arc<str>,
    kind: Kind,
    offer: Offer,
    /// `None` once the plugin is gone.
    ask: Option<Arc<dyn Ask>>,
    /// Arguments that the plugin can read, the oldest first.
    accepted: Mutex<Vec<Vec<String>>>,
}

impl Names {
    /// Whether no plugin has added anything so far.
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes over what a plugin offers, in place of what it offered before. It keeps its turn.
    pub fn add(&mut self, plugin: &str, ask: &Arc<dyn Ask>, offers: Offers) -> Vec<Refused> {
        self.remove(plugin);
        let plugin: Arc<str> = plugin.into();
        let all = [
            (Kind::Pattern, offers.patterns),
            (Kind::Mask, offers.masks),
            (Kind::Brush, offers.brushes),
        ];
        let all = all
            .into_iter()
            .flat_map(|(kind, offers)| offers.into_iter().map(move |offer| (kind, offer)));
        let (mut taken, mut too_many) = (Vec::new(), 0);
        let mut refused = Vec::new();
        for (kind, offer) in all {
            let is_same = |other: &Entry| other.kind == kind && other.offer.name == offer.name;
            if !is_name(&offer.name) || taken.iter().any(is_same) {
                refused.push(Refused::Name(kind, offer.name));
            } else if taken.len() == MAX_OFFERS {
                too_many += 1;
            } else {
                taken.push(Entry {
                    plugin: Arc::clone(&plugin),
                    kind,
                    offer,
                    ask: Some(Arc::clone(ask)),
                    accepted: Mutex::default(),
                });
            }
        }
        if too_many > 0 {
            refused.push(Refused::TooMany(too_many));
        }
        for new in taken {
            let new = Arc::new(new);
            let mut known = self.0.iter_mut();
            match known.find(|old| old.is(new.kind, &plugin, &new.offer.name)) {
                Some(old) => *old = new,
                None => self.0.push(new),
            }
        }
        refused
    }

    /// Notes that a plugin is gone. Its names stay known, so that whoever uses one of them hears
    /// which plugin is missing.
    pub fn remove(&mut self, plugin: &str) {
        for entry in self.0.iter_mut().filter(|entry| &*entry.plugin == plugin) {
            *entry = Arc::new(Entry {
                plugin: Arc::clone(&entry.plugin),
                kind: entry.kind,
                offer: entry.offer.clone(),
                ask: None,
                accepted: Mutex::default(),
            });
        }
    }

    /// What there is now, with the shortest name each one can be typed with.
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = (String, &Entry)> {
        let there = self.0.iter().filter(move |entry| {
            let is_there = entry.ask.is_some();
            entry.kind == kind && is_there
        });
        there.map(move |entry| {
            let name = &entry.offer.name;
            let first = self.find(kind, name);
            let is_first = first.is_some_and(|first| Arc::ptr_eq(first, entry));
            let sign = if kind == Kind::Brush { "" } else { "#" };
            let shown = if is_first && !is_ours(kind, name) {
                format!("{sign}{name}")
            } else {
                format!("{sign}{}:{name}", entry.plugin)
            };
            (shown, &**entry)
        })
    }

    /// Whether a plugin has added something, even if it is gone.
    pub(crate) fn knows(&self, plugin: &str) -> bool {
        self.0.iter().any(|entry| &*entry.plugin == plugin)
    }

    /// The one that is typed as `name` or `plugin:name`, perhaps one whose plugin is gone.
    pub fn typed(&self, kind: Kind, name: &str) -> Option<&Arc<Entry>> {
        match name.split_once(':') {
            Some((plugin, name)) => self.find_of(kind, plugin, name),
            None => self.find(kind, name),
        }
    }

    /// The first one of this name, mostly one whose plugin is there.
    pub(super) fn find(&self, kind: Kind, name: &str) -> Option<&Arc<Entry>> {
        let mut named = self.0.iter().filter(|entry| {
            let is_named = entry.offer.name == name;
            entry.kind == kind && is_named
        });
        let first = named.clone().next();
        named.find(|entry| entry.ask.is_some()).or(first)
    }

    /// The one of this plugin.
    pub(super) fn find_of(&self, kind: Kind, plugin: &str, name: &str) -> Option<&Arc<Entry>> {
        self.0.iter().find(|entry| entry.is(kind, plugin, name))
    }
}

impl Entry {
    /// The id of its plugin.
    pub fn plugin(&self) -> &str {
        &self.plugin
    }

    /// Its name without `#` and without that of its plugin.
    pub fn name(&self) -> &str {
        &self.offer.name
    }

    /// The arguments as shown to players.
    pub fn usage(&self) -> &str {
        &self.offer.usage
    }

    /// What it does.
    pub fn help(&self) -> &str {
        &self.offer.help
    }

    /// Whether a brush needs a pattern.
    pub const fn takes_pattern(&self) -> bool {
        self.offer.takes_pattern
    }

    /// The size of a brush when none is typed.
    pub const fn size(&self) -> f64 {
        self.offer.size
    }

    fn is(&self, kind: Kind, plugin: &str, name: &str) -> bool {
        self.kind == kind && &*self.plugin == plugin && self.offer.name == name
    }

    pub(super) fn ask(&self) -> Option<&dyn Ask> {
        self.ask.as_deref()
    }

    /// Fails if its plugin is gone.
    pub fn is_there(&self) -> Result<(), Fault> {
        self.ask().map(drop).ok_or_else(|| self.fault(Wrong::Gone))
    }

    /// What its plugin did wrong.
    pub fn fault(&self, what: Wrong) -> Fault {
        Fault {
            plugin: self.plugin.to_string(),
            what,
        }
    }

    /// Asks the plugin whether it can read these arguments, unless it has said so before.
    pub fn check(&self, arguments: &[String]) -> Result<(), Fault> {
        let ask = self.ask().ok_or_else(|| self.fault(Wrong::Gone))?;
        let accepted = || self.accepted.lock().unwrap_or_else(PoisonError::into_inner);
        if accepted().iter().any(|known| known == arguments) {
            return Ok(());
        }
        match ask.check(self.kind, self.name(), arguments) {
            Ok(()) => {}
            Err(NoAnswer::Said(text)) => return Err(self.fault(Wrong::Said(text))),
            Err(NoAnswer::Gone) => return Err(self.fault(Wrong::Gone)),
            // A plugin that uses its own pattern is in the middle of its call. What is wrong then
            // ends the edit.
            Err(NoAnswer::Busy) => return Ok(()),
        }
        let mut accepted = accepted();
        if accepted.len() == MAX_ACCEPTED {
            accepted.remove(0);
        }
        accepted.push(arguments.to_vec());
        Ok(())
    }
}

fn is_name(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-');
    (1..=MAX_NAME).contains(&name.len()) && name.chars().all(fits)
}

fn is_ours(kind: Kind, name: &str) -> bool {
    let is_it = |ours: &&str| ours.strip_prefix('#') == Some(name);
    match kind {
        Kind::Pattern => {
            let mut all = pattern::named::ALL.iter();
            all.any(|named| named.names.iter().any(is_it))
        }
        Kind::Mask => {
            let mut all = mask::named::ALL.iter();
            all.any(|named| named.names.iter().any(is_it))
        }
        // Whoever has the commands knows.
        Kind::Brush => false,
    }
}
