//! Dates as people type them: `2026-01-31 18:30`, `yesterday 2am`, `last friday`, `3 days ago`.

use jiff::civil::{Date, Time, Weekday};
use jiff::{Span, Timestamp, ZonedDateTime};
use souledit_core::snapshot::stamp;

/// So many of a unit.
type Times = fn(i64) -> Option<Span>;

/// The units that lead back from now, with their short forms.
const UNITS: [(&[&str], Times); 7] = [
    (&["second", "sec", "s"], |n| Span::new().try_seconds(n).ok()),
    (&["minute", "min"], |n| Span::new().try_minutes(n).ok()),
    (&["hour", "hr", "h"], |n| Span::new().try_hours(n).ok()),
    (&["day", "d"], |n| Span::new().try_days(n).ok()),
    (&["week", "wk", "w"], |n| Span::new().try_weeks(n).ok()),
    (&["month", "mon"], |n| Span::new().try_months(n).ok()),
    (&["year", "yr", "y"], |n| Span::new().try_years(n).ok()),
];

const DAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Whether a word is a name or its beginning with at least three letters.
fn is_short_for(word: &str, name: &str) -> bool {
    word.len() >= 3 && name.starts_with(word)
}

fn weekday(word: &str) -> Option<Weekday> {
    let mut days = DAYS.iter();
    days.find(|(name, _)| is_short_for(word, name))
        .map(|&(_, day)| day)
}

fn month(word: &str) -> Option<i8> {
    let known = (1..).zip(MONTHS).find(|(_, name)| is_short_for(word, name));
    known.map(|(number, _)| number)
}

/// So many of a unit.
fn span(count: i64, unit: &str) -> Option<Span> {
    let mut units = UNITS.iter();
    let (_, span) = units.find(|(names, _)| {
        names.contains(&unit)
            || unit
                .strip_suffix('s')
                .is_some_and(|one| names.contains(&one))
    })?;
    span(count)
}

/// `18:30`, `18:30:15`, `2am` or `2:30pm`.
fn time(word: &str) -> Option<Time> {
    let half = |ending| word.strip_suffix(ending);
    let (digits, later) = match (half("am"), half("pm")) {
        (Some(digits), _) => (digits, Some(0)),
        (_, Some(digits)) => (digits, Some(12)),
        _ => (word, None),
    };
    let mut parts = digits.split(':').map(|part| {
        let is_number = matches!(part.len(), 1 | 2) && part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse::<i8>().ok()).flatten()
    });
    let hour = parts.next()??;
    let rest: Option<Vec<i8>> = parts.collect();
    let (minute, second) = match rest?[..] {
        [] if later.is_some() => (0, 0),
        [minute] => (minute, 0),
        [minute, second] => (minute, second),
        _ => return None,
    };
    let hour = match later {
        Some(later) if (1..=12).contains(&hour) => hour % 12 + later,
        Some(_) => return None,
        None => hour,
    };
    Time::new(hour, minute, second, 0).ok()
}

/// `31.1.2026`, or `1/31/2026` with the month first.
fn numbers(word: &str) -> Option<Date> {
    let (sign, is_day_first) = if word.contains('.') {
        ('.', true)
    } else {
        ('/', false)
    };
    let mut parts = word.split(sign);
    let mut next = || {
        parts
            .next()
            .filter(|part| part.bytes().all(|b| b.is_ascii_digit()))
    };
    let (first, second, year) = (next()?, next()?, next()?);
    let (first, second) = (first.parse().ok()?, second.parse().ok()?);
    let year = (year.len() == 4).then(|| year.parse().ok())??;
    if parts.next().is_some() {
        return None;
    }
    let (day, month) = if is_day_first {
        (first, second)
    } else {
        (second, first)
    };
    Date::new(year, month, day).ok()
}

/// The day of a month: `5`, `5th`.
fn day_number(word: &str) -> Option<i8> {
    let mut endings = ["st", "nd", "rd", "th"].into_iter();
    let digits = endings
        .find_map(|ending| word.strip_suffix(ending))
        .unwrap_or(word);
    let is_number = matches!(digits.len(), 1 | 2) && digits.bytes().all(|b| b.is_ascii_digit());
    is_number.then(|| digits.parse().ok())?
}

/// What was read so far.
#[derive(Debug, Default)]
struct Moment {
    /// A moment before now, exactly.
    exact: Option<ZonedDateTime>,
    date: Option<Date>,
    time: Option<Time>,
}

/// The moment a text means at `now`, in the time zone of that; `None` if it makes no sense. A day
/// without a time begins at midnight, and a day without a year is the last one.
pub fn moment(text: &str, now: &ZonedDateTime) -> Option<Timestamp> {
    let text = text.trim().to_lowercase();
    // One with a time after it, such as `2026-01-31 2am`, is read word by word.
    if let Some((0, time)) = stamp(&text)
        && text
            .bytes()
            .all(|byte| !byte.is_ascii_alphabetic() || byte == b't')
        && !text.contains(' ')
    {
        return Some(
            time.to_zoned_datetime(now.time_zone().clone())
                .ok()?
                .timestamp(),
        );
    }
    let words = text.split([' ', ',']).filter(|word| !word.is_empty());
    let words: Vec<_> = words
        .filter(|word| !matches!(*word, "at" | "on" | "the" | "of"))
        .collect();
    let mut found = Moment::default();
    let mut rest = &words[..];
    while !rest.is_empty() {
        let taken = found.take(rest, now)?;
        rest = rest.get(taken..)?;
    }
    found.finish(now)
}

/// Sets what was not set before.
fn set<T>(place: &mut Option<T>, value: T) -> Option<()> {
    place.is_none().then(|| *place = Some(value))
}

impl Moment {
    /// Reads the next words and answers how many.
    fn take(&mut self, words: &[&str], now: &ZonedDateTime) -> Option<usize> {
        let today = now.date();
        let &[word, ref rest @ ..] = words else {
            return None;
        };
        let next = rest.first().copied();
        let day = |back: i64| today.checked_sub(span(back, "day")?).ok();
        // The last such day before today, or today itself.
        let last_day = |day: Weekday, from: i64| {
            let back = i64::from(today.weekday().since(day));
            let back = if back < from { back + 7 } else { back };
            today.checked_sub(span(back, "day")?).ok()
        };
        match word {
            "now" => return set(&mut self.exact, now.clone()).map(|()| 1),
            "today" => return set(&mut self.date, today).map(|()| 1),
            "yesterday" => return set(&mut self.date, day(1)?).map(|()| 1),
            "midnight" => return set(&mut self.time, Time::midnight()).map(|()| 1),
            "noon" | "midday" => {
                return set(&mut self.time, Time::constant(12, 0, 0, 0)).map(|()| 1);
            }
            "last" | "past" | "previous" => {
                let next = next?;
                if let Some(day) = weekday(next) {
                    set(&mut self.date, last_day(day, 1)?)?;
                } else {
                    set(&mut self.exact, now.checked_sub(span(1, next)?).ok()?)?;
                }
                return Some(2);
            }
            "a" | "an" | "one" if rest.get(1) == Some(&"ago") => {
                set(&mut self.exact, now.checked_sub(span(1, next?)?).ok()?)?;
                return Some(3);
            }
            _ => {}
        }
        if let Some(day) = weekday(word) {
            return set(&mut self.date, last_day(day, 0)?).map(|()| 1);
        }
        if let Some(time) = time(word) {
            return set(&mut self.time, time).map(|()| 1);
        }
        if let Some((0, time)) = stamp(word) {
            set(&mut self.date, time.date())?;
            if word.len() > 10 {
                set(&mut self.time, time.time())?;
            }
            return Some(1);
        }
        if let Some(date) = numbers(word) {
            return set(&mut self.date, date).map(|()| 1);
        }
        let ago = |count, unit| now.checked_sub(span(count, unit)?).ok();
        if let Ok(count) = word.parse::<u32>()
            && let [unit, "ago", ..] = rest
        {
            return set(&mut self.exact, ago(count.into(), unit)?).map(|()| 3);
        }
        if let (Some(hour), Some("am" | "pm")) = (day_number(word), next) {
            return set(&mut self.time, time(&format!("{hour}{}", next?))?).map(|()| 2);
        }
        let (month, day) = match (month(word), next.and_then(month)) {
            (Some(month), _) => (month, day_number(next?)?),
            (None, Some(month)) => (month, day_number(word)?),
            _ => return None,
        };
        let year = rest.get(1).filter(|word| word.len() == 4);
        let year = year.and_then(|word| word.parse::<i16>().ok());
        let date = if let Some(year) = year {
            Date::new(year, month, day).ok()?
        } else {
            let this = Date::new(today.year(), month, day).ok();
            let this = this.filter(|date| *date <= today);
            this.or_else(|| Date::new(today.year() - 1, month, day).ok())?
        };
        set(&mut self.date, date)?;
        Some(if year.is_some() { 3 } else { 2 })
    }

    fn finish(self, now: &ZonedDateTime) -> Option<Timestamp> {
        let is_empty = self.date.is_none() && self.time.is_none();
        let date = match self.exact {
            Some(exact) if is_empty => return Some(exact.timestamp()),
            Some(_) if self.date.is_some() => return None,
            Some(exact) => Some(exact.date()),
            None if is_empty => return None,
            None => self.date,
        };
        let time = self.time.unwrap_or(Time::midnight());
        let at = |date: Date| {
            date.to_datetime(time)
                .to_zoned_datetime(now.time_zone().clone())
                .ok()
        };
        let Some(date) = date else {
            // A time alone is the last such one.
            let today = at(now.date())?;
            let is_over = today <= *now;
            let moment = if is_over {
                today
            } else {
                at(now.date().yesterday().ok()?)?
            };
            return Some(moment.timestamp());
        };
        Some(at(date)?.timestamp())
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::Rng;

    use super::*;

    fn now() -> ZonedDateTime {
        // A Saturday.
        "2026-01-31T12:00:00+01:00[Europe/Berlin]".parse().unwrap()
    }

    #[test]
    fn what_people_type_is_a_moment() {
        for (text, expected) in [
            ("2026-01-05", "2026-01-05T00:00"),
            ("2026-01-05-18-30-15", "2026-01-05T18:30:15"),
            ("2026-01-05T18:30", "2026-01-05T18:30"),
            ("2026-01-05 18:30", "2026-01-05T18:30"),
            ("2026-01-05 2am", "2026-01-05T02:00"),
            ("5.1.2026", "2026-01-05T00:00"),
            ("1/5/2026 noon", "2026-01-05T12:00"),
            ("now", "2026-01-31T12:00"),
            ("today", "2026-01-31T00:00"),
            ("yesterday at 2:30pm", "2026-01-30T14:30"),
            ("yesterday 2 pm", "2026-01-30T14:00"),
            ("last Monday 2am", "2026-01-26T02:00"),
            ("last saturday", "2026-01-24T00:00"),
            ("saturday", "2026-01-31T00:00"),
            ("fri", "2026-01-30T00:00"),
            ("last week", "2026-01-24T12:00"),
            ("last week 12am", "2026-01-24T00:00"),
            ("3 days ago", "2026-01-28T12:00"),
            ("an hour ago", "2026-01-31T11:00"),
            ("90 min ago", "2026-01-31T10:30"),
            ("10am", "2026-01-31T10:00"),
            ("23:15", "2026-01-30T23:15"),
            ("january 5", "2026-01-05T00:00"),
            ("5th of March", "2025-03-05T00:00"),
            ("5 mar 2024 6pm", "2024-03-05T18:00"),
        ] {
            let found = moment(text, &now()).map(|at| {
                let at = at.to_zoned_datetime(now().time_zone().clone());
                at.strftime("%Y-%m-%dT%H:%M:%S").to_string()
            });
            let expected = if expected.len() == 16 {
                format!("{expected}:00")
            } else {
                expected.into()
            };
            assert_eq!(found, Some(expected), "{text}");
        }
        for text in [
            "",
            "soon",
            "last",
            "3 days",
            "2026-13-40",
            "25:00",
            "13pm",
            "0am",
            "yesterday today",
            "february 30",
            "3 days ago yesterday",
            "99999999999 days ago",
            "4000000000 years ago",
        ] {
            assert_eq!(moment(text, &now()), None, "{text}");
        }
    }

    #[test]
    fn nothing_typed_does_harm() {
        const PIECES: [&str; 20] = [
            "last", "ago", "3", "31", "99999", "days", "monday", "feb", "2026", "-", ":", ".", "/",
            "am", "2am", "é", " ", " ", "now", "month",
        ];
        let mut rng = Rng::new(3);
        for _ in 0..20_000 {
            let count = rng.below(7);
            let text: String = (0..count)
                .filter_map(|_| rng.pick(&PIECES).copied())
                .collect();
            let _ = moment(&text, &now());
        }
    }
}
