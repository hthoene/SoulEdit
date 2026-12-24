//! `/delchunks`: deletes the chunks of the region.

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Setting};
use soulkit::message::Message;

use crate::deletion::{MOST, spread, touched, warning};
use crate::edit::grouped;
use crate::limits::Limit;
use crate::{Call, Command, Failure, NewDeletion, Outcome, SoulEdit};

/// Up to so many chunks are looked at in a tick to tell their exact number.
const COUNTED: u64 = 4_096;

/// A time as `1w3d`, in milliseconds.
#[derive(Clone, Copy, Debug)]
struct Age;

impl Kind<SoulEdit> for Age {
    type Value = u64;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<u64, Fault> {
        let wrong = || Fault::all(text, Message::new("chunk.delchunks.not-age"));
        let mut sum = Some(0_u64);
        let mut number = "";
        let mut rest = text;
        while let Some(unit) = rest.find(|c: char| !c.is_ascii_digit()) {
            (number, rest) = rest.split_at(unit);
            let mut letters = rest.chars();
            let seconds = match letters.next().map(|letter| letter.to_ascii_lowercase()) {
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
        Message::new("chunk.delchunks.age")
    }
}

arguments! {
    struct Input for SoulEdit {
        older: Option<u64> = Setting('o', Age),
    }
}

/// Fails if the server cannot delete chunks.
pub(super) fn check(call: &Call<'_>) -> Result<(), Failure> {
    match call.host.can_delete_chunks() {
        Some(true) => Ok(()),
        Some(false) => Err(Message::new("chunk.delchunks.unsupported").into()),
        None => Err(Message::new("common.starting").into()),
    }
}

pub const COMMAND: Command = Command::with(&["delchunks"], "souledit.chunk.delete", |given, call| {
        let unsaved_ms = Input::read(given)?.older;
        check(call)?;
        let region = call.region()?;
        let mut count = spread(region.shape.bounds());
        let most = call.limits().get(Limit::DeletedChunks).min(MOST);
        let is_exact = count <= COUNTED;
        if is_exact {
            count = touched(&region.shape).len() as u64;
        }
        if count > most {
            let what = Message::new("chunk.delchunks.too-many");
            return Err(what.arg(grouped(count)).arg(grouped(most)).into());
        }
        if call.settings.confirm.delete_chunks {
            call.confirm(|| {
                // Not all of them may be old enough.
                let is_exact = is_exact && unsaved_ms.is_none();
                let count = Message::new(if is_exact {
                    "chunk.delchunks.confirm"
                } else {
                    "chunk.delchunks.confirm-most"
                })
                .arg(grouped(count));
                warning(count, &call.settings.chunks)
            })?;
        }
        Ok(Outcome::DeleteChunks(NewDeletion {
            world: region.world,
            shape: region.shape,
            unsaved_ms,
        }))
    })
.text("chunk.delchunks")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::testing::Server;
    use crate::testing::world::select;

    #[test]
    fn it_tells_how_many_chunks_go_and_asks() {
        let server = Server::new("delchunks");
        select(&server, [-1, 0, 0], [15, 5, 15]);
        let told = server.type_line("/delchunks -o 1w3d");
        assert!(told[0].contains("up to 2 chunks"), "{told:?}");
        assert!(told[0].contains("/restorechunks does for 14 days"), "{told:?}");
        assert!(told[1].contains("//confirm"), "{told:?}");
        assert!(server.deletions.borrow().is_empty());
        server.type_line("//confirm");
        let order = server.deletions.borrow_mut().pop().unwrap();
        assert_eq!(order.unsaved_ms, Some(10 * 86_400_000));

        server.configure("confirm.delete-chunks = false\nlimits.default.max-delete-chunks = 1");
        assert_eq!(server.type_line("/delchunks"), [""; 0]);
        assert_eq!(server.deletions.borrow().len(), 1);
        for wrong in ["d", "3", "3x", "3d4", "99999999999999999999d"] {
            let told = server.type_line(&format!("/delchunks -o {wrong}"));
            assert!(told[0].starts_with("Not a time"), "{wrong}: {told:?}");
        }
    }

    #[test]
    fn limits_and_old_servers_are_told() {
        let mut server = Server::new("delchunks-limits");
        server.denied.push("souledit.limit.unrestricted");
        select(&server, [0, 0, 0], [15, 5, 15]);
        server.configure("limits.default.max-delete-chunks = 0");
        let told = server.type_line("/delchunks");
        assert!(told[0].contains("1 chunks; at most 0"), "{told:?}");
        server.deletes_chunks = Some(false);
        for line in ["/delchunks", "/restorechunks"] {
            assert!(server.type_line(line)[0].contains("newer Soulshale"));
        }
    }
}
