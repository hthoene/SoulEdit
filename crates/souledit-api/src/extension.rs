//! Patterns, masks and brushes of your own plugin, beside those of `SoulEdit`: players and other
//! plugins use the patterns and masks in every edit, and players bind the brushes with `/brush`.
//!
//! ```no_run
//! use souledit_api::extension::{Asked, Brush, Extension, Mask, Pattern, Used};
//! use souledit_api::sdk::{BlockState, prelude::*};
//! use souledit_api::section::{Places, Section};
//! use souledit_api::{Edit, Shape};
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
//! /// `/brush pillar stone 3`: a pillar six times as high as its size.
//! fn pillar(used: &Used) -> Result<Option<Edit>, String> {
//!     let mut top = used.at;
//!     top.y += (used.size * 6.0) as i32;
//!     let area = Shape::Cuboid { world: used.world.clone(), corners: [used.at, top] };
//!     Ok(used.pattern.as_ref().map(|pattern| Edit::set(area, pattern)))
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
//!         let pillar = Brush::new("pillar", pillar).help("A pillar.").pattern().size(3.0);
//!         // Works without SoulEdit as well: nobody asks then.
//!         let all = Extension::new().pattern(layers).mask(deep).brush(pillar);
//!         all.register(load, "my-terrain")?;
//!         Ok(Self)
//!     }
//! }
//! # fn main() {}
//! ```
//!
//! **Patterns and masks are asked section by section, in the background, in any order,** and with a plugin that is
//! `Concurrent` by several threads at once. So an answer may depend on nothing but [`Asked`]: no
//! world, no counter, no clock. The same question gets the same answer.
//!
//! **What is wrong ends the edit,** with the text for the player: an error, an answer that cannot be
//! right, or a plugin that is gone. What the edit has changed until then can be taken back.
//!
//! **A brush is asked once for each click,** in the background, and answers one [`Edit`] or nothing.
//! `SoulEdit` carries it out as the click of the player: size, masks, range and transform of the
//! brush, limits, protection, payment and `//undo` are as for its own brushes. With `/visualize` the
//! question comes before the click, and as often as the player looks at another block; so an answer
//! changes nothing by itself and depends on nothing but [`Used`] and the world.

use std::fmt;
use std::sync::Arc;

use soulkit_api::extension::{Description, extend};
use soulkit_api::sdk::{BlockPos, Error, Load, Result as SdkResult, Uuid};
use soulkit_api::section::{Places, Section};
use soulkit_api::{Fault, Function, Reason, Refused, record, words};

use crate::edit::Edit;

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
    /// A brush, as players see it: `/brush name <pattern> [radius] <arguments>`, without the pattern if
    /// it takes none.
    pub struct NamedBrush {
        /// Its name: small letters, digits, `_` and `-`, at most 64.
        name: String,
        /// The arguments behind the radius as they are shown to players, `[height]`.
        usage: String = String::new(),
        /// What it does, in one sentence.
        help: String = String::new(),
        /// Whether it needs a pattern.
        pattern: bool = false,
        /// Its size when the player gives none; missing: 5. It is always allowed, others only up to
        /// the limit of the player.
        size: Option<f64>,
    }
}

record! {
    /// All that a plugin adds, at most 256 of them.
    pub struct Adds {
        /// Its patterns.
        patterns: Option<Vec<Named>>,
        /// Its masks.
        masks: Option<Vec<Named>>,
        /// Its brushes.
        brushes: Option<Vec<NamedBrush>>,
    }
}

impl Description for Adds {
    fn names(&self) -> Vec<&str> {
        let all = self.patterns.iter().chain(&self.masks).flatten();
        let all = all.map(|named| named.name.as_str());
        let brushes = self.brushes.iter().flatten();
        all.chain(brushes.map(|brush| brush.name.as_str()))
            .collect()
    }
}

words! {
    /// What a plugin can add.
    pub enum What {
        /// A pattern.
        Pattern = "pattern",
        /// A mask.
        Mask = "mask",
        /// A brush.
        Brush = "brush",
    }
}

record! {
    /// Arguments that somebody has typed.
    pub struct Given {
        /// Of what.
        kind: What,
        /// Its name.
        name: String,
        /// What stood in the brackets behind it, one text for each. For a brush the words behind the
        /// radius.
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

record! {
    /// The question what a click with a brush does.
    pub struct Used {
        /// The name of the brush.
        name: String,
        /// The words behind the radius. They have been checked, except if the plugin was busy then.
        arguments: Vec<String> = Vec::new(),
        /// For random choices: another one for each click, but the same for the click a player has
        /// seen before with `/visualize`.
        seed: u64,
        /// Who holds the brush.
        player: Uuid,
        /// The id of the world.
        world: String,
        /// The block it works at.
        at: BlockPos,
        /// The size, 0 or more. The player may have a brush of that size.
        size: f64,
        /// What the player has chosen, if the brush takes a pattern. For the answer; it can be read.
        pattern: Option<String>,
    }
}

record! {
    /// What a click with a brush does.
    pub struct Painted {
        /// An edit as in `edit.start`, in the world of the click. Missing: nothing. It is carried out
        /// for the player as with a brush of `SoulEdit`, so `player`, `protect`, `pay`, `limit`,
        /// `history` and `tell` must not be there. The `id` is needed but means nothing.
        edit: Option<Edit>,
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

/// Asks what a click does; the plugin that adds something answers it.
pub const USE: Function<Used, Painted> = Function::open(
    "brush.use",
    "What a click with a brush does, or would do for `/visualize`. It may take a moment, for no tick \
     waits; until then the player cannot click again with a brush of another plugin. The text of an \
     error is told.",
);

type Uses = dyn Fn(&Used) -> Result<Option<Edit>, String> + Send + Sync;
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
        checked(self.check.as_deref(), "#", &self.named.name, arguments)
    }
}

fn checked(
    check: Option<&Checks>,
    sign: &str,
    name: &str,
    arguments: &[String],
) -> Result<(), String> {
    match check {
        Some(check) => check(arguments),
        None if arguments.is_empty() => Ok(()),
        None => Err(format!("{sign}{name} takes no arguments.")),
    }
}

/// A brush. It is no part of a plugin before [`Extension::register`].
pub struct Brush {
    named: NamedBrush,
    check: Option<Box<Checks>>,
    uses: Box<Uses>,
}

impl Brush {
    /// One with this name: small letters, digits, `_` and `-`. If another plugin or `SoulEdit` itself
    /// has the name, it is typed as `/brush my-plugin:name`. `uses` answers what a click does, and
    /// players read the text of an error.
    pub fn new(
        name: &str,
        uses: impl Fn(&Used) -> Result<Option<Edit>, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            named: NamedBrush {
                name: name.to_owned(),
                usage: String::new(),
                help: String::new(),
                pattern: false,
                size: None,
            },
            check: None,
            uses: Box::new(uses),
        }
    }

    /// The arguments behind the radius as players see them, `[height]`.
    #[must_use]
    pub fn usage(mut self, usage: &str) -> Self {
        usage.clone_into(&mut self.named.usage);
        self
    }

    /// What it does, in one sentence, for the list of `/brush`.
    #[must_use]
    pub fn help(mut self, help: &str) -> Self {
        help.clone_into(&mut self.named.help);
        self
    }

    /// It needs a pattern, which the player types before the radius and changes with `/material`.
    #[must_use]
    pub fn pattern(mut self) -> Self {
        self.named.pattern = true;
        self
    }

    /// Its size when the player gives none; otherwise 5.
    #[must_use]
    pub fn size(mut self, size: f64) -> Self {
        self.named.size = Some(size);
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
        checked(
            self.check.as_deref(),
            "/brush ",
            &self.named.name,
            arguments,
        )
    }
}

impl fmt::Debug for Brush {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Brush").field(&self.named.name).finish()
    }
}

impl<T> fmt::Debug for Term<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Term").field(&self.named.name).finish()
    }
}

/// All patterns, masks and brushes that a plugin adds.
#[derive(Debug, Default)]
#[must_use = "nothing is added before `register` is called"]
pub struct Extension {
    patterns: Vec<Pattern>,
    masks: Vec<Mask>,
    brushes: Vec<Brush>,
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

    /// With a brush.
    pub fn brush(mut self, brush: Brush) -> Self {
        self.brushes.push(brush);
        self
    }

    /// Adds all of them, in the `load` of the plugin with the id `plugin`, which is this one.
    pub fn register<P: Send + 'static, M: soulkit_api::Threading<P>>(
        self,
        load: &mut Load<P, M>,
        plugin: &str,
    ) -> SdkResult<()> {
        fn named<T>(terms: &[Term<T>]) -> Vec<Named> {
            terms.iter().map(|term| term.named.clone()).collect()
        }
        let adds = Adds {
            patterns: Some(named(&self.patterns)),
            masks: Some(named(&self.masks)),
            brushes: Some(
                self.brushes
                    .iter()
                    .map(|brush| brush.named.clone())
                    .collect(),
            ),
        };
        let checking = Arc::new(self);
        let (filling, matching) = (Arc::clone(&checking), Arc::clone(&checking));
        let using = Arc::clone(&checking);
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
            .function(&USE, move |_, _, _, used| using.used(&used))
            .in_background()
            .register()?;
        Ok(())
    }

    fn checked(&self, given: &Given) -> Result<(), Fault> {
        let (name, arguments) = (&given.name, &given.arguments);
        let checked = match given.kind {
            What::Mask => find(&self.masks, name)?.checked(arguments),
            What::Brush => self.brush_named(name)?.checked(arguments),
            _ => find(&self.patterns, name)?.checked(arguments),
        };
        checked.map_err(|why| Refused::new(Reason::Unreadable, why).into())
    }

    fn brush_named(&self, name: &str) -> Result<&Brush, Fault> {
        let found = self.brushes.iter().find(|brush| brush.named.name == name);
        found.ok_or_else(|| Refused::not_found(name).into())
    }

    fn used(&self, used: &Used) -> Result<Painted, Fault> {
        let brush = self.brush_named(&used.name)?;
        let edit = (brush.uses)(used).map_err(Error::msg)?;
        Ok(Painted { edit })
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
            .mask(some)
            .brush(Brush::new("dot", |used| {
                let corners = [used.at; 2];
                let world = used.world.clone();
                let area = soulkit_api::Shape::Cuboid { world, corners };
                Ok(used.pattern.as_ref().map(|text| Edit::set(area, text)))
            }));
        let given = |kind, name: &str, arguments: &[&str]| Given {
            kind,
            name: name.to_owned(),
            arguments: arguments.iter().map(|&text| text.to_owned()).collect(),
        };
        assert_eq!(
            extension.checked(&given(What::Mask, "some", &["a"])),
            Ok(())
        );
        for (wrong, text) in [
            (given(What::Mask, "some", &[]), "One, please."),
            (
                given(What::Pattern, "same", &["a"]),
                "#same takes no arguments.",
            ),
            (given(What::Pattern, "some", &["a"]), "there is no some"),
            (
                given(What::Brush, "dot", &["a"]),
                "/brush dot takes no arguments.",
            ),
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
        assert_eq!(answer(&extension.patterns, &asked).unwrap(), asked.section);
        "broken".clone_into(&mut asked.name);
        let fault = answer(&extension.patterns, &asked).unwrap_err();
        assert!(fault.to_string().contains("It broke."), "{fault}");
        let mut used = Used {
            name: "dot".to_owned(),
            arguments: Vec::new(),
            seed: 2,
            player: Uuid::from_u128(1),
            world: "minecraft:overworld".to_owned(),
            at: BlockPos { x: 1, y: 2, z: 3 },
            size: 5.0,
            pattern: Some("stone".to_owned()),
        };
        let edit = extension.used(&used).unwrap().edit.unwrap();
        assert_eq!(edit.pattern, used.pattern);
        "some".clone_into(&mut used.name);
        assert!(extension.used(&used).is_err());
        for number in [0, 1, 16, 256, BLOCKS - 1] {
            let BlockPos { x, y, z } = asked.block(number);
            let inside = [x + 16, y - 64, z].map(|part| u8::try_from(part).unwrap());
            assert_eq!(index(inside[0], inside[1], inside[2]), number);
        }
    }
}
