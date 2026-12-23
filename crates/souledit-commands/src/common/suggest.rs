//! What can be typed next, from the same descriptions the arguments are read with.

use std::borrow::Cow;

use super::args::{Param, Role, assign, is_flags};
use super::caller::Caller;
use super::kind::Rest;
use super::line::{Token, split};

/// Texts that can replace the end of a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// Where the part starts that they replace, in bytes.
    pub start: usize,
    /// The texts.
    pub texts: Vec<String>,
}

impl Suggestions {
    /// The texts as a JSON array, as the server takes them.
    pub fn json(&self) -> String {
        serde_json::Value::from(self.texts.as_slice()).to_string()
    }
}

/// Collects what an argument offers. Only what begins like the typed text is kept.
#[derive(Debug)]
pub struct Offers<'a> {
    /// What the player has typed of this argument so far.
    pub typed: &'a str,
    from: usize,
    found: Vec<(usize, String)>,
}

impl<'a> Offers<'a> {
    fn new(typed: &'a str) -> Self {
        Self {
            typed,
            from: 0,
            found: Vec::new(),
        }
    }

    /// Further offers replace only what stands from this byte on.
    pub fn from(&mut self, from: usize) {
        self.from = from;
    }

    /// Offers a text.
    pub fn add(&mut self, text: &str) {
        if let Some(typed) = self.typed.get(self.from..)
            && matches(text, typed)
        {
            self.found.push((self.from, text.to_owned()));
        }
    }
}

/// Whether a text begins like the typed one, or one of its words does: `pla` finds
/// `minecraft:oak_planks`.
fn matches(text: &str, typed: &str) -> bool {
    let begins = |text: &str| {
        text.get(..typed.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(typed))
    };
    begins(text)
        || text
            .match_indices([':', '_', '/'])
            .any(|(at, _)| begins(&text[at + 1..]))
}

/// What can stand at the end of a line of arguments.
pub fn suggest(params: &[Param], line: &str, caller: &dyn Caller) -> Suggestions {
    let mut tokens = split(line);
    let current = tokens
        .pop_if(|last| last.end() == line.len())
        .unwrap_or(Token {
            start: line.len(),
            raw: "",
            open: None,
            verbatim: false,
        });
    let Ok(before) = assign(params, line, &tokens, 1, caller) else {
        return Suggestions::default();
    };
    let kind = |param: usize| params.get(param).and_then(|param| param.shape.kind());
    if let Some((param, start)) = before.rest {
        let mut offers = Offers::new(&line[start..]);
        if let Some(kind) = kind(param) {
            kind.suggest(caller, &mut offers);
        }
        let found = offers.found.into_iter();
        return collect(line, found.map(|(at, text)| (start + at, text)).collect());
    }

    // The quote a player has begun with is not part of the text yet.
    let begun = current.open == Some(current.start) && current.raw.starts_with(['"', '\'']);
    let typed = if begun {
        Cow::Borrowed(&current.raw[1..])
    } else {
        current.text()
    };
    let mut offers = Offers::new(&typed);
    let mut rest = false;
    let mut flags = Vec::new();
    if let Some(param) = before.awaiting {
        if let Some(kind) = kind(param) {
            kind.suggest(caller, &mut offers);
        }
    } else {
        let dash = current.raw == "-" || is_flags(current.raw);
        if !before.ended && (dash || current.raw.is_empty()) {
            let start = if dash { current.raw } else { "-" };
            for (index, param) in params.iter().enumerate() {
                if let Role::Switch(letter) | Role::Setting(letter) = param.shape.role()
                    && !before.has(index)
                    && !current.raw.contains(letter)
                {
                    flags.push((current.start, format!("{start}{letter}")));
                }
            }
        }
        if !dash {
            for (index, param) in params.iter().enumerate().skip(before.next) {
                if param.shape.role().letter().is_some() {
                    continue;
                }
                if let Some(kind) = kind(index) {
                    offers.from(0);
                    kind.suggest(caller, &mut offers);
                    rest |= kind.rest() != Rest::No;
                }
                if param.shape.role() == Role::Required {
                    break;
                }
            }
        }
    }
    let found = offers.found.into_iter().map(|(at, text)| {
        let at = match at {
            0 => current.start,
            at if begun => current.start + 1 + at,
            at => current.place(at),
        };
        if at > current.start || rest {
            return (at, text);
        }
        (at, quote(current.raw, text))
    });
    collect(line, found.chain(flags).collect())
}

/// Puts a text into quotes if it needs them or the player has begun with one.
fn quote(raw: &str, text: String) -> String {
    let begun = raw.chars().next().filter(|c| matches!(c, '"' | '\''));
    if begun.is_none() && !text.contains(char::is_whitespace) {
        return text;
    }
    let quote = begun.unwrap_or('"');
    let mut quoted = String::from(quote);
    for c in text.chars() {
        if c == quote || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push(quote);
    quoted
}

/// Brings all texts to the same start.
fn collect(line: &str, found: Vec<(usize, String)>) -> Suggestions {
    let Some(start) = found.iter().map(|&(at, _)| at).min() else {
        return Suggestions::default();
    };
    let mut texts: Vec<String> = Vec::with_capacity(found.len());
    for (at, mut text) in found {
        if at > start {
            text.insert_str(0, line.get(start..at).unwrap_or_default());
        }
        texts.push(text);
    }
    Suggestions { start, texts }
}

#[cfg(test)]
mod tests {
    use souledit_core::common::pos::BlockPos;

    use super::super::args::{Ignored, Optional, Or, Required, Setting, Switch, arguments};
    use super::super::caller::View;
    use super::super::kind::{Choice, Coordinates, Diagonals, Directions, OneWorld, SWITCH, Whole};
    use super::super::testing::Somebody;
    use super::*;

    const HERE: Somebody = Somebody {
        body: Some((
            BlockPos::new(1, 2, 3),
            View {
                yaw: 0.0,
                pitch: 0.0,
            },
        )),
    };

    arguments! {
        #[allow(dead_code, reason = "only the description is used")]
        struct Input {
            size: Option<u8> = Optional(Choice(&[(&["small", "s"], 1), (&["very large"], 2)])),
            on: bool = Required(SWITCH),
            ways: Vec<super::super::direction::Direction> = Or(Directions(Diagonals::No), "up"),
            at: Option<BlockPos> = Setting('c', Coordinates),
            world: Option<String> = Setting('w', OneWorld),
            air: bool = Switch('a'),
            _force: () = Ignored('f'),
        }
    }

    /// The whole lines a player can choose from.
    fn lines(line: &str) -> Vec<String> {
        let found = suggest(Input::PARAMS, line, &HERE);
        let start = &line[..found.start];
        found.texts.iter().map(|t| format!("{start}{t}")).collect()
    }

    #[test]
    fn everything_that_can_stand_here_is_offered() {
        assert_eq!(
            lines(""),
            ["small", r#""very large""#, "on", "off", "-c", "-w", "-a"]
        );
        assert_eq!(lines("s"), ["small"]);
        assert_eq!(lines("small o"), ["small on", "small off"]);
        assert_eq!(lines("small O"), ["small on", "small off"]);
    }

    #[test]
    fn typed_quotes_stay() {
        assert_eq!(lines("'ve"), ["'very large'"]);
        assert_eq!(lines(r#""very l"#), [r#""very large""#]);
    }

    #[test]
    fn a_list_offers_its_next_part() {
        assert_eq!(lines("on north,do"), ["on north,down"]);
    }

    #[test]
    fn flags_are_offered_once_and_with_their_values() {
        assert_eq!(lines("on -"), ["on -c", "on -w", "on -a"]);
        assert_eq!(lines("-a on -"), ["-a on -c", "-a on -w"]);
        assert_eq!(lines("on -a"), ["on -ac", "on -aw"]);
        assert_eq!(lines("-c "), ["-c 1,2,3", "-c ~,~,~"]);
        assert_eq!(lines("-w neth"), ["-w minecraft:the_nether"]);
        assert_eq!(lines("on -- -"), Vec::<String>::new());
    }

    #[test]
    fn faulty_lines_get_nothing() {
        assert_eq!(lines("on up 5 "), Vec::<String>::new());
        assert_eq!(lines("-x "), Vec::<String>::new());
        assert_eq!(suggest(&[], "x", &HERE), Suggestions::default());
        let number = [Param {
            name: "count",
            shape: &Required(Whole(1, 5)),
        }];
        assert_eq!(suggest(&number, "", &HERE), Suggestions::default());
    }
}
