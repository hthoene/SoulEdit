//! Time zones by their names.

use jiff::tz::{Offset, TimeZone};

/// A time zone that is looked up when it is needed, because that reads files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zone(Option<String>);

impl Zone {
    /// The one with this name, or that of the system.
    pub const fn named(name: Option<String>) -> Self {
        Self(name)
    }

    /// The time zone. One that nobody knows any more counts as that of the system.
    pub fn find(&self) -> TimeZone {
        let known = self.0.as_deref().and_then(Self::known);
        known.unwrap_or_else(|| TimeZone::try_system().unwrap_or(TimeZone::UTC))
    }

    /// What a text such as `Europe/Berlin`, `UTC` or `+02:00` stands for.
    pub fn known(text: &str) -> Option<TimeZone> {
        if text.eq_ignore_ascii_case("utc") || text.eq_ignore_ascii_case("z") {
            return Some(TimeZone::UTC);
        }
        let (sign, digits) = match text.as_bytes().first()? {
            b'+' => (1, &text[1..]),
            b'-' => (-1, &text[1..]),
            _ => return TimeZone::get(text).ok(),
        };
        let (hours, minutes) = match digits.split_once(':') {
            Some(parts) => parts,
            None if digits.len() == 4 => digits.split_at_checked(2)?,
            None => (digits, "0"),
        };
        let number = |text: &str, most: i32| {
            let is_number = matches!(text.len(), 1 | 2) && text.bytes().all(|b| b.is_ascii_digit());
            let number = is_number.then(|| text.parse::<i32>().ok())?;
            number.filter(|&number| number <= most)
        };
        let seconds = number(hours, 18)? * 3600 + number(minutes, 59)? * 60;
        Some(TimeZone::fixed(Offset::from_seconds(sign * seconds).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_have_names_or_a_distance() {
        let distance = |text| {
            let zone = Zone::known(text)?;
            Some(
                zone.to_offset("2026-07-01T00:00:00Z".parse().unwrap())
                    .seconds(),
            )
        };
        for (text, expected) in [
            ("UTC", Some(0)),
            ("+2", Some(7200)),
            ("-03:30", Some(-12600)),
            ("+0530", Some(19800)),
            ("Europe/Berlin", Some(7200)),
            ("", None),
            ("+", None),
            ("+99", None),
            ("+1:2:3", None),
            ("Mars/Base", None),
            ("+é0", None),
        ] {
            assert_eq!(distance(text), expected, "{text}");
        }
    }
}
