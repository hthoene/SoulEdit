//! Commands that need one certain clipboard take the first of several, and say so.

use soulkit::message::{Message, Tone};

use crate::{Call, Next, Outcome, Task};

/// Work that ends with a line more.
struct Mentioning {
    task: Box<dyn Task>,
    line: Option<Message>,
}

impl Task for Mentioning {
    fn step(&mut self) -> Option<Vec<Message>> {
        let mut lines = self.task.step()?;
        lines.extend(self.line.take());
        Some(lines)
    }

    fn waits(&self) -> bool {
        self.task.waits()
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        self.task.wait(show);
    }

    fn progress(&self) -> Option<Message> {
        self.task.progress()
    }

    fn next(&mut self) -> Option<Next> {
        self.task.next()
    }
}

/// Whether a pattern or mask in a text can refer to the clipboard.
pub fn names_clipboard(text: &str) -> bool {
    // That one takes any of several.
    let text = text.to_ascii_lowercase();
    let text = text.replace("#fullcopy[#c", "");
    text.contains("#clipboard") || text.contains("#copy")
}

/// Adds which clipboard a command has taken to what it tells, if there are several.
pub fn mention(call: &Call<'_>, outcome: Outcome) -> Outcome {
    let several = call.session.with(|session| {
        let all = session.clipboards().filter(|all| all.are_several())?;
        Some((all.more().count() + 1, all.key()?.to_owned()))
    });
    let Some((count, key)) = several else {
        return outcome;
    };
    let line = Message::new("clipboard.first")
        .arg(count)
        .arg(call.shelf().shown(&key))
        .tone(Tone::Quiet);
    match outcome {
        Outcome::Reply(mut lines) => {
            lines.push(line);
            Outcome::Reply(lines)
        }
        Outcome::Later(job) => Outcome::Later(Box::new(move |host| {
            let mut lines = job(host);
            lines.push(line);
            lines
        })),
        Outcome::Work { task, after_edits } => Outcome::Work {
            task: Box::new(Mentioning {
                task,
                line: Some(line),
            }),
            after_edits,
        },
        Outcome::Edit(mut new) => {
            new.add_line(line);
            Outcome::Edit(new)
        }
        other => other,
    }
}
