//! Texts for players: keys of the language files with arguments, colours and clicks. The server
//! fills in the text in the language of each player.

use std::borrow::Cow;

use souledit_core::common::shared::Text;

/// A text for a player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// What it says.
    pub content: Content,
    /// How it looks.
    pub tone: Tone,
    /// What a click does.
    pub click: Option<Click>,
}

/// What a message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// The same in every language: names, numbers, typed text.
    Text(String),
    /// A key of the language files, without the plugin's name, and what its `%s` stand for.
    Key(Cow<'static, str>, Vec<Message>),
    /// Several messages in a row.
    Parts(Vec<Message>),
}

/// How a message looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// As the message around it.
    #[default]
    Plain,
    /// Something went wrong.
    Error,
    /// The faulty place in what the player typed.
    Marked,
    /// Less important.
    Quiet,
    /// Something to notice or to click.
    Accent,
}

/// What a click on a message does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Runs a command, given with its slash.
    Run(String),
    /// Puts a command into the chat field.
    Suggest(String),
    /// Copies a text.
    Copy(String),
}

impl Message {
    /// A text of the language files.
    pub fn new(key: impl Into<Cow<'static, str>>) -> Self {
        Self::of(Content::Key(key.into(), Vec::new()))
    }

    /// The same text in every language.
    pub fn text(text: impl Into<String>) -> Self {
        Self::of(Content::Text(text.into()))
    }

    /// Several messages in a row.
    pub fn join(parts: impl IntoIterator<Item = Message>) -> Self {
        Self::of(Content::Parts(parts.into_iter().collect()))
    }

    const fn of(content: Content) -> Self {
        Self {
            content,
            tone: Tone::Plain,
            click: None,
        }
    }

    /// Adds what the next `%s` stands for, or one more part.
    #[must_use]
    pub fn arg(mut self, arg: impl Into<Message>) -> Self {
        match &mut self.content {
            Content::Key(_, args) | Content::Parts(args) => args.push(arg.into()),
            Content::Text(_) => {}
        }
        self
    }

    /// The same message in another tone.
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// The same message with a click.
    #[must_use]
    pub fn click(mut self, click: Click) -> Self {
        self.click = Some(click);
        self
    }

    /// The message without colours, for the console. `pattern` gives the text of a key; a key
    /// without one stands for itself.
    pub fn render(&self, pattern: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        self.write(pattern, &mut out);
        out
    }

    fn write(&self, pattern: &dyn Fn(&str) -> Option<String>, out: &mut String) {
        match &self.content {
            Content::Text(text) => out.push_str(text),
            Content::Parts(parts) => parts.iter().for_each(|part| part.write(pattern, out)),
            Content::Key(key, args) => match pattern(key) {
                Some(text) => fill(&text, out, &mut |index, out| {
                    if let Some(arg) = args.get(index) {
                        arg.write(pattern, out);
                    }
                }),
                None => out.push_str(key),
            },
        }
    }
}

/// Copies a pattern of a language file and calls `arg` for each `%s` and `%1$s`.
fn fill(pattern: &str, out: &mut String, arg: &mut dyn FnMut(usize, &mut String)) {
    let mut rest = pattern;
    let mut next = 0;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if let Some(tail) = after.strip_prefix('s') {
            arg(next, out);
            next += 1;
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('%') {
            out.push('%');
            rest = tail;
        } else if let (Ok(number @ 1..), Some(tail)) = (
            after[..digits].parse::<usize>(),
            after[digits..].strip_prefix("$s"),
        ) {
            arg(number - 1, out);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
}

impl From<Text> for Message {
    fn from(text: Text) -> Self {
        text.args.into_iter().fold(Self::new(text.key), Self::arg)
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self::text(text)
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

macro_rules! from_numbers {
    ($($number:ty),*) => {$(
        impl From<$number> for Message {
            fn from(number: $number) -> Self {
                Self::text(number.to_string())
            }
        }
    )*};
}
from_numbers!(i32, i64, u32, u64, usize, f64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_fill_patterns_in_order_and_by_number() {
        let pattern = |key: &str| match key {
            "outer" => Some("100%% of %2$s, not %1$s: %s 5%".to_owned()),
            "inner" => Some("<%s>".to_owned()),
            _ => None,
        };
        let message = Message::new("outer")
            .arg("a%s")
            .arg(Message::new("inner").arg(7_u32));
        assert_eq!(message.render(&pattern), "100% of <7>, not a%s: a%s 5%");
        assert_eq!(Message::new("unknown").render(&pattern), "unknown");
    }
}
