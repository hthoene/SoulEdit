//! Patterns and masks of your own plugin, which players and other plugins then use in every edit,
//! brush and global mask, beside those of `SoulEdit`.
//!
//! ```no_run
//! use souledit_api::extension::{Asked, Extension, Mask, Pattern};
//! use souledit_api::sdk::{BlockState, prelude::*};
//! use souledit_api::section::{Places, Section};
//!
//! /// `#layers[stone][dirt]`: the two in turn, one above the other.
//! fn layers(asked: &Asked) -> Result<Section, String> {
//!     let states = asked.arguments.iter().map(|text| BlockState::parse(text));
//!     let states: Result<Vec<_>, _> = states.collect();
//!     let states = states.map_err(|error| error.to_string())?;
//!     // The order is x first, then z, then y, so 256 blocks are a layer.
//!     Ok(Section::from_fn(|index| states.get(index / 256 % 2).copied()))
//! }
//!
//! /// `#deep`: what is below 0.
//! fn deep(asked: &Asked) -> Result<Places, String> {
//!     Ok(if asked.at.y < 0 { Places::ALL } else { Places::NONE })
//! }
//!
//! struct Terrain;
//!
//! impl Plugin for Terrain {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let layers = Pattern::new("layers", layers)
//!             .usage("[block][block]")
//!             .help("Two blocks in turn, one above the other.")
//!             .check(|given| match given {
//!                 [_, _] => Ok(()),
//!                 _ => Err("It takes two blocks.".to_owned()),
//!             });
//!         let deep = Mask::new("deep", deep).help("Blocks below 0.");
//!         // Works without SoulEdit as well: nobody asks then.
//!         Extension::new().pattern(layers).mask(deep).register(load, "my-terrain")?;
//!         Ok(Self)
//!     }
//! }
//! # fn main() {}
//! ```
//!
//! **They are asked section by section, in the background, in any order,** and with a plugin that is
//! `Concurrent` by several threads at once. So an answer may depend on nothing but [`Asked`]: no
//! world, no counter, no clock. The same question gets the same answer.
//!
//! **What is wrong ends the edit,** with the text for the player: an error, an answer that cannot be
//! right, or a plugin that is gone. What the edit has changed until then can be taken back.

use std::fmt;
use std::sync::Arc;

use soulkit_api::extension::{Description, extend};
use soulkit_api::sdk::{BlockPos, Error, Load, Result as SdkResult};
use soulkit_api::section::{Places, Section};
use soulkit_api::{Fault, Function, Reason, Refused, record};

use crate::edit::TextKind;

/// The version of what a plugin offers for this, not that of the plugin.
pub const EXTENSION: (u32, u32) = (1, 0);

record! {
    /// A pattern or mask, as players see it.
    pub struct Named {
        /// Its name without `#`: small letters, digits, `_` and `-`, at most 64.
        name: String,
        /// The arguments as they are shown to players, `[distance][mask]`.
        usage: String = String::new(),
        /// What it does, in one sentence.
        help: String = String::new(),
    }
}

record! {
    /// All that a plugin adds, at most 256 of them.
    pub struct Adds {
        /// Its patterns.
        patterns: Option<Vec<Named>>,
        /// Its masks.
        masks: Option<Vec<Named>>,
    }
}

impl Description for Adds {
    fn names(&self) -> Vec<&str> {
        let all = self.patterns.iter().chain(&self.masks).flatten();
        all.map(|named| named.name.as_str()).collect()
    }
}

record! {
    /// Arguments that somebody has typed.
    pub struct Given {
        /// Of a pattern or of a mask.
        kind: TextKind,
        /// Its name.
        name: String,
        /// What stood in the brackets behind it, one text for each.
        arguments: Vec<String> = Vec::new(),
    }
}

record! {
    /// The question about one section. The answer may depend on nothing else.
    pub struct Asked {
        /// The name of the pattern or mask.
        name: String,
        /// What stood in the brackets behind it, one text for each. They have been checked, except
        /// if the plugin was busy then.
        arguments: Vec<String> = Vec::new(),
        /// The same number for all questions of an edit, and another one for each edit, so that a
        /// plugin can keep what it has made of the arguments.
        edit: u64,
        /// For random choices: the same for all sections of an edit, and another one if the name
        /// stands in a text twice.
        seed: u64,
        /// The id of the world.
        world: String,
        /// The place of the section, counted in sections: its lowest block is at 16 times these
        /// numbers.
        at: BlockPos,
        /// What stands there.
        section: Section,
        /// The blocks that are meant. What is answered for others does not count.
        wanted: Places,
    }
}

impl Asked {
    /// The place in the world of a block by its [`index`](soulkit_api::section::index).
    pub fn block(&self, index: usize) -> BlockPos {
        let part = |shift: usize| i32::try_from(index >> shift & 15).unwrap_or(0);
        let BlockPos { x, y, z } = self.at;
        BlockPos {
            x: x * 16 + part(0),
            y: y * 16 + part(8),
            z: z * 16 + part(4),
        }
    }
}

record! {
    /// The new blocks of a section.
    pub struct Filled {
        /// They. A block that is left out stays as it is.
        section: Section,
    }
}

record! {
    /// The blocks that match.
    pub struct Matching {
        /// They.
        places: Places,
    }
}

/// Whether arguments can be read; the plugin that adds something answers it.
pub const CHECK: Function<Given, ()> = Function::open(
    "check",
    "Whether arguments can be read. If not, it is refused with `unreadable`, and players read the \
     `text`. Asked once for the same arguments, while somebody types a command, so it must be quick.",
);

/// Asks for new blocks; the plugin that adds something answers it.
pub const FILL: Function<Asked, Filled> = Function::open(
    "pattern.fill",
    "The new blocks of a section. An error ends the edit, and its text is told.",
);

/// Asks which blocks match; the plugin that adds something answers it.
pub const MATCH: Function<Asked, Matching> = Function::open(
    "mask.match",
    "Which blocks of a section match. An error ends the edit, and its text is told.",
);

type Checks = dyn Fn(&[String]) -> Result<(), String> + Send + Sync;
type Answers<T> = dyn Fn(&Asked) -> Result<T, String> + Send + Sync;

/// A [`Pattern`] or a [`Mask`]. It is no part of a plugin before [`Extension::register`].
pub struct Term<T> {
    named: Named,
    check: Option<Box<Checks>>,
    answer: Box<Answers<T>>,
}

/// What an edit puts somewhere: it answers the new blocks of a section.
pub type Pattern = Term<Section>;

/// Which blocks an edit may change: it answers the places in a section.
pub type Mask = Term<Places>;

impl<T> Term<T> {
    /// One with this name, without `#`: small letters, digits, `_` and `-`. If another plugin or
    /// `SoulEdit` itself has the name, it is typed as `#my-plugin:name`. An error of `answer` ends the
    /// edit, and players read the text.
    pub fn new(
        name: &str,
        answer: impl Fn(&Asked) -> Result<T, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            named: Named {
                name: name.to_owned(),
                usage: String::new(),
                help: String::new(),
            },
            check: None,
            answer: Box::new(answer),
        }
    }

    /// The arguments as players see them, `[distance][mask]`.
    #[must_use]
    pub fn usage(mut self, usage: &str) -> Self {
        usage.clone_into(&mut self.named.usage);
        self
    }

    /// What it does, in one sentence, for `/patterns` and `/masks`.
    #[must_use]
    pub fn help(mut self, help: &str) -> Self {
        help.clone_into(&mut self.named.help);
        self
    }

    /// Says whether arguments can be read, with a text for players if not. Without it there may be
    /// none.
    #[must_use]
    pub fn check(
        mut self,
        check: impl Fn(&[String]) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.check = Some(Box::new(check));
        self
    }

    fn checked(&self, arguments: &[String]) -> Result<(), String> {
        match &self.check {
            Some(check) => check(arguments),
            None if arguments.is_empty() => Ok(()),
            None => Err(format!("#{} takes no arguments.", self.named.name)),
        }
    }
}

impl<T> fmt::Debug for Term<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Term").field(&self.named.name).finish()
    }
}

/// All patterns and masks that a plugin adds.
#[derive(Debug, Default)]
#[must_use = "nothing is added before `register` is called"]
pub struct Extension {
    patterns: Vec<Pattern>,
    masks: Vec<Mask>,
}

impl Extension {
    /// Nothing so far.
    pub fn new() -> Self {
        Self::default()
    }

    /// With a pattern.
    pub fn pattern(mut self, pattern: Pattern) -> Self {
        self.patterns.push(pattern);
        self
    }

    /// With a mask.
    pub fn mask(mut self, mask: Mask) -> Self {
        self.masks.push(mask);
        self
    }

    /// Adds all of them, in the `load` of the plugin with the id `plugin`, which is this one.
    pub fn register<P: Send + 'static, M: soulkit_api::Threading<P>>(
        self,
        load: &mut Load<P, M>,
        plugin: &str,
    ) -> SdkResult<()> {
        fn named<T>(terms: &[Term<T>]) -> Option<Vec<Named>> {
            Some(terms.iter().map(|term| term.named.clone()).collect())
        }
        let adds = Adds {
            patterns: named(&self.patterns),
            masks: named(&self.masks),
        };
        let checking = Arc::new(self);
        let (filling, matching) = (Arc::clone(&checking), Arc::clone(&checking));
        extend(load, plugin, "souledit", EXTENSION, adds)
            .function(&CHECK, move |_, _, _, given| checking.checked(&given))
            .function(&FILL, move |_, _, _, asked| {
                let section = answer(&filling.patterns, &asked)?;
                Ok(Filled { section })
            })
            .function(&MATCH, move |_, _, _, asked| {
                let places = answer(&matching.masks, &asked)?;
                Ok(Matching { places })
            })
            .register()?;
        Ok(())
    }

    fn checked(&self, given: &Given) -> Result<(), Fault> {
        let (name, arguments) = (&given.name, &given.arguments);
        let checked = match given.kind {
            TextKind::Mask => find(&self.masks, name)?.checked(arguments),
            _ => find(&self.patterns, name)?.checked(arguments),
        };
        checked.map_err(|why| Refused::new(Reason::Unreadable, why).into())
    }
}

fn find<'t, T>(terms: &'t [Term<T>], name: &str) -> Result<&'t Term<T>, Fault> {
    let found = terms.iter().find(|term| term.named.name == name);
    found.ok_or_else(|| Refused::not_found(name).into())
}

fn answer<T>(terms: &[Term<T>], asked: &Asked) -> Result<T, Fault> {
    let term = find(terms, &asked.name)?;
    (term.answer)(asked).map_err(|why| Error::msg(why).into())
}

#[cfg(test)]
mod tests {
    use soulkit_api::section::{BLOCKS, index};

    use super::*;

    #[test]
    fn a_question_reaches_the_one_that_is_meant() {
        let some = Mask::new("some", |_| Ok(Places::ALL)).check(|given| match given {
            [_] => Ok(()),
            _ => Err("One, please.".to_owned()),
        });
        let extension = Extension::new()
            .pattern(Pattern::new("same", |asked| Ok(asked.section.clone())))
            .pattern(Pattern::new("broken", |_| Err("It broke.".to_owned())))
            .mask(some);
        let given = |kind, name: &str, arguments: &[&str]| Given {
            kind,
            name: name.to_owned(),
            arguments: arguments.iter().map(|&text| text.to_owned()).collect(),
        };
        assert_eq!(
            extension.checked(&given(TextKind::Mask, "some", &["a"])),
            Ok(())
        );
        for (wrong, text) in [
            (given(TextKind::Mask, "some", &[]), "One, please."),
            (
                given(TextKind::Pattern, "same", &["a"]),
                "#same takes no arguments.",
            ),
            (given(TextKind::Pattern, "some", &["a"]), "there is no some"),
        ] {
            let fault = extension.checked(&wrong).unwrap_err();
            assert_eq!(fault.refused().unwrap().text, text);
        }
        let mut asked = Asked {
            name: "same".to_owned(),
            arguments: Vec::new(),
            edit: 1,
            seed: 2,
            world: "minecraft:overworld".to_owned(),
            at: BlockPos { x: -1, y: 4, z: 0 },
            section: Section::unchanged(),
            wanted: Places::ALL,
        };
        assert!(answer(&extension.patterns, &asked).unwrap() == asked.section);
        "broken".clone_into(&mut asked.name);
        let fault = answer(&extension.patterns, &asked).unwrap_err();
        assert!(fault.to_string().contains("It broke."), "{fault}");
        for number in [0, 1, 16, 256, BLOCKS - 1] {
            let BlockPos { x, y, z } = asked.block(number);
            let inside = [x + 16, y - 64, z].map(|part| u8::try_from(part).unwrap());
            assert_eq!(index(inside[0], inside[1], inside[2]), number);
        }
    }
}
