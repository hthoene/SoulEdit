//! The text form of NBT as in commands: `{Items:[{id:"stone",count:3}]}`.

use std::fmt::{self, Write};

use super::{Budget, Compound, Limits, Tag};

/// Why a text is no SNBT, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnbtError {
    /// The byte in the text at which reading failed.
    pub at: usize,
    /// What is wrong there.
    pub kind: SnbtErrorKind,
}

/// What is wrong in a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnbtErrorKind {
    /// Another character has to come here.
    Expected(char),
    /// A value or name has to come here.
    ExpectedValue,
    /// A text has no closing quote.
    OpenText,
    /// There is no such character after a backslash.
    UnknownEscape,
    /// The number does not fit its type.
    NumberOutOfRange,
    /// An array holds something else than numbers of its type.
    WrongArrayEntry,
    /// Something follows after the value.
    TrailingText,
    /// Deeper than [`Limits::depth`].
    TooDeep,
    /// Larger than [`Limits::bytes`].
    TooLarge,
}

/// Reads a text that is one value.
pub fn parse(text: &str, limits: Limits) -> Result<Tag, SnbtError> {
    let (tag, end) = parse_prefix(text, limits)?;
    let rest = text[end..].trim_start();
    if rest.is_empty() {
        return Ok(tag);
    }
    Err(SnbtError {
        at: text.len() - rest.len(),
        kind: SnbtErrorKind::TrailingText,
    })
}

/// Reads the value a text begins with, and answers the byte after it. For values inside another
/// grammar.
pub fn parse_prefix(text: &str, limits: Limits) -> Result<(Tag, usize), SnbtError> {
    let mut parser = Parser {
        text,
        at: 0,
        budget: Budget::new(limits),
    };
    let tag = parser.value()?;
    Ok((tag, parser.at))
}

struct Parser<'a> {
    text: &'a str,
    /// Always on the border of a character.
    at: usize,
    budget: Budget,
}

impl<'a> Parser<'a> {
    fn error<T>(&self, kind: SnbtErrorKind) -> Result<T, SnbtError> {
        Err(SnbtError { at: self.at, kind })
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn skip_spaces(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Goes past `c` and spaces before it, if it comes next.
    fn eat(&mut self, c: char) -> bool {
        self.skip_spaces();
        let found = self.peek() == Some(c);
        if found {
            self.at += c.len_utf8();
        }
        found
    }

    fn expect(&mut self, c: char) -> Result<(), SnbtError> {
        if self.eat(c) {
            Ok(())
        } else {
            self.error(SnbtErrorKind::Expected(c))
        }
    }

    fn take(&mut self, count: usize, size: usize) -> Result<(), SnbtError> {
        match self.budget.take(count, size) {
            Some(()) => Ok(()),
            None => self.error(SnbtErrorKind::TooLarge),
        }
    }

    /// Reads entries up to `close`, each with `entry`.
    fn entries<T>(
        &mut self,
        close: char,
        mut entry: impl FnMut(&mut Self) -> Result<T, SnbtError>,
    ) -> Result<Vec<T>, SnbtError> {
        if self.budget.enter().is_none() {
            return self.error(SnbtErrorKind::TooDeep);
        }
        let mut entries = Vec::new();
        while !self.eat(close) {
            self.take(1, size_of::<T>())?;
            entries.push(entry(self)?);
            if !self.eat(',') {
                self.expect(close)?;
                break;
            }
        }
        self.budget.depth += 1;
        Ok(entries)
    }

    fn value(&mut self) -> Result<Tag, SnbtError> {
        self.skip_spaces();
        match self.peek() {
            Some('{') => {
                self.next();
                let entries = self.entries('}', |p| {
                    let name = p.name()?;
                    p.expect(':')?;
                    Ok((name.into_boxed_str(), p.value()?))
                })?;
                Ok(Tag::Compound(Compound::from_entries(entries)))
            }
            Some('[') => {
                self.next();
                let rest = &self.text[self.at..];
                let array = ["B;", "I;", "L;"].into_iter().find(|a| rest.starts_with(a));
                self.at += array.map_or(0, str::len);
                match array {
                    Some("B;") => self
                        .numbers(|n| i8::try_from(n).ok(), "bB")
                        .map(Tag::ByteArray),
                    Some("I;") => self
                        .numbers(|n| i32::try_from(n).ok(), "")
                        .map(Tag::IntArray),
                    Some(_) => self.numbers(Some, "lL").map(Tag::LongArray),
                    None => self.entries(']', Self::value).map(Tag::List),
                }
            }
            Some('"' | '\'') => self.quoted().map(Tag::String),
            _ => {
                let start = self.at;
                let word = self.word()?;
                scalar(word).map_err(|kind| SnbtError { at: start, kind })
            }
        }
    }

    fn numbers<T>(
        &mut self,
        convert: fn(i64) -> Option<T>,
        suffixes: &str,
    ) -> Result<Vec<T>, SnbtError> {
        self.entries(']', |p| {
            p.skip_spaces();
            let start = p.at;
            let word = p.word()?;
            let digits = word.strip_suffix(|c| suffixes.contains(c)).unwrap_or(word);
            let number = digits.parse().ok().and_then(convert);
            number.ok_or(SnbtError {
                at: start,
                kind: SnbtErrorKind::WrongArrayEntry,
            })
        })
    }

    fn name(&mut self) -> Result<String, SnbtError> {
        self.skip_spaces();
        if let Some('"' | '\'') = self.peek() {
            return self.quoted();
        }
        let word = self.word()?;
        Ok(word.to_owned())
    }

    fn word(&mut self) -> Result<&'a str, SnbtError> {
        let rest = &self.text[self.at..];
        let end = rest.find(|c| !is_plain(c)).unwrap_or(rest.len());
        if end == 0 {
            return self.error(SnbtErrorKind::ExpectedValue);
        }
        self.take(end, 1)?;
        self.at += end;
        Ok(&rest[..end])
    }

    fn quoted(&mut self) -> Result<String, SnbtError> {
        let start = self.at;
        let quote = self.next();
        let mut text = String::new();
        loop {
            let at = self.at;
            let c = match self.next() {
                None => {
                    return Err(SnbtError {
                        at: start,
                        kind: SnbtErrorKind::OpenText,
                    });
                }
                c if c == quote => break,
                Some('\\') => self.escaped().ok_or(SnbtError {
                    at,
                    kind: SnbtErrorKind::UnknownEscape,
                })?,
                Some(c) => c,
            };
            self.take(c.len_utf8(), 1)?;
            text.push(c);
        }
        Ok(text)
    }

    /// The character for what follows a backslash.
    fn escaped(&mut self) -> Option<char> {
        let digits = match self.next()? {
            c @ ('\\' | '\'' | '"') => return Some(c),
            'n' => return Some('\n'),
            't' => return Some('\t'),
            'r' => return Some('\r'),
            's' => return Some(' '),
            'b' => return Some('\u{8}'),
            'f' => return Some('\u{c}'),
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => return None,
        };
        let mut code = 0_u32;
        for _ in 0..digits {
            code = code.checked_mul(16)? + self.next()?.to_digit(16)?;
        }
        char::from_u32(code)
    }
}

const fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')
}

/// A word without quotes: a truth value, a number, or else a text.
fn scalar(word: &str) -> Result<Tag, SnbtErrorKind> {
    match word {
        "true" => return Ok(Tag::Byte(1)),
        "false" => return Ok(Tag::Byte(0)),
        _ => {}
    }
    let text = || Tag::String(word.to_owned());
    let (digits, suffix) = match word.char_indices().next_back() {
        Some((at, c)) if c.is_ascii_alphabetic() => (&word[..at], c.to_ascii_lowercase()),
        _ => (word, ' '),
    };
    let unsigned = digits.strip_prefix(['+', '-']).unwrap_or(digits);
    let is_whole = !unsigned.is_empty() && unsigned.bytes().all(|b| b.is_ascii_digit());
    // Rust also reads `inf` and `nan`, which are words here.
    let is_number = unsigned.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.parse::<f64>().is_ok();
    let range = |tag: Option<Tag>| tag.ok_or(SnbtErrorKind::NumberOutOfRange);
    match suffix {
        'b' if is_whole => range(digits.parse().ok().map(Tag::Byte)),
        's' if is_whole => range(digits.parse().ok().map(Tag::Short)),
        'l' if is_whole => range(digits.parse().ok().map(Tag::Long)),
        ' ' if is_whole => range(digits.parse().ok().map(Tag::Int)),
        'f' if is_number => {
            let number = digits.parse().ok().filter(|n: &f32| n.is_finite());
            range(number.map(Tag::Float))
        }
        'd' | ' ' if is_number => {
            let number = digits.parse().ok().filter(|n: &f64| n.is_finite());
            range(number.map(Tag::Double))
        }
        _ => Ok(text()),
    }
}

/// Writes SNBT that [`parse`] reads back as the same value, except for numbers that are infinite
/// or not a number: SNBT has none, so they come back as texts.
impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Byte(v) => write!(f, "{v}b"),
            Self::Short(v) => write!(f, "{v}s"),
            Self::Int(v) => write!(f, "{v}"),
            Self::Long(v) => write!(f, "{v}L"),
            Self::Float(v) => write!(f, "{v:?}f"),
            Self::Double(v) => write!(f, "{v:?}d"),
            Self::String(v) => write_quoted(v, f),
            Self::Compound(v) => v.fmt(f),
            Self::List(v) => write_all("[", v, "", f),
            Self::ByteArray(v) => write_all("[B;", v, "b", f),
            Self::IntArray(v) => write_all("[I;", v, "", f),
            Self::LongArray(v) => write_all("[L;", v, "L", f),
        }
    }
}

impl fmt::Display for Compound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('{')?;
        for (at, (name, value)) in self.iter().enumerate() {
            if at > 0 {
                f.write_char(',')?;
            }
            if !name.is_empty() && name.chars().all(is_plain) {
                f.write_str(name)?;
            } else {
                write_quoted(name, f)?;
            }
            write!(f, ":{value}")?;
        }
        f.write_char('}')
    }
}

fn write_all<T: fmt::Display>(
    open: &str,
    values: &[T],
    suffix: &str,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    f.write_str(open)?;
    for (at, value) in values.iter().enumerate() {
        let comma = if at > 0 { "," } else { "" };
        write!(f, "{comma}{value}{suffix}")?;
    }
    f.write_char(']')
}

fn write_quoted(text: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_char('"')?;
    for c in text.chars() {
        match c {
            '"' | '\\' => write!(f, "\\{c}")?,
            '\n' => f.write_str("\\n")?,
            c if c.is_control() => write!(f, "\\u{:04x}", u32::from(c))?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

impl fmt::Display for SnbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            SnbtErrorKind::Expected(c) => write!(f, "expected '{c}'")?,
            SnbtErrorKind::ExpectedValue => f.write_str("expected a value")?,
            SnbtErrorKind::OpenText => f.write_str("text without closing quote")?,
            SnbtErrorKind::UnknownEscape => f.write_str("unknown escape")?,
            SnbtErrorKind::NumberOutOfRange => f.write_str("number out of range")?,
            SnbtErrorKind::WrongArrayEntry => f.write_str("wrong entry in an array")?,
            SnbtErrorKind::TrailingText => f.write_str("text after the value")?,
            SnbtErrorKind::TooDeep => f.write_str("nested too deep")?,
            SnbtErrorKind::TooLarge => f.write_str("larger than allowed")?,
        }
        write!(f, " at {}", self.at)
    }
}

impl std::error::Error for SnbtError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::Rng;

    const LIMITS: Limits = Limits::of_bytes(1 << 16);

    #[test]
    fn words_become_the_value_they_look_like() {
        for (text, tag) in [
            ("1", Tag::Int(1)),
            ("-1B", Tag::Byte(-1)),
            ("+7s", Tag::Short(7)),
            ("9L", Tag::Long(9)),
            (".5", Tag::Double(0.5)),
            ("1e3", Tag::Double(1000.0)),
            ("2f", Tag::Float(2.0)),
            ("true", Tag::Byte(1)),
            ("1.2.3", Tag::String("1.2.3".into())),
            ("inf", Tag::String("inf".into())),
            ("b", Tag::String("b".into())),
            ("- ", Tag::String("-".into())),
        ] {
            assert_eq!(parse(text, LIMITS), Ok(tag), "{text}");
        }
    }

    #[test]
    fn written_text_reads_back_as_the_same_value() {
        let text = r#"{a:[1b,2s,3,4L,.5f,1e99d,],"b c":'it''s',}"#;
        assert_eq!(
            parse(text, LIMITS),
            Err(SnbtError {
                at: 37,
                kind: SnbtErrorKind::Expected('}')
            })
        );
        let text = r#" { a : [1b,2s,3,4L,.5f,1e99d,] , "b c" : 'it\'s "\n\u00e4\x07' , n:{'':[B;1,2b],i:[I;],l:[L;3L]}, } "#;
        let tag = parse(text, LIMITS).unwrap();
        let written = tag.to_string();
        assert_eq!(parse(&written, LIMITS), Ok(tag), "{written}");
        assert!(written.starts_with(r#"{a:[1b,2s,3,4L,0.5f,1e99d],"b c":"it's \"\nä\u0007""#));
    }

    #[test]
    fn an_error_tells_the_place() {
        for (text, at, kind) in [
            ("{a:1,b}", 6, SnbtErrorKind::Expected(':')),
            ("{a:}", 3, SnbtErrorKind::ExpectedValue),
            ("[1 2]", 3, SnbtErrorKind::Expected(']')),
            ("{a:'x}", 3, SnbtErrorKind::OpenText),
            (r"'a\q'", 2, SnbtErrorKind::UnknownEscape),
            ("[1,300b]", 3, SnbtErrorKind::NumberOutOfRange),
            ("[I;1,2b]", 5, SnbtErrorKind::WrongArrayEntry),
            ("{} x", 3, SnbtErrorKind::TrailingText),
            ("", 0, SnbtErrorKind::ExpectedValue),
        ] {
            assert_eq!(parse(text, LIMITS), Err(SnbtError { at, kind }), "{text}");
        }
        let deep = "[".repeat(100_000);
        assert_eq!(
            parse(&deep, LIMITS).map_err(|e| e.kind),
            Err(SnbtErrorKind::TooDeep)
        );
        let long = format!("'{}'", "x".repeat(1 << 17));
        assert_eq!(
            parse(&long, LIMITS).map_err(|e| e.kind),
            Err(SnbtErrorKind::TooLarge)
        );
    }

    #[test]
    fn a_value_inside_other_text_ends_where_it_ends() {
        assert_eq!(
            parse_prefix("{a:1},stone", LIMITS).map(|(_, end)| end),
            Ok(5)
        );
    }

    #[test]
    fn random_text_never_panics() {
        let pieces = [
            "{", "}", "[", "]", "B;", ":", ",", "'", "\"", "\\u12", "ä", "1b", "-", "e", " ",
        ];
        for seed in 0..20_000 {
            let mut rng = Rng::new(seed);
            let text: String = (0..12).map(|_| pieces[rng.below(15) as usize]).collect();
            if let Ok(tag) = parse(&text, LIMITS) {
                assert_eq!(parse(&tag.to_string(), LIMITS), Ok(tag), "{text}");
            }
        }
    }
}
