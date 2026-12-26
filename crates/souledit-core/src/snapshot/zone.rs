//! Time zones by their names, and that of the server.

use jiff::tz::{Offset, TimeZone};

/// Seconds between two looks at the clock of the server. No summer time is shorter.
const STEP: i64 = 14 * 86_400;
/// How far back and ahead the clock of the server is looked at.
const YEAR: i64 = 366 * 86_400;
const SPAN: [i64; 2] = [-15 * YEAR, 3 * YEAR];

/// A time zone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The one with this name. It is looked up when it is needed, because that reads files.
    Named(String),
    /// This one.
    Known(TimeZone),
}

/// UTC.
impl Default for Zone {
    fn default() -> Self {
        Self::Known(TimeZone::UTC)
    }
}

impl Zone {
    /// The time zone. One that nobody knows any more counts as UTC.
    pub fn find(&self) -> TimeZone {
        match self {
            Self::Named(name) => Self::known(name).unwrap_or(TimeZone::UTC),
            Self::Known(zone) => zone.clone(),
        }
    }

    /// The one of a clock that is `offset` seconds ahead of UTC at a time in seconds since 1970. It
    /// holds for some years around `now`.
    pub fn of_clock(now: i64, offset: impl Fn(i64) -> i32) -> Self {
        let [mut at, end] = SPAN.map(|span| now.saturating_add(span));
        let mut offsets = vec![offset(at)];
        // When another one begins to hold, and its place.
        let mut changes: Vec<(i64, u8)> = Vec::new();
        let mut current = offsets[0];
        while at < end {
            let (mut before, mut after) = (at, at + STEP);
            at = after;
            let new = offset(after);
            if new == current {
                continue;
            }
            while after - before > 1 {
                let middle = before.midpoint(after);
                if offset(middle) == current {
                    before = middle;
                } else {
                    after = middle;
                }
            }
            let place = offsets.iter().position(|&one| one == new);
            let place = place.unwrap_or_else(|| {
                offsets.push(new);
                offsets.len() - 1
            });
            // A zone with so many offsets is none.
            changes.push((after, u8::try_from(place).unwrap_or_default()));
            current = new;
        }
        let zone = TimeZone::tzif("", &tzif(&offsets, &changes));
        let fixed = || TimeZone::fixed(Offset::from_seconds(current).unwrap_or(Offset::UTC));
        Self::Known(zone.unwrap_or_else(|_| fixed()))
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

/// The offsets and when they change in the form in which systems keep time zones (RFC 9636).
fn tzif(offsets: &[i32], changes: &[(i64, u8)]) -> Vec<u8> {
    let head = |changes: usize, offsets: usize| {
        let mut head = b"TZif2".to_vec();
        head.extend([0; 15 + 12]);
        // The names of all of them are one and the same empty text.
        for number in [changes, offsets, 1] {
            head.extend(u32::try_from(number).unwrap_or_default().to_be_bytes());
        }
        head
    };
    // Readers of the first version find only UTC.
    let mut out = head(0, 1);
    out.extend([0; 6 + 1]);
    out.extend(head(changes.len(), offsets.len()));
    out.extend(changes.iter().flat_map(|(at, _)| at.to_be_bytes()));
    out.extend(changes.iter().map(|(_, place)| place));
    for offset in offsets {
        out.extend(offset.to_be_bytes());
        out.extend([0; 2]);
    }
    out.extend([0; 1]);
    // After the last change nothing is known, so its offset goes on.
    out.extend(b"\n\n");
    out
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    #[test]
    fn the_clock_of_the_server_makes_a_time_zone() {
        let now = 1_798_286_400;
        // Berlin in 2025 and 2026, by the times at which summer begins and ends.
        let summers = [
            (1_743_296_400, 1_761_440_400),
            (1_774_746_000, 1_792_890_000),
        ];
        let is_summer = |at| summers.iter().any(|&(from, to)| (from..to).contains(&at));
        let offset = |at| if is_summer(at) { 7200 } else { 3600 };
        let zone = Zone::of_clock(now, offset).find();
        for (from, to) in summers {
            for at in [from - 1, from, from + 9_999_999, to - 1, to, to + 9_999_999] {
                let time = Timestamp::from_second(at).unwrap();
                assert_eq!(zone.to_offset(time).seconds(), offset(at), "{time}");
            }
        }
        let time = "2026-07-01T18:30:00".parse().unwrap();
        let time = zone.to_timestamp(time).unwrap();
        assert_eq!(time.to_string(), "2026-07-01T16:30:00Z");
        let fixed = Zone::of_clock(now, |_| -12_600).find();
        assert_eq!(fixed.to_offset(Timestamp::UNIX_EPOCH).seconds(), -12_600);
    }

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
