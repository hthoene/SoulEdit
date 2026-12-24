//! The table of measured colours in the plugin's folder, which `scripts/block-colors.py` makes.

use std::fs::File;
use std::io::{self, ErrorKind, Read as _};
use std::path::Path;

use souledit_core::common::state::{BlockColors, Measured, StateTable, TableFault};
use soulkit::files::Problem;
use soulkit::message::Message;

const FILE: &str = "block-colors.txt";

/// Many times what a table of the whole game takes.
const MAX_BYTES: u64 = 1 << 20;
/// So many mistakes are named; of the others only the number.
const NAMED: usize = 5;

/// Reads the table, if there is one. What is wrong in it is left out. Touches files.
pub fn read(folder: &Path) -> (BlockColors, Vec<Problem>) {
    let bytes = match bytes(&folder.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Default::default(),
        Err(error) => return (BlockColors::default(), vec![Problem::failed(FILE, &error)]),
    };
    let is_whole = bytes.len() as u64 <= MAX_BYTES;
    let table = is_whole.then(|| Measured::read(&String::from_utf8_lossy(&bytes)));
    match table.unwrap_or(Err(TableFault::NoTable)) {
        Ok((measured, faults)) => {
            let problems = faults.iter().map(problem).collect();
            (BlockColors::new(measured), some(problems))
        }
        Err(fault) => (BlockColors::default(), vec![problem(&fault)]),
    }
}

fn bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// What does not fit to the blocks of the server.
pub fn unfit(colors: &BlockColors, table: &StateTable) -> Vec<Problem> {
    let Some(measured) = colors.measured() else {
        return Vec::new();
    };
    if !measured.is_for(table) {
        let what = Message::new("common.block-colors.outdated").arg(measured.game());
        return vec![Problem::of(FILE, what)];
    }
    let names = measured.names().filter(|name| table.find(name).is_none());
    let mut names: Vec<_> = names.collect();
    names.sort_unstable();
    let unknown = |name| Message::new("common.config.unknown-block").arg(name);
    let problems = names.into_iter().map(unknown);
    some(problems.map(|what| Problem::of(FILE, what)).collect())
}

fn problem(fault: &TableFault) -> Problem {
    let (line, what) = match fault {
        TableFault::NoTable => (None, Message::new("common.block-colors.no-table")),
        TableFault::Line(line) => (Some(*line), Message::new("common.block-colors.line")),
        TableFault::Twice(line, name) => {
            let what = Message::new("common.block-colors.twice").arg(name.as_str());
            (Some(*line), what)
        }
        TableFault::Count { told, found } => {
            let what = Message::new("common.block-colors.count");
            (None, what.arg(told.to_string()).arg(found.to_string()))
        }
    };
    Problem {
        line,
        ..Problem::of(FILE, what)
    }
}

/// The first of many problems and how many more there are.
fn some(mut problems: Vec<Problem>) -> Vec<Problem> {
    let more = problems.len().saturating_sub(NAMED);
    if more > 0 {
        problems.truncate(NAMED);
        let what = Message::new("common.block-colors.more").arg(more.to_string());
        problems.push(Problem::of(FILE, what));
    }
    problems
}
