//! The colours of all messages, by what kind of message it is. Commands name a [`Tone`], never a
//! colour. The defaults are the colours builders know from WorldEdit.

use soulkit::config::ChatColor;
use soulkit::message::Tone;
use soulkit::palette::{Color, Palette};
use soulkit::settings;

settings! {
    /// The colours of messages: black, dark_blue, dark_green, dark_aqua, dark_red, dark_purple, gold,
    /// gray, dark_gray, blue, green, aqua, red, light_purple, yellow, white, any other as "#ffaa00", or
    /// "none" for the colour of the message around it.
    pub struct Colors {
        /// What a command or a click has done or found.
        result: Option<Color> = Some(Color::LightPurple) => ChatColor,
        /// What went wrong or was left out, and the faulty place in what was typed.
        error: Option<Color> = Some(Color::Red) => ChatColor,
        /// Hints and explanations.
        hint: Option<Color> = Some(Color::Gray) => ChatColor,
        /// Titles of lists.
        heading: Option<Color> = Some(Color::LightPurple) => ChatColor,
        /// The lines on both sides of a title and of the page number. "none" leaves them out.
        heading_line: Option<Color> = Some(Color::Yellow) => ChatColor,
        /// Descriptions in lists, titles of the help, and settings in force.
        description: Option<Color> = Some(Color::White) => ChatColor,
        /// What a value belongs to, the page number, and the brackets of a usage.
        label: Option<Color> = Some(Color::Yellow) => ChatColor,
        /// Numbers that stand out in their line.
        value: Option<Color> = Some(Color::Gold) => ChatColor,
        /// Names in lists and commands, most of them to click on.
        name: Option<Color> = Some(Color::Gold) => ChatColor,
        /// Commands a message offers to type or click.
        command: Option<Color> = Some(Color::Aqua) => ChatColor,
        /// Where a block is, in what /tool info tells.
        place: Option<Color> = Some(Color::Blue) => ChatColor,
        /// Names of schematics.
        schematic: Option<Color> = Some(Color::DarkGreen) => ChatColor,
    }
}

impl Colors {
    /// Which tone has which colour.
    pub const fn palette(&self) -> Palette {
        Palette::new()
            .with(Tone::Plain, self.result)
            .with(Tone::Error, self.error)
            .with(Tone::Marked, self.error)
            .with(Tone::Quiet, self.hint)
            .with(Tone::Heading, self.heading)
            .with(Tone::Line, self.heading_line)
            .with(Tone::Neutral, self.description)
            .with(Tone::Label, self.label)
            .with(Tone::Value, self.value)
            .with(Tone::Accent, self.name)
            .with(Tone::Command, self.command)
            .with(Tone::Place, self.place)
            .with(Tone::Saved, self.schematic)
    }
}

#[cfg(test)]
mod tests {
    use soulkit::config::Section as _;

    use crate::settings::{FILE, Settings};

    use super::*;

    #[test]
    fn an_admin_changes_the_color_of_a_kind_of_message() {
        let text = "[colors]\nresult = \"#FFAA00\"\nheading-line = \"none\"\nhint = \"grey\"";
        let (settings, problems) = Settings::parse(FILE, text);
        let palette = settings.colors.palette();
        assert_eq!(palette.color(Tone::Plain), Some(Color::Rgb(0xff_aa_00)));
        assert_eq!(palette.color(Tone::Line), None);
        assert_eq!(palette.color(Tone::Marked), Some(Color::Red));
        // A wrong one keeps its default.
        assert_eq!(palette.color(Tone::Quiet), Some(Color::Gray));
        assert_eq!((problems.len(), problems[0].line), (1, Some(4)));
    }
}
