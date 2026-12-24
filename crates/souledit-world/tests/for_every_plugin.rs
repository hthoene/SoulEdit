//! Nothing in this crate belongs to one plugin: other plugins would show its names and texts, and
//! ask for its permissions.

use std::path::Path;
use std::{fs, io};

fn sources(folder: &Path, found: &mut Vec<(String, String)>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(&path, found)?;
        } else {
            found.push((path.display().to_string(), fs::read_to_string(&path)?));
        }
    }
    Ok(())
}

#[test]
fn no_name_permission_or_text_of_a_plugin() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let mut all = vec![("Cargo.toml".to_owned(), manifest)];
    sources(&root.join("src"), &mut all).unwrap();
    assert!(all.len() > 10);
    for (file, text) in all {
        // Commands, messages and settings would come from these.
        for foreign in [
            "souledit-commands",
            "souledit_commands",
            "soulkit::message",
            "config.toml",
        ] {
            assert!(!text.contains(foreign), "{file} has {foreign}");
        }
        // The names of the crates are all there may be.
        let text = text.replace("souledit_", "").replace("souledit-", "");
        let lower = text.to_lowercase();
        for name in ["souledit", "soulguard", "soulplots"] {
            let is_named = lower.lines().any(|line| {
                // Where the repository is.
                line.contains(name) && !line.contains("github.com")
            });
            assert!(!is_named, "{file} names {name}");
        }
    }
}
