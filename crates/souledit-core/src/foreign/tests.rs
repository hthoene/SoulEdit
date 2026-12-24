//! Names, questions and answers, with a plugin that is a few functions.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::*;
use crate::common::pos::BlockIndex;
use crate::parse::{ParseErrorKind, Suggestions};
use crate::sim::{SimWorld, landscape};
use crate::{mask, pattern};

type Fill = dyn Fn(&Request<'_>) -> Result<Filled, NoAnswer> + Send + Sync;

/// Another plugin. Its masks match where `x + y + z` is even.
pub(crate) struct Plugin {
    fill: Box<Fill>,
    /// So many times it is busy before each answer.
    pub busy: u32,
    /// How long it lets itself be waited for.
    pub patience: u32,
    refused: AtomicU32,
    pub checked: Mutex<Vec<String>>,
}

impl fmt::Debug for Plugin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Plugin")
    }
}

impl Plugin {
    pub fn new(
        fill: impl Fn(&Request<'_>) -> Result<Filled, NoAnswer> + Send + Sync + 'static,
    ) -> Self {
        Self {
            fill: Box::new(fill),
            busy: 0,
            patience: 0,
            refused: AtomicU32::new(0),
            checked: Mutex::default(),
        }
    }

    /// One that puts the state with this number everywhere.
    pub fn of(state: u32) -> Self {
        Self::new(move |_| {
            Ok(Filled {
                palette: vec![state],
                blocks: Vec::new(),
            })
        })
    }

    fn is_busy(&self) -> Result<(), NoAnswer> {
        let is_through = |refused| refused == self.busy;
        let next = |refused| Some(if is_through(refused) { 0 } else { refused + 1 });
        let before = self.refused.try_update(Relaxed, Relaxed, next);
        if before.is_ok_and(is_through) {
            Ok(())
        } else {
            Err(NoAnswer::Busy)
        }
    }

    /// Adds `caves` and `stone` as patterns and `even` and `solid` as masks of `my-terrain`.
    pub fn give_to(self, context: &mut Context) -> Arc<Self> {
        let plugin = Arc::new(self);
        let mut names = Names::default();
        assert_eq!(names.add("my-terrain", &dynamic(&plugin), offers()), []);
        set(context, &names);
        plugin
    }
}

impl Ask for Plugin {
    fn check(&self, _: Kind, name: &str, arguments: &[String]) -> Result<(), NoAnswer> {
        let asked = format!("{name}:{}", arguments.join("|"));
        self.checked.lock().unwrap().push(asked);
        match arguments {
            [first, ..] if first == "wrong" => Err(NoAnswer::Said("no such cave".to_owned())),
            _ => Ok(()),
        }
    }

    fn fill(&self, request: &Request<'_>) -> Result<Filled, NoAnswer> {
        self.is_busy()?;
        (self.fill)(request)
    }

    fn matching(&self, request: &Request<'_>) -> Result<Vec<u8>, NoAnswer> {
        self.is_busy()?;
        if request.name == "short" {
            return Ok(vec![0; 511]);
        }
        let mut bytes = request.wanted();
        for block in BlockIndex::all().filter(|&block| !is_even(request.section.block(block))) {
            bytes[block.get() / 8] &= !(1 << (block.get() % 8));
        }
        Ok(bytes)
    }

    fn wait(&self, times: u32) -> bool {
        times < self.patience
    }
}

fn is_even(at: BlockPos) -> bool {
    (at.x + at.y + at.z) % 2 == 0
}

fn dynamic(plugin: &Arc<Plugin>) -> Arc<dyn Ask> {
    Arc::<Plugin>::clone(plugin)
}

fn offer(name: &str, usage: &str) -> Offer {
    Offer {
        name: name.to_owned(),
        usage: usage.to_owned(),
        ..Offer::default()
    }
}

fn offers() -> Offers {
    Offers {
        patterns: vec![offer("caves", "[size]"), offer("existing", "")],
        masks: vec![offer("even", ""), offer("solid", ""), offer("short", "")],
        ..Offers::default()
    }
}

fn set(context: &mut Context, names: &Names) {
    context.foreign = Some(Others {
        names: Arc::new(names.clone()),
        world: "minecraft:overworld".into(),
    });
}

const AT: SectionPos = SectionPos::new(0, 1, 0);

fn filled(context: &Context, world: &SimWorld, text: &str, set: &BlockSet) -> SectionContent {
    let mut new = SectionContent::keep(AT.y);
    let pattern = pattern::parse(text, context).unwrap();
    pattern.fill(AT, world, set, &mut new);
    new
}

/// Dirt on even blocks, what stands there on every third of the others, and nothing on the rest.
/// Checks the form of the question by the way.
fn changing(dirt: u32) -> impl Fn(&Request<'_>) -> Result<Filled, NoAnswer> {
    move |request| {
        let (mut palette, blocks) = (request.palette(), request.blocks());
        let new = u16::try_from(palette.len()).unwrap();
        palette.push(dirt);
        let wanted = request.wanted();
        let answer = BlockIndex::all().flat_map(|block| {
            let number = block.get();
            let index = if wanted[number / 8] >> (number % 8) & 1 == 0 {
                KEEP
            } else if is_even(request.section.block(block)) {
                new
            } else if number % 3 == 0 {
                let two = blocks.get(2 * number..2 * number + 2);
                two.map_or(0, |two| u16::from_le_bytes([two[0], two[1]]))
            } else {
                KEEP
            };
            index.to_le_bytes()
        });
        Ok(Filled {
            blocks: answer.collect(),
            palette,
        })
    }
}

#[test]
fn a_name_is_found_short_or_with_its_plugin_and_ours_win() {
    let (_, mut context) = landscape(1);
    let first = Arc::new(Plugin::of(1));
    let second = Arc::new(Plugin::of(1));
    let mut names = Names::default();
    names.add("my-terrain", &dynamic(&first), offers());
    names.add("other", &dynamic(&second), offers());
    set(&mut context, &names);
    let shown = |names: &Names, kind| {
        let all: Vec<_> = names.all(kind).map(|(name, _)| name).collect();
        all.join(" ")
    };
    assert_eq!(
        shown(&names, Kind::Pattern),
        "#caves #my-terrain:existing #other:caves #other:existing"
    );
    let checked = |plugin: &Plugin| std::mem::take(&mut *plugin.checked.lock().unwrap());
    for text in ["#caves[ 3 ][stone,#x[y]]", "50%#My-Terrain:CAVES,dirt"] {
        pattern::parse(text, &context).unwrap();
    }
    assert_eq!(checked(&first), ["caves:3|stone,#x[y]", "caves:"]);
    pattern::parse("#existing", &context).unwrap();
    pattern::parse("[#other:existing[a]]", &context).unwrap();
    mask::parse("!#even,~[#even] #other:solid", &context).unwrap();
    assert_eq!(checked(&first), ["even:"], "asked once for the same");
    assert_eq!(checked(&second), ["existing:a", "solid:"]);

    // Without its plugin a name still tells whose it was, unless somebody else has it.
    names.remove("my-terrain");
    set(&mut context, &names);
    let error = |text: &str| pattern::parse(text, &context).unwrap_err();
    let gone = error("dirt,#my-terrain:caves[3]");
    assert_eq!(gone.at, 5..25);
    let ParseErrorKind::Foreign(fault) = gone.kind else {
        panic!("{gone}");
    };
    assert_eq!((&*fault.plugin, fault.what), ("my-terrain", Wrong::Gone));
    pattern::parse("#caves", &context).unwrap();
    assert_eq!(checked(&second), ["caves:"]);
    names.add("my-terrain", &dynamic(&first), offers());
    assert!(shown(&names, Kind::Mask).starts_with("#even #my-terrain:solid #short #other:even"));
}

#[test]
fn a_wrong_text_tells_what_is_wrong() {
    let (_, mut context) = landscape(1);
    let unknown = |name: &str| ParseErrorKind::UnknownPattern(name.to_owned());
    let kind = |text: &str, context: &Context| pattern::parse(text, context).unwrap_err().kind;
    assert_eq!(kind("#caves", &context), unknown("#caves"));
    assert_eq!(
        kind("#my-terrain:caves", &context),
        unknown("#my-terrain:caves")
    );
    Plugin::of(1).give_to(&mut context);
    assert_eq!(
        kind("#my-terrain:cave", &context),
        unknown("#my-terrain:cave")
    );
    assert_eq!(kind("#my-terrain:", &context), unknown("#my-terrain"));
    assert_eq!(kind("#even", &context), unknown("#even"));
    assert_eq!(kind("#caves[a[b]", &context), ParseErrorKind::Expected(']'));
    let said = kind("#caves[wrong]", &context).text();
    assert_eq!(said.key, "pattern-mask.foreign.said");
    assert_eq!(said.args, ["my-terrain", "no such cave"]);
}

#[test]
fn names_are_offered_while_somebody_types_and_nobody_is_asked() {
    let (_, mut context) = landscape(1);
    let plugin = Plugin::of(1).give_to(&mut context);
    let has = |found: &Suggestions, text: &str| found.texts.iter().any(|t| t == text);
    for text in ["#", "#ca", "#my-terrain:", "#my-terrain:c", ""] {
        let found = pattern::suggest(text, &context);
        assert_eq!(found.from, 0);
        assert!(has(&found, "#caves[") && has(&found, "#my-terrain:existing"));
    }
    assert!(has(&mask::suggest("stone,#e", &context), "#even"));
    pattern::suggest("#caves[3],", &context);
    assert!(plugin.checked.lock().unwrap().is_empty());
}

#[test]
fn a_plugin_cannot_offer_what_is_no_name_or_too_much() {
    let mut names = Names::default();
    let long = "a".repeat(MAX_NAME + 1);
    let mut patterns: Vec<_> = ["", "Caves", "a b", "a:b", &long, "a", "a"]
        .map(|name| offer(name, ""))
        .into();
    patterns.extend((0..MAX_OFFERS + 2).map(|number| offer(&format!("p{number}"), "")));
    let refused = names.add(
        "p",
        &dynamic(&Arc::new(Plugin::of(1))),
        Offers {
            patterns,
            ..Offers::default()
        },
    );
    assert_eq!(refused.len(), 7);
    assert_eq!(refused[5], Refused::Name(Kind::Pattern, "a".to_owned()));
    assert_eq!(refused[6], Refused::TooMany(3));
    assert_eq!(names.all(Kind::Pattern).count(), MAX_OFFERS);
}

#[test]
fn a_section_and_its_halves_get_the_same() {
    let (world, mut context) = landscape(2);
    let dirt = context.states.parse("dirt").unwrap();
    Plugin::new(changing(dirt.get().into())).give_to(&mut context);
    let whole = filled(&context, &world, "#caves", &BlockSet::FULL);
    let mut halves = SectionContent::keep(AT.y);
    let pattern = pattern::parse("#caves", &context).unwrap();
    for part in [0..2048, 2048..4096] {
        pattern.fill(AT, &world, &BlockSet::from_rows(part), &mut halves);
    }
    assert_eq!(whole.blocks, halves.blocks);
    for block in BlockIndex::all() {
        let old = world.section(AT).unwrap().blocks.get(block);
        let expected = match (is_even(AT.block(block)), block.get() % 3) {
            (true, _) => dirt,
            (false, 0) => old,
            _ => StateId::KEEP,
        };
        assert_eq!(whole.blocks.get(block), expected);
    }
    let mut found = BlockSet::FULL;
    let mask = mask::parse("#even", &context).unwrap();
    mask.retain(AT, &world, &mut found);
    let even: BlockSet = BlockIndex::all()
        .filter(|&b| is_even(AT.block(b)))
        .collect();
    assert_eq!(found, even);
    assert_eq!(context.shared.failure(), None);
}

#[test]
fn a_forbidden_block_is_not_placed() {
    let (world, mut context) = landscape(2);
    let dirt = context.states.parse("dirt").unwrap();
    context.forbidden = [dirt].into_iter().collect();
    Plugin::of(dirt.get().into()).give_to(&mut context);
    let new = filled(&context, &world, "#caves", &BlockSet::FULL);
    assert_eq!(new.blocks.blocks_of(dirt), BlockSet::EMPTY);
}

#[test]
fn nonsense_changes_nothing_and_is_a_failure() {
    let blocks = |index: u16| index.to_le_bytes().repeat(4096);
    let table: [(Vec<u32>, Vec<u8>, &str); 7] = [
        (vec![1, 2], blocks(1)[1..].to_vec(), "8191 bytes"),
        (vec![1, 2], Vec::new(), "0 bytes"),
        (vec![1, 2], blocks(2), "no entry 2"),
        (vec![1], blocks(1), "no entry 1"),
        (vec![1, 60_000], blocks(0), "no block state 60000"),
        (vec![u32::from(KEEP)], Vec::new(), "no block state 65535"),
        (vec![1; 4097], blocks(0), "4097 entries"),
    ];
    let fails = |context: &Context, part: &str| {
        let Some(Failure::Foreign(fault)) = context.shared.failure() else {
            panic!("no failure with {part}");
        };
        let Wrong::Nonsense(why) = &fault.what else {
            panic!("{fault:?}");
        };
        assert!(why.contains(part), "{why}");
    };
    for (palette, blocks, why) in table {
        let (world, mut context) = landscape(1);
        let filling = Filled { palette, blocks };
        Plugin::new(move |_| Ok(filling.clone())).give_to(&mut context);
        let new = filled(&context, &world, "#caves", &BlockSet::FULL);
        assert_eq!(new.blocks.as_uniform(), Some(StateId::KEEP));
        fails(&context, why);
    }
    let (world, mut context) = landscape(1);
    Plugin::of(1).give_to(&mut context);
    let mut set = BlockSet::FULL;
    let mask = mask::parse("#short", &context).unwrap();
    mask.retain(AT, &world, &mut set);
    assert!(set.is_empty() && mask.failure().is_some());
    fails(&context, "511 bytes");
    // Answers that leave everything.
    for blocks in [Vec::new(), blocks(KEEP)] {
        let (world, mut context) = landscape(1);
        let palette = Vec::new();
        let filling = Filled { palette, blocks };
        Plugin::new(move |_| Ok(filling.clone())).give_to(&mut context);
        let new = filled(&context, &world, "#caves", &BlockSet::FULL);
        assert!(new.blocks.blocks_of(StateId::KEEP).is_full());
        assert_eq!(context.shared.failure(), None);
    }
}

#[test]
fn where_work_cannot_be_put_off_the_caller_waits_for_a_busy_plugin() {
    for (busy, patience, is_answered) in [(3, 3, true), (4, 3, false), (1, 0, false)] {
        let (world, mut context) = landscape(1);
        let mut plugin = Plugin::of(1);
        (plugin.busy, plugin.patience) = (busy, patience);
        plugin.give_to(&mut context);
        let new = filled(&context, &world, "#caves", &BlockSet::FULL);
        let state = new.blocks.as_uniform();
        assert_eq!(state == StateId::new(1), is_answered);
        let failure = context.shared.failure();
        let is_busy = matches!(failure, Some(Failure::Foreign(f)) if f.what == Wrong::Busy);
        assert_eq!(is_busy, !is_answered);
    }
}

#[test]
fn a_slow_plugin_is_told_of_once() {
    let pace = Pace::default();
    let took = |ns| (0..64).filter_map(|_| pace.took(ns)).collect::<Vec<_>>();
    assert_eq!(took(5_000_000), [0; 0]);
    assert_eq!(took(5_000_001), [5_000_001]);
    assert_eq!(took(9_000_000), [0; 0]);
}
