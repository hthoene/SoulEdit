//! Reads settings from TOML. A wrong value is reported with key and line and changes nothing.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::ops::RangeInclusive;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::message::Message;

/// Something wrong in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file.
    pub file: String,
    /// The line, from 1; `None` if it concerns the whole file.
    pub line: Option<usize>,
    /// The key; empty if there is none.
    pub key: String,
    /// What is wrong.
    pub what: Message,
}

impl Problem {
    /// The problem as one line.
    pub fn message(&self) -> Message {
        let place = match self.line {
            Some(line) => format!("{}:{line}", self.file),
            None => self.file.clone(),
        };
        let message = Message::text(place).tone(super::message::Tone::Accent);
        let mut parts = vec![message, Message::text(": ")];
        if !self.key.is_empty() {
            parts.push(Message::text(format!("{}: ", self.key)));
        }
        parts.push(self.what.clone());
        Message::join(parts)
    }
}

/// The values of a file that nobody has asked for yet, and what was wrong so far.
#[derive(Debug)]
pub struct Reader<'a> {
    file: &'a str,
    text: &'a str,
    values: BTreeMap<String, Spanned<DeValue<'a>>>,
    problems: Vec<Problem>,
}

impl<'a> Reader<'a> {
    /// Reads the text of a file. If it is no TOML, that is the only problem and all settings
    /// keep their values.
    pub fn new(file: &'a str, text: &'a str) -> Self {
        let mut reader = Self {
            file,
            text,
            values: BTreeMap::new(),
            problems: Vec::new(),
        };
        match DeTable::parse(text) {
            Ok(table) => flatten("", table.into_inner(), &mut reader.values),
            Err(error) => {
                let what = Message::new("common.config.syntax").arg(error.message());
                let line = error.span().map(|span| line(text, span.start));
                reader.problem(line, String::new(), what);
            }
        }
        reader
    }

    fn problem(&mut self, line: Option<usize>, key: String, what: Message) {
        self.problems.push(Problem {
            file: self.file.to_owned(),
            line,
            key,
            what,
        });
    }

    fn value<T>(
        &mut self,
        key: &str,
        into: &mut T,
        read: impl FnOnce(&DeValue<'_>) -> Result<T, Message>,
    ) {
        let Some(value) = self.values.remove(key) else {
            return;
        };
        match read(value.get_ref()) {
            Ok(value) => *into = value,
            Err(what) => {
                let line = line(self.text, value.span().start);
                self.problem(Some(line), key.to_owned(), what);
            }
        }
    }

    /// `true` or `false`.
    pub fn switch(&mut self, key: &str, into: &mut bool) {
        self.value(key, into, |value| {
            value
                .as_bool()
                .ok_or_else(|| Message::new("common.config.not-switch"))
        });
    }

    /// A whole number in a range.
    pub fn whole<T>(&mut self, key: &str, into: &mut T, range: RangeInclusive<T>)
    where
        T: Copy + PartialOrd + Display + TryFrom<i64>,
    {
        self.value(key, into, |value| {
            value
                .as_integer()
                .and_then(|n| i64::from_str_radix(n.as_str(), n.radix()).ok())
                .and_then(|number| T::try_from(number).ok())
                .filter(|number| range.contains(number))
                .ok_or_else(|| {
                    Message::new("common.config.not-whole")
                        .arg(range.start().to_string())
                        .arg(range.end().to_string())
                })
        });
    }

    /// One of some words.
    pub fn choice<T: Copy>(&mut self, key: &str, into: &mut T, words: &[(&str, T)]) {
        self.value(key, into, |value| {
            words
                .iter()
                .find(|(word, _)| value.as_str() == Some(*word))
                .map(|&(_, value)| value)
                .ok_or_else(|| {
                    let words: Vec<_> = words
                        .iter()
                        .map(|(word, _)| format!("\"{word}\""))
                        .collect();
                    Message::new("common.not-in-list").arg(words.join(", "))
                })
        });
    }

    /// The id of something in the game; `minecraft:` may be missing.
    pub fn id(&mut self, key: &str, into: &mut String) {
        self.value(key, into, |value| {
            let text = value.as_str().unwrap_or_default();
            let (space, name) = text.split_once(':').unwrap_or(("minecraft", text));
            let valid = |text: &str, more: &[u8]| {
                let known =
                    |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || more.contains(&b);
                !text.is_empty() && text.bytes().all(known)
            };
            if valid(space, b"_-.") && valid(name, b"_-./") {
                Ok(format!("{space}:{name}"))
            } else {
                Err(Message::new("common.config.not-id"))
            }
        });
    }

    /// The names of the tables below a table that hold a value nobody has asked for yet.
    pub fn tables(&self, table: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .values
            .keys()
            .filter_map(|key| key.strip_prefix(table)?.strip_prefix('.')?.rsplit_once('.'))
            .map(|(name, _)| name.to_owned())
            .collect();
        names.dedup();
        names
    }

    /// Everything that was wrong. Values nobody has asked for are unknown keys.
    pub fn finish(mut self) -> Vec<Problem> {
        for (key, value) in std::mem::take(&mut self.values) {
            let line = line(self.text, value.span().start);
            self.problem(Some(line), key, Message::new("common.config.unknown-key"));
        }
        self.problems.sort_by_key(|problem| problem.line);
        self.problems
    }
}

fn flatten<'a>(above: &str, table: DeTable<'a>, out: &mut BTreeMap<String, Spanned<DeValue<'a>>>) {
    for (key, value) in table {
        let path = if above.is_empty() {
            key.get_ref().to_string()
        } else {
            format!("{above}.{}", key.get_ref())
        };
        let span = value.span();
        match value.into_inner() {
            DeValue::Table(table) => flatten(&path, table, out),
            value => {
                out.insert(path, Spanned::new(span, value));
            }
        }
    }
}

/// The number of the line a byte is in.
pub(super) fn line(text: &str, at: usize) -> usize {
    let before = text.as_bytes().iter().take(at);
    before.filter(|&&byte| byte == b'\n').count() + 1
}

#[cfg(test)]
mod tests {
    use souledit_core::common::testing::Rng;

    use super::*;

    fn problems(reader: Reader<'_>) -> Vec<(Option<usize>, String, String)> {
        let problems = reader.finish().into_iter();
        problems
            .map(|p| (p.line, p.key, p.what.render(&|_| None)))
            .collect()
    }

    #[test]
    fn values_replace_defaults_and_wrong_ones_do_not() {
        let text = "a = 0x10\nb.c = true\n[d]\ne = \"two\"\nf = 99\ng = 'x'\n[d.h]\ni = 1";
        let mut reader = Reader::new("config.toml", text);
        let (mut a, mut c, mut e, mut f, mut g, mut missing) = (1_u32, false, 1, 5_i64, 7, 3_u8);
        reader.whole("a", &mut a, 0..=20);
        reader.switch("b.c", &mut c);
        reader.choice("d.e", &mut e, &[("one", 1), ("two", 2)]);
        reader.whole("d.f", &mut f, 0..=10);
        reader.choice("d.g", &mut g, &[("one", 1)]);
        reader.whole("missing", &mut missing, 0..=9);
        assert_eq!((a, c, e, f, g, missing), (16, true, 2, 5, 7, 3));
        assert_eq!(reader.tables("d"), ["h"]);
        assert_eq!(
            problems(reader),
            [
                (Some(5), "d.f".into(), "common.config.not-whole".into()),
                (Some(6), "d.g".into(), "common.not-in-list".into()),
                (Some(8), "d.h.i".into(), "common.config.unknown-key".into()),
            ]
        );
    }

    #[test]
    fn a_broken_file_is_one_problem_with_its_line() {
        let reader = Reader::new("config.toml", "a = 1\nb = = 2\nc = 3");
        let problems = problems(reader);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].0, Some(2));
    }

    #[test]
    fn damaged_files_do_no_harm() {
        let text = include_str!("config.rs").as_bytes();
        let mut random = Rng::new(7);
        for _ in 0..200 {
            let start = random.below(u32::try_from(text.len()).unwrap()) as usize;
            let end = (start + random.below(60) as usize).min(text.len());
            let text = String::from_utf8_lossy(&text[start..end]);
            Reader::new("config.toml", &text).finish();
        }
    }
}
