//! What is wrong with a typed line, and where.

use std::ops::Range;

use super::message::{Message, Tone};

/// Characters shown before the faulty place.
const CONTEXT: usize = 40;

/// Something wrong with a typed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The faulty bytes of the text. What lies behind the end counts as the end.
    pub at: Range<usize>,
    /// What is wrong and what to type instead.
    pub what: Message,
}

impl Fault {
    /// A fault at some bytes of the text.
    pub fn new(at: Range<usize>, what: Message) -> Self {
        Self { at, what }
    }

    /// A fault of a whole text.
    pub fn all(text: &str, what: Message) -> Self {
        Self::new(0..text.len(), what)
    }

    /// Something that is missing at the end.
    pub fn end(what: Message) -> Self {
        Self::new(usize::MAX..usize::MAX, what)
    }

    /// The typed line with the faulty place marked. `command` is what stands before `line`.
    pub fn mark(&self, command: &str, line: &str) -> Message {
        let place = |at: usize| {
            let at = at.min(line.len());
            (0..=at)
                .rev()
                .find(|&at| line.is_char_boundary(at))
                .unwrap_or(0)
        };
        let (start, end) = (place(self.at.start), place(self.at.end.max(self.at.start)));
        let skip = line[..start]
            .char_indices()
            .rev()
            .nth(CONTEXT - 1)
            .map_or(0, |(at, _)| at);
        let before = if skip == 0 {
            format!("{command} {}", &line[..start])
        } else {
            format!("…{}", &line[skip..start])
        };
        let rest = line[end..].chars();
        let mut after: String = rest.clone().take(CONTEXT).collect();
        if rest.count() > CONTEXT {
            after.push('…');
        }
        Message::join([
            Message::text(before).tone(Tone::Quiet),
            Message::text(&line[start..end]).tone(Tone::Marked),
            Message::new("common.here").tone(Tone::Error),
            Message::text(after).tone(Tone::Quiet),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(at: Range<usize>, line: &str) -> String {
        Fault::new(at, Message::text(""))
            .mark("//set", line)
            .render(&|_| Some("←".to_owned()))
    }

    #[test]
    fn the_faulty_place_is_marked() {
        assert_eq!(marked(6..9, "stone abc d"), "//set stone abc← d");
        assert_eq!(marked(usize::MAX..usize::MAX, "stone"), "//set stone←");
    }

    #[test]
    fn long_lines_are_cut_around_the_place() {
        let line = format!("{}é{}", "a".repeat(100), "b".repeat(100));
        let shown = marked(100..102, &line);
        assert_eq!(shown, format!("…{}é←{}…", "a".repeat(40), "b".repeat(40)));
    }
}
