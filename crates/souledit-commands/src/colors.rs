//! The colours of all messages, by what kind of message it is. Commands name a [`Tone`], never a
//! colour. The defaults are the colours builders know from WorldEdit.

use soulkit::config::ChatStyle;
use soulkit::message::Tone;
use soulkit::palette::{Color, Palette, Style};
use soulkit::settings;

settings! {
    /// The colours of messages: black, dark_blue, dark_green, dark_aqua, dark_red, dark_purple, gold,
    /// gray, dark_gray, blue, green, aqua, red, light_purple, yellow, white, any other as "#ffaa00", or
    /// "none" for the colour of the message around it. With " bold" behind it the text is bold, such as
    /// "gold bold".
    pub struct Colors {
        /// What a command or a click has done or found.
        result: Style = Style::of(Color::LightPurple) => ChatStyle,
        /// What went wrong or was left out, and the faulty place in what was typed.
        error: Style = Style::of(Color::Red) => ChatStyle,
        /// Hints and explanations.
        hint: Style = Style::of(Color::Gray) => ChatStyle,
        /// Titles of lists.
        heading: Style = Style::of(Color::LightPurple) => ChatStyle,
        /// The lines on both sides of a title and of the page number. "none" leaves them out.
        heading_line: Style = Style::of(Color::Yellow) => ChatStyle,
        /// Descriptions in lists, titles of the help, and settings in force.
        description: Style = Style::of(Color::White) => ChatStyle,
        /// What a value belongs to, the page number, and the brackets of a usage.
        label: Style = Style::of(Color::Yellow) => ChatStyle,
        /// Numbers that stand out in their line.
        value: Style = Style::of(Color::Gold) => ChatStyle,
        /// Names in lists and commands, most of them to click on.
        name: Style = Style::of(Color::Gold) => ChatStyle,
        /// Commands a message offers to type or click.
        command: Style = Style::of(Color::Aqua) => ChatStyle,
        /// Where a block is, in what /tool info tells.
        place: Style = Style::of(Color::Blue) => ChatStyle,
        /// Names of schematics.
        schematic: Style = Style::of(Color::DarkGreen) => ChatStyle,
    }
}

impl Colors {
    /// Which tone has which colour.
    pub const fn palette(&self) -> Palette {
        Palette::new()
            .with_style(Tone::Plain, self.result)
            .with_style(Tone::Error, self.error)
            .with_style(Tone::Marked, self.error)
            .with_style(Tone::Quiet, self.hint)
            .with_style(Tone::Heading, self.heading)
            .with_style(Tone::Line, self.heading_line)
            .with_style(Tone::Neutral, self.description)
            .with_style(Tone::Label, self.label)
            .with_style(Tone::Value, self.value)
            .with_style(Tone::Accent, self.name)
            .with_style(Tone::Command, self.command)
            .with_style(Tone::Place, self.place)
            .with_style(Tone::Saved, self.schematic)
    }
}

#[cfg(test)]
mod tests {
    use soulkit::config::Section as _;

    use crate::settings::{FILE, Settings};

    use super::*;

    #[test]
    fn an_admin_changes_the_color_of_a_kind_of_message() {
        let text = "[colors]\nresult = \"#FFAA00\"\nheading-line = \"none\"\nname = \"gold bold\"\nhint = \"grey\"";
        let (settings, problems) = Settings::parse(FILE, text);
        let palette = settings.colors.palette();
        assert_eq!(palette.color(Tone::Plain), Some(Color::Rgb(0xff_aa_00)));
        assert_eq!(palette.color(Tone::Line), None);
        assert_eq!(palette.style(Tone::Accent), Style::of(Color::Gold).bold());
        assert_eq!(palette.color(Tone::Marked), Some(Color::Red));
        // A wrong one keeps its default.
        assert_eq!(palette.color(Tone::Quiet), Some(Color::Gray));
        assert_eq!((problems.len(), problems[0].line), (1, Some(5)));
    }
}
