//! How long ago something was, as players type it.

use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use crate::SoulEdit;

/// A time as `1w3d`, in milliseconds. A year has 365 days.
#[derive(Clone, Copy, Debug)]
pub struct Age;

impl Kind<SoulEdit> for Age {
    type Value = u64;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<u64, Fault> {
        let wrong = || Fault::all(text, Message::new("common.no-age"));
        let mut sum = Some(0_u64);
        let mut number = "";
        let mut rest = text;
        while let Some(unit) = rest.find(|c: char| !c.is_ascii_digit()) {
            (number, rest) = rest.split_at(unit);
            let mut letters = rest.chars();
            let seconds = match letters.next().map(|letter| letter.to_ascii_lowercase()) {
                Some('y') => 31_536_000,
                Some('w') => 604_800,
                Some('d') => 86_400,
                Some('h') => 3_600,
                Some('m') => 60,
                Some('s') => 1,
                _ => return Err(wrong()),
            };
            rest = letters.as_str();
            let part = number.parse::<u64>().ok();
            let part = part.and_then(|number| number.checked_mul(seconds * 1_000));
            sum = sum.zip(part).and_then(|(sum, part)| sum.checked_add(part));
        }
        // Something has to stand there, and nothing behind the last letter.
        sum.filter(|_| !number.is_empty() && rest.is_empty())
            .ok_or_else(wrong)
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for age in ["7d", "30d", "12h"] {
            offers.add(age);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.age")
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    use super::*;

    #[test]
    fn times_are_sums_of_units() {
        let server = Server::new("age");
        let read = |text| Age.parse(text, &server).ok();
        assert_eq!(read("3d4h"), Some((3 * 24 + 4) * 3_600_000));
        assert_eq!(read("1Y2w5m7s"), Some((379 * 86_400 + 307) * 1_000));
        for wrong in ["", "d", "3", "3d4", "3x", "-3d"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
