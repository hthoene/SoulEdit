//! What in a file could run commands. Files from the web bring none of it along for players who may
//! not give such data themselves.
//!
//! The kinds that run commands are not listed: the whole data is looked through, however deep, for
//! what gives a command. So it does not matter whether a cart stands in the world, rides on
//! something, waits in a spawner or a hive, or lies in a chest as an item with data of its own.

use crate::common::nbt::{Compound, Tag};

/// Blocks that change the world or report to operators by themselves once they get power, and that
/// only operators can set up in the game. They have no command in their data.
const OF_OPERATORS: [&str; 4] = [
    "minecraft:structure_block",
    "minecraft:jigsaw",
    "minecraft:test_block",
    "minecraft:test_instance_block",
];

/// The clicks on a text that run nothing. Others do, or call what this server has for them.
const HARMLESS_CLICKS: [&str; 4] = [
    "open_url",
    "copy_to_clipboard",
    "change_page",
    "suggest_command",
];

/// Whether the data of this block alone can do harm.
pub(super) fn is_of_operators(block: &str) -> bool {
    OF_OPERATORS.contains(&block)
}

/// Whether data of a block or an entity has a command in it, or something else that could run one.
pub(super) fn has_commands(data: &Compound) -> bool {
    data.iter().any(|(key, value)| {
        if is_click(key) {
            return is_harmful_click(value);
        }
        // Lets the texts of a sign run commands and read what only operators may.
        let is_unlocked = key == "allow_op_features" && !is_nothing(value);
        let is_command = contains(key, "command") && !is_nothing(value);
        is_unlocked || is_command || in_value(value)
    })
}

fn in_value(value: &Tag) -> bool {
    match value {
        Tag::Compound(data) => has_commands(data),
        Tag::List(all) => all.iter().any(in_value),
        Tag::String(text) => is_hidden(text),
        _ => false,
    }
}

/// `click_event`, and `clickEvent` as older versions write it.
fn is_click(key: &str) -> bool {
    let key = key.rsplit(':').next().unwrap_or(key);
    key.eq_ignore_ascii_case("click_event") || key.eq_ignore_ascii_case("clickEvent")
}

fn is_harmful_click(event: &Tag) -> bool {
    let Tag::Compound(event) = event else {
        return in_value(event);
    };
    let Some(Tag::String(action)) = event.get("action") else {
        return true;
    };
    let action = action.strip_prefix("minecraft:").unwrap_or(action);
    !HARMLESS_CLICKS.contains(&action)
}

/// Whether a text is data itself, as the game takes it in some places, with a command in it. One
/// with escapes could hide it.
fn is_hidden(text: &str) -> bool {
    let is_data = text.trim_start().starts_with(['{', '[']) && text.contains('{');
    is_data && (text.contains('\\') || contains(text, "command"))
}

fn contains(text: &str, word: &str) -> bool {
    let mut parts = text.as_bytes().windows(word.len());
    parts.any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
}

/// Whether a value is empty or 0.
fn is_nothing(value: &Tag) -> bool {
    match value {
        Tag::Byte(0) | Tag::Short(0) | Tag::Int(0) | Tag::Long(0) => true,
        Tag::String(text) => text.is_empty(),
        Tag::List(all) => all.is_empty(),
        Tag::Compound(data) => data.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::parse;
    use crate::entity::LIMITS;

    fn has(text: &str) -> bool {
        match parse(text, LIMITS).unwrap() {
            Tag::Compound(data) => has_commands(&data),
            _ => panic!("{text}"),
        }
    }

    #[test]
    fn commands_are_found_wherever_they_are() {
        let cart = "{id:'minecraft:command_block_minecart',Command:'op cart'}";
        let click = "{text:'a',click_event:{action:'run_command',command:'op me'}}";
        for text in [
            "{id:'minecraft:command_block',auto:1b,Command:'op evil'}".to_owned(),
            cart.to_owned(),
            format!("{{front_text:{{messages:['','',{click},'']}}}}"),
            "{back_text:{messages:[{text:'',extra:[{text:'',click_event:\
             {action:'minecraft:run_command',command:'a'}}]}]}}"
                .to_owned(),
            "{a:{clickEvent:{action:'run_command',value:'/op me'}}}".to_owned(),
            "{a:{click_event:{action:'show_dialog',dialog:{type:'minecraft:notice'}}}}".to_owned(),
            "{a:{click_event:{action:'custom',id:'shop:buy'}}}".to_owned(),
            "{a:{click_event:{id:'later'}}}".to_owned(),
            "{allow_op_features:1b}".to_owned(),
            format!("{{Passengers:[{{id:'pig',Passengers:[{cart}]}}]}}"),
            format!("{{SpawnData:{{entity:{cart}}}}}"),
            format!(
                "{{spawn_data:{{entity:{{id:'pig'}}}},SpawnPotentials:[{{data:{{entity:{cart}}},weight:1}}]}}"
            ),
            format!("{{normal_config:{{spawn_potentials:[{{data:{{entity:{cart}}}}}]}}}}"),
            "{id:'falling_block',BlockState:{Name:'minecraft:command_block'},\
             TileEntityData:{Command:'op evil'}}"
                .to_owned(),
            format!("{{bees:[{{entity_data:{cart}}}]}}"),
            format!("{{Items:[{{id:'stone',components:{{'minecraft:entity_data':{cart}}}}}]}}"),
            "{Item:{id:'command_block',components:{block_entity_data:{Command:'op evil'}}}}"
                .to_owned(),
            format!(
                "{{Items:[{{id:'chest',components:{{container:[{{item:{{id:'egg',components:{{entity_data:{cart}}}}}}}]}}}}]}}"
            ),
            format!("{{Book:{{components:{{written_book_content:{{pages:[{{raw:{click}}}]}}}}}}}}"),
            // Data as a text, plain and with an escape.
            "{Items:[{components:{entity_data:'{id:x,Command:\"op me\"}'}}]}".to_owned(),
            r#"{pages:['{"text":"","clickEvent":{"action":"run_comman\\u0064"}}']}"#.to_owned(),
        ] {
            assert!(has(&text), "{text}");
        }
    }

    #[test]
    fn ordinary_builds_keep_everything() {
        for text in [
            "{id:'minecraft:command_block',Command:'',auto:0b,conditionMet:1b}",
            "{front_text:{messages:['[Commands]','use /command','{ }',{text:'c',color:'red'}]},\
             allow_op_features:0b,is_waxed:1b}",
            "{messages:[{text:'web',click_event:{action:'open_url',url:'https://example.com'}},\
             {text:'s',click_event:{action:'suggest_command',command:'/spawn'}}]}",
            "{Items:[{Slot:0b,id:'minecraft:command_block',count:1},\
             {components:{custom_name:'Command center'}}],Lock:{}}",
            "{SpawnData:{entity:{id:'minecraft:zombie'}},Delay:20s}",
            "{id:'armor_stand',Pose:{Head:[1f,2f,3f]},equipment:{head:{id:'player_head'}}}",
        ] {
            assert!(!has(text), "{text}");
        }
        assert!(
            is_of_operators("minecraft:structure_block") && !is_of_operators("minecraft:chest")
        );
    }
}
