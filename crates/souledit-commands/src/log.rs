//! The file of `log.file`: what was typed, by whom and when.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use jiff::Timestamp;
use souledit_core::snapshot::Zone;

/// So many bytes wait at most, for a disk that does not keep up or is full.
const MOST_WAITING: usize = 4 << 20;

/// Lines on their way to the file.
#[derive(Debug, Default)]
pub struct CommandLog(Mutex<Waiting>);

#[derive(Debug, Default)]
struct Waiting {
    lines: String,
    /// How many had no room.
    lost: u64,
}

impl CommandLog {
    /// Adds a line with the time in front, in the time zone of the system. Touches no file.
    pub fn add(&self, now: SystemTime, line: &str) {
        let mut waiting = self.waiting();
        if waiting.lines.len() + line.len() > MOST_WAITING {
            waiting.lost += 1;
            return;
        }
        let now = Timestamp::try_from(now).unwrap_or_default();
        let now = now.to_zoned_datetime(Zone::named(None).find());
        // Writing to a text cannot fail.
        let _ = write!(waiting.lines, "{} ", now.strftime("%Y-%m-%d %H:%M:%S"));
        for c in line.chars() {
            // One command is one line, whatever somebody types.
            if c.is_control() {
                waiting.lines.extend(c.escape_default());
            } else {
                waiting.lines.push(c);
            }
        }
        waiting.lines.push('\n');
    }

    /// Appends what waits to the file and makes its folder. It is opened anew each time, so that
    /// another program can move it away. After an error the lines wait on. Touches files; not twice
    /// at once.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        let Waiting { mut lines, lost } = std::mem::take(&mut *self.waiting());
        if lost > 0 {
            let _ = writeln!(lines, "({lost} commands are missing here)");
        }
        if lines.is_empty() {
            return Ok(());
        }
        let written = append(file, &lines);
        if written.is_err() {
            let mut waiting = self.waiting();
            lines.push_str(&waiting.lines);
            waiting.lines = lines;
        }
        written
    }

    /// Forgets what waits.
    pub fn clear(&self) {
        *self.waiting() = Waiting::default();
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn append(file: &Path, lines: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(file)?;
    file.write_all(lines.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use soulkit::testing::folder;

    use super::{CommandLog, MOST_WAITING};

    #[test]
    fn lines_are_added_to_the_file_and_wait_if_that_fails() {
        let folder = folder("command-log");
        let (file, log) = (folder.join("logs/commands.log"), CommandLog::default());
        let add = |line: &str| log.add(SystemTime::now(), line);
        let read = || {
            let text = std::fs::read_to_string(&file).unwrap();
            let lines = text.lines().map(|line| line[20..].to_owned());
            lines.collect::<Vec<_>>()
        };
        log.write(&file).unwrap();
        assert!(!file.exists(), "nothing was typed");
        add("Kim: //set stone");
        log.write(&file).unwrap();
        add("Kim: //set a\nLeo: //undo");
        assert!(log.write(&folder).is_err(), "that is a folder");
        add("Leo: //redo");
        log.write(&file).unwrap();
        assert_eq!(
            read(),
            [
                "Kim: //set stone",
                "Kim: //set a\\nLeo: //undo",
                "Leo: //redo"
            ]
        );
        add(&"x".repeat(MOST_WAITING));
        log.write(&file).unwrap();
        assert_eq!(read().len(), 4);
    }
}
