//! Goes through a text from left to right.

use std::borrow::Cow;
use std::ops::{Range, RangeInclusive};

use super::{Context, MAX_DISTANCE, MAX_LOOKS, Named, ParseError, ParseErrorKind};
use crate::common::pos::BlockPos;
use crate::foreign::{self, Plan};
use crate::op::Reach;

/// How deep brackets and prefixes may be nested.
const MAX_DEPTH: u32 = 32;

/// The text of a pattern or mask and how far it is read.
#[derive(Debug)]
pub struct Reader<'a> {
    context: &'a Context,
    text: &'a str,
    at: usize,
    depth: u32,
    /// Only while somebody asks what can be typed.
    offers: Option<Suggestions>,
}

/// Texts that can replace the end of what was typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// The byte from which on they replace it.
    pub from: usize,
    /// The texts, whether they begin like the typed one or not.
    pub texts: Vec<String>,
}

/// A piece of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word<'a> {
    /// As typed.
    pub text: &'a str,
    /// Its bytes in the whole text.
    pub at: Range<usize>,
}

impl Word<'_> {
    /// In small letters, the form of all names.
    pub fn lower(&self) -> String {
        self.text.to_ascii_lowercase()
    }

    /// An error at this piece.
    pub fn error(&self, kind: ParseErrorKind) -> ParseError {
        ParseError {
            at: self.at.clone(),
            kind,
        }
    }
}

/// Reads a whole text with `read`.
pub(crate) fn whole<'a, T>(
    text: &'a str,
    context: &'a Context,
    read: impl FnOnce(&mut Reader<'a>) -> Result<T, ParseError>,
) -> Result<T, ParseError> {
    let mut reader = Reader::new(text, context);
    reader.skip_spaces();
    let result = read(&mut reader)?;
    reader.skip_spaces();
    match reader.peek() {
        None => Ok(result),
        Some(c) => Err(reader.error_here(ParseErrorKind::Unexpected(c))),
    }
}

/// Refuses a text whose parts together look further than [`MAX_DISTANCE`].
pub(crate) const fn check_reach(text: &str, reach: Reach) -> Result<(), ParseError> {
    if reach.blocks <= MAX_DISTANCE.unsigned_abs() {
        return Ok(());
    }
    Err(ParseError {
        at: 0..text.len(),
        kind: ParseErrorKind::TooFar,
    })
}

/// What can be typed at the end of a text that `read` reads.
pub(crate) fn suggest<'a, T>(
    text: &'a str,
    context: &'a Context,
    read: impl FnOnce(&mut Reader<'a>) -> Result<T, ParseError>,
) -> Suggestions {
    let mut reader = Reader::new(text, context);
    reader.offers = Some(Suggestions::default());
    reader.skip_spaces();
    // Half a text is mostly wrong; what counts is how far reading came.
    let _ = read(&mut reader);
    reader.offers.unwrap_or_default()
}

impl<'a> Reader<'a> {
    const fn new(text: &'a str, context: &'a Context) -> Self {
        Self {
            context,
            text,
            at: 0,
            depth: 0,
            offers: None,
        }
    }

    /// What the edit knows.
    pub const fn context(&self) -> &'a Context {
        self.context
    }

    /// Whether somebody only asks what can be typed.
    pub(crate) const fn is_asked(&self) -> bool {
        self.offers.is_some()
    }

    /// The next byte.
    pub const fn at(&self) -> usize {
        self.at
    }

    /// What was not read yet.
    pub fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// The next character.
    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Goes on by so many bytes, which end a character.
    pub(crate) fn skip(&mut self, bytes: usize) {
        self.at += bytes;
    }

    /// Goes back to a byte that was passed.
    pub(crate) const fn back_to(&mut self, at: usize) {
        self.at = at;
    }

    /// Takes a text if it comes next.
    pub fn eat(&mut self, text: &str) -> bool {
        let found = self.rest().starts_with(text);
        if found {
            self.at += text.len();
        }
        found
    }

    /// Takes a character that has to come next.
    pub fn expect(&mut self, c: char) -> Result<(), ParseError> {
        if self.peek() == Some(c) {
            self.at += c.len_utf8();
            return Ok(());
        }
        Err(self.error_here(ParseErrorKind::Expected(c)))
    }

    /// Takes all spaces that come next.
    pub fn skip_spaces(&mut self) {
        self.at = self.text.len() - self.rest().trim_start().len();
    }

    /// Takes all characters that belong to a word.
    pub fn word(&mut self, belongs: impl Fn(char) -> bool) -> Word<'a> {
        let rest = self.rest();
        let end = rest.find(|c| !belongs(c)).unwrap_or(rest.len());
        let start = self.at;
        self.at += end;
        Word {
            text: &rest[..end],
            at: start..self.at,
        }
    }

    /// Takes the id of a block, tag, biome or similar; empty if there is none.
    pub fn id(&mut self) -> Word<'a> {
        self.word(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':'))
    }

    /// An error at the next character.
    pub fn error_here(&self, kind: ParseErrorKind) -> ParseError {
        let end = self.at + self.peek().map_or(0, char::len_utf8);
        ParseError {
            at: self.at..end,
            kind,
        }
    }

    /// An error at what was read since a byte.
    pub const fn error_since(&self, start: usize, kind: ParseErrorKind) -> ParseError {
        ParseError {
            at: start..self.at,
            kind,
        }
    }

    /// Reads something that may contain itself again.
    pub fn nested<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        if self.depth == MAX_DEPTH {
            return Err(self.error_here(ParseErrorKind::TooDeep));
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// Reads an argument: something in brackets.
    pub fn bracket<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.nested(|reader| {
            reader.expect('[')?;
            reader.skip_spaces();
            let result = read(reader)?;
            reader.skip_spaces();
            reader.expect(']')?;
            Ok(result)
        })
    }

    /// Reads an argument that can be left out.
    pub fn optional_bracket<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Option<T>, ParseError> {
        match self.peek() {
            Some('[') => self.bracket(read).map(Some),
            _ => Ok(None),
        }
    }

    /// Reads a number, which may have decimals.
    pub fn number(&mut self, range: RangeInclusive<f64>) -> Result<f64, ParseError> {
        let word = self.word(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
        self.offer(word.at.start, |_, _| {});
        let number: f64 = word
            .text
            .parse()
            .map_err(|_| word.error(ParseErrorKind::NoNumber))?;
        if range.contains(&number) {
            return Ok(number);
        }
        Err(word.error(ParseErrorKind::OutOfRange {
            min: *range.start(),
            max: *range.end(),
        }))
    }

    /// Reads a whole number.
    pub fn integer(&mut self, range: RangeInclusive<i32>) -> Result<i32, ParseError> {
        let start = self.at;
        let number = self.number(f64::from(*range.start())..=f64::from(*range.end()))?;
        if number.fract() != 0.0 {
            return Err(self.error_since(start, ParseErrorKind::NoWholeNumber));
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "whole and between two `i32`"
        )]
        Ok(number as i32)
    }

    /// Reads `true` or `false`.
    pub(crate) fn switch(&mut self) -> Result<bool, ParseError> {
        let word = self.word(|c| c.is_ascii_alphabetic());
        self.offer(word.at.start, |_, texts| {
            texts.extend(["true", "false"].map(str::to_owned));
        });
        let known = word.lower().parse();
        known.map_err(|_| word.error(ParseErrorKind::NoSwitch))
    }

    /// Whether the next argument is a number, as far as it is typed.
    pub(crate) fn is_number_next(&self) -> bool {
        let inside = self.rest().strip_prefix('[').map(str::trim_start);
        let is_number = |c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.');
        inside.is_some_and(|inside| {
            inside.starts_with(is_number) && {
                let rest = inside.trim_start_matches(is_number).trim_start();
                rest.is_empty() || rest.starts_with(']')
            }
        })
    }

    /// The block that distances count from.
    pub(crate) fn origin(&self) -> Result<BlockPos, ParseError> {
        let origin = self.context.origin;
        origin.ok_or_else(|| self.error_here(ParseErrorKind::NoPlacement))
    }

    /// Refuses something that begins at `start` and looks at too many sections for each one.
    pub(crate) fn check_looks(&self, start: usize, looks: u64) -> Result<(), ParseError> {
        if looks > MAX_LOOKS {
            return Err(self.error_since(start, ParseErrorKind::TooComplex));
        }
        Ok(())
    }

    /// Notes what could stand here instead of the piece from `from` up to here, if this is the
    /// end of the text and somebody asks.
    pub fn offer(&mut self, from: usize, texts: impl FnOnce(&Context, &mut Vec<String>)) {
        let at_end = self.at == self.text.len();
        let Some(offers) = self.offers.as_mut().filter(|o| at_end && o.from <= from) else {
            return;
        };
        if offers.from < from {
            offers.from = from;
            offers.texts.clear();
        }
        texts(self.context, &mut offers.texts);
    }

    /// Reads one of a list of names, if one comes next, with its arguments.
    pub(crate) fn named<P: Plan>(
        &mut self,
        all: &[&Named<P>],
        unknown: fn(String) -> ParseErrorKind,
    ) -> Option<Result<P, ParseError>> {
        if self.peek() == Some('#') {
            let start = self.at;
            self.skip(1);
            self.word(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '!' | '~'));
            let word = Word {
                text: &self.text[start..self.at],
                at: start..self.at,
            };
            self.offer_names(start, all);
            let name = word.lower();
            let found = all.iter().find(|named| named.names.contains(&&*name));
            let of_plugin = self.peek() == Some(':') && self.knows_plugin(&name);
            return Some(match found {
                Some(named) if !of_plugin => (named.parse)(self),
                _ => foreign::read(self, &word, unknown),
            });
        }
        // Most of what is read are blocks, and there are dozens of signs.
        if self.peek().is_some_and(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let signs = |named: &&&Named<P>| {
            let mut signs = named.names.iter().filter(|name| !name.starts_with('#'));
            signs.any(|sign| self.eat(sign))
        };
        let found = all.iter().find(signs)?;
        Some((found.parse)(self))
    }

    /// Offers the names of a list for the piece from `from` up to here.
    pub(crate) fn offer_names<P: Plan>(&mut self, from: usize, all: &[&Named<P>]) {
        self.offer_own(from, all);
        self.offer_foreign(from, P::KIND);
    }

    /// The same without the names of other plugins.
    pub(crate) fn offer_own<P>(&mut self, from: usize, all: &[&Named<P>]) {
        self.offer(from, |_, texts| {
            for named in all {
                let open = if named.usage.starts_with('[') {
                    "["
                } else {
                    ""
                };
                texts.extend(named.names.iter().map(|name| format!("{name}{open}")));
            }
        });
    }

    /// Offers the names of other plugins for the piece from `from` up to here.
    pub(crate) fn offer_foreign(&mut self, from: usize, kind: foreign::Kind) {
        self.offer(from, |context, texts| {
            let names = context
                .foreign
                .iter()
                .flat_map(|others| others.names.all(kind));
            texts.extend(names.map(|(name, entry)| {
                let open = if entry.usage().starts_with('[') {
                    "["
                } else {
                    ""
                };
                format!("{name}{open}")
            }));
        });
    }

    /// Whether `#name` is the id of a plugin that has added something.
    fn knows_plugin(&self, name: &str) -> bool {
        let plugin = name.trim_start_matches('#');
        let others = self.context.foreign.as_ref();
        others.is_some_and(|others| others.names.knows(plugin))
    }
}

/// The form of an id that is offered: without the game's own namespace, unless one was typed.
pub(super) fn offered<'a>(id: &'a str, typed: &str) -> Cow<'a, str> {
    let short = id.strip_prefix("minecraft:");
    short.filter(|_| !typed.contains(':')).unwrap_or(id).into()
}
