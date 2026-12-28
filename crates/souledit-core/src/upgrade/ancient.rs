//! Which version of the game has written the data of a block or an entity in a file or a chunk
//! that names none.
//!
//! Up to 1.10 types were names like `EnderChest`, since 1.11 they are ids like
//! `minecraft:ender_chest`. Versions before 1.9 used the names too, but stored some things in
//! other places, as the public descriptions of the format tell (minecraft.wiki, "Entity format"
//! and "Chunk format"). Nobody upgrades those, and read as 1.9 they would lose what is stored
//! there without a word. So data that shows such a place counts as older. Other data of these
//! versions looks like that of 1.9 and is read as such, but for the text on signs, which was plain
//! up to 1.7 and is brought into the form of 1.8 here.

use std::fmt::Write as _;

use crate::common::nbt::{Compound, EncodedCompound, NbtError, Tag};
use crate::common::state::DataVersion;

/// 1.9, which wrote data like 1.10.
pub const NAMED: DataVersion = DataVersion(169);
/// Before 1.9 versions had no number. The server refuses this one.
const UNNUMBERED: DataVersion = DataVersion(0);

/// Data that some version up to 1.10 has written, and the version it is upgraded from.
pub fn recognised(mut data: Compound) -> Result<(DataVersion, EncodedCompound), NbtError> {
    let version = if is_unnumbered(&data) {
        UNNUMBERED
    } else {
        write_components(&mut data);
        NAMED
    };
    Ok((version, EncodedCompound::new(&data)?))
}

/// Makes components of the lines of a sign from before 1.8.
fn write_components(data: &mut Compound) {
    const LINES: [&str; 4] = ["Text1", "Text2", "Text3", "Text4"];
    let is_component = |text: &str| {
        let is_within = |[open, close]: [char; 2]| {
            text.len() > 1 && text.starts_with(open) && text.ends_with(close)
        };
        text == "null"
            || [['"', '"'], ['{', '}'], ['[', ']']]
                .into_iter()
                .any(is_within)
    };
    // One plain line tells that all are.
    let is_plain = |name| matches!(data.get(name), Some(Tag::String(text)) if !is_component(text));
    if !LINES.into_iter().any(is_plain) {
        return;
    }
    for name in LINES {
        if let Some(Tag::String(text)) = data.get(name) {
            let component = component(text);
            data.insert(name, Tag::String(component));
        }
    }
}

/// Plain text as a component in JSON.
fn component(text: &str) -> String {
    let mut json = "{\"text\":\"".to_owned();
    for letter in text.chars() {
        match letter {
            '"' | '\\' => json.extend(['\\', letter]),
            '\0'..='\x1f' => _ = write!(json, "\\u{:04x}", u32::from(letter)),
            _ => json.push(letter),
        }
    }
    json + "\"}"
}

/// Whether something in the data was stored like this only before 1.9.
fn is_unnumbered(data: &Compound) -> bool {
    let has = |name: &str| data.get(name).is_some();
    // What a mob wears, what it rides, its health and what a spawner makes.
    let is_old = ["Equipment", "Riding", "HealF", "EntityId"]
        .into_iter()
        .any(has);
    let hangs_old = has("TileX") && !has("Facing") && (has("Direction") || has("Dir"));
    is_old || hangs_old || is_unnumbered_item(data) || data.iter().any(|(_, tag)| is_within(tag))
}

fn is_within(tag: &Tag) -> bool {
    match tag {
        Tag::Compound(data) => is_unnumbered(data),
        Tag::List(list) => list.iter().any(is_within),
        _ => false,
    }
}

/// Items had numbers up to 1.7. Up to 1.8 the damage of potions and spawn eggs said which they are.
fn is_unnumbered_item(data: &Compound) -> bool {
    if data.get("Count").is_none() {
        return false;
    }
    let kind = match data.get("id") {
        Some(Tag::Short(_) | Tag::Int(_)) => return true,
        Some(Tag::String(id)) => match id.strip_prefix("minecraft:").unwrap_or(id) {
            "potion" => "Potion",
            "spawn_egg" => "EntityTag",
            _ => return false,
        },
        _ => return false,
    };
    let is_plain = !matches!(data.get("tag"), Some(Tag::Compound(tag)) if tag.get(kind).is_some());
    is_plain && matches!(data.get("Damage"), Some(&Tag::Short(damage)) if damage != 0)
}
