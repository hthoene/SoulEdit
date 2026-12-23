//! Texts an admin has changed: `<locale>.json` in a folder, in the format of the language files.

use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

use super::config::Problem;
use super::message::Message;

/// The changed texts by language.
pub type Overrides = BTreeMap<String, BTreeMap<String, String>>;

/// The problem of a text nothing asks for.
pub fn unknown(locale: &str, key: &str) -> Problem {
    Problem {
        file: format!("lang/{locale}.json"),
        line: None,
        key: key.to_owned(),
        what: Message::new("common.config.unknown-text"),
    }
}

/// Reads all files of a folder. A faulty file is left out; no folder means no changes.
pub fn load(folder: &Path) -> (Overrides, Vec<Problem>) {
    let mut out = (Overrides::new(), Vec::new());
    let mut problem = |file: String, line, what| {
        out.1.push(Problem {
            file,
            line,
            key: String::new(),
            what,
        });
    };
    let failed =
        |error: &io::Error| Message::new("common.config.unreadable").arg(error.to_string());
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                problem(folder.display().to_string(), None, failed(&error));
            }
            return out;
        }
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Some(locale) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let file = format!("lang/{locale}.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problem(file, None, failed(&error));
                continue;
            }
        };
        match serde_json::from_str(&text) {
            Ok(texts) => {
                out.0.insert(locale.to_lowercase(), texts);
            }
            Err(error) => {
                let what = Message::new("common.config.syntax").arg(error.to_string());
                problem(file, Some(error.line()), what);
            }
        }
    }
    out
}

/// Texts in the format of the language files.
pub fn json(texts: &BTreeMap<String, String>) -> String {
    let texts = texts
        .iter()
        .map(|(key, text)| (key.clone(), text.as_str().into()));
    serde_json::Value::Object(texts.collect()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_read_as_they_are_written() {
        let folder = crate::common::testing::folder("overrides");
        assert_eq!(load(&folder.join("lang")), (Overrides::new(), vec![]));
        let texts = BTreeMap::from([("a.b".to_owned(), "\"%s\" é".to_owned())]);
        fs::write(folder.join("fr_FR.json"), json(&texts)).unwrap();
        fs::write(folder.join("de.json"), "[").unwrap();
        fs::write(folder.join("notes.txt"), "[").unwrap();
        let (found, problems) = load(&folder);
        assert_eq!(found, Overrides::from([("fr_fr".to_owned(), texts)]));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].file, "lang/de.json");
    }
}
