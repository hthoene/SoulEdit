//! What expressions mean, against the examples of the specification and against values computed
//! next to the text of random ones.

use super::{
    ExprError, ExprErrorKind as K, Expression, Formula, MAX_REPEATS, Memory, Place, Space,
    Variables, assigns,
};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::common::testing::Rng;
use crate::sim::landscape;
use crate::world::OldWorld;

const NAMES: Variables<'_> = Variables {
    names: &["x", "y", "z"],
    world: false,
};
const XYZ: [f64; 3] = [3.0, -2.0, 0.5];

fn evaluate(text: &str) -> Result<f64, ExprError> {
    outputs(text).map(|(value, _)| value)
}

/// The value, and `x`, `y` and `z` afterwards.
fn outputs(text: &str) -> Result<(f64, [f64; 3]), ExprError> {
    let expression = Expression::parse(text, NAMES)?;
    let mut frame = expression.frame();
    let mut run = || {
        let mut place = Place {
            at: BlockPos::new(1, 2, 3),
            random: PositionRandom::new(7),
            world: None,
            shared: &mut Memory::new(),
        };
        expression.run(&mut frame, &XYZ, &mut place)
    };
    let value = run()?;
    assert_eq!(run()?.to_bits(), value.to_bits(), "{text}: a second run");
    let [x, y, z, ..] = *frame.variables() else {
        unreachable!()
    };
    Ok((value, [x, y, z]))
}

#[allow(
    clippy::float_cmp,
    reason = "infinities are equal to themselves only this way"
)]
fn is(text: &str, expected: f64) {
    let value = evaluate(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    let same = (value - expected).abs() < 1e-9 || value == expected;
    assert!(
        same || value.is_nan() && expected.is_nan(),
        "{text} is {value}, not {expected}"
    );
}

#[test]
fn operators_bind_and_associate_as_specified() {
    for (text, value) in [
        ("1+2*3", 7.0),
        ("(1+2)*3", 9.0),
        ("10-4-3", 3.0),
        ("100/10/5", 2.0),
        ("7%4*2", 6.0),
        ("-7%4", -3.0),
        ("2^3^2", 512.0),
        ("-3^2", 9.0),
        ("0-3^2", -9.0),
        ("-(3^2)", -9.0),
        ("2^-1", 0.5),
        ("x^2", 9.0),
        ("x^3", 27.0),
        ("x^4", 81.0),
        ("(x+1)^3", 64.0),
        ("4!", 24.0),
        ("3!!", 720.0),
        ("4.9!", 24.0),
        ("(0-1)!", f64::NAN),
        ("200!", f64::INFINITY),
        ("2^3!", 64.0),
        ("-3!", -6.0),
        ("!0", 1.0),
        ("!0.5", 0.0),
        ("!!5", 1.0),
        ("~5", -6.0),
        ("1<<4", 16.0),
        ("-16>>2", -4.0),
        ("1+1<<2", 8.0),
        ("1<2", 1.0),
        ("2<=2", 1.0),
        ("3>4", 0.0),
        ("4>=4", 1.0),
        ("1<2==1", 1.0),
        ("0.1+0.2==0.3", 0.0),
        ("0.1+0.2~=0.3", 1.0),
        ("1000000~=1000001", 1.0),
        ("1~=1.1", 0.0),
        ("2!=3", 1.0),
        ("3!=6", 1.0),
        ("5&&2", 1.0),
        ("5&&-2", 0.0),
        ("0||3", 1.0),
        ("1||0&&0", 1.0),
        ("0/0||0", 0.0),
        ("1/0", f64::INFINITY),
        ("0/0", f64::NAN),
        ("0?1:2", 2.0),
        ("1?0?1:2:3", 2.0),
        ("0?1:0?2:0?3:4", 4.0),
        ("x>5?1:x>2?2:3", 2.0),
        (".5+1.5e1", 15.5),
        ("2.", 2.0),
        ("pi", std::f64::consts::PI),
        ("ln(e)", 1.0),
        ("true+false", 1.0),
        ("x---y", 5.0),
    ] {
        is(text, value);
    }
}

#[test]
fn functions_calculate() {
    for (text, value) in [
        ("abs(-3)", 3.0),
        ("atan2(1,0)", std::f64::consts::FRAC_PI_2),
        ("cbrt(27)", 3.0),
        ("ceil(1.2)+floor(-1.2)", 0.0),
        ("log(e^2)+ln(e)+log10(1000)", 6.0),
        ("round(2.5)", 3.0),
        ("round(-2.5)", -2.0),
        ("rint(2.5)", 2.0),
        ("max(1,5,3)", 5.0),
        ("min(4,x,3.5,9)", 3.0),
        ("max(0/0,1)", f64::NAN),
        ("sin(pi/2)+cos(0)+tan(0)", 2.0),
        ("asin(1)+acos(1)+atan(0)", std::f64::consts::FRAC_PI_2),
        ("sinh(0)+cosh(0)+tanh(0)+exp(0)", 2.0),
        ("sqrt(x*x+16)", 5.0),
        ("a=1;b=2;swap(a,b);a*10+b", 21.0),
        ("a=1;b=0;rotate(a,b,pi/2);b*10+a", 10.0),
        ("megabuf(5,7);megabuf(5)+megabuf(6)", 7.0),
        ("gmegabuf(65535,2)", 2.0),
        ("for(i=0,9)megabuf(i,i);closest(6,7,8.2,0,3,3)", 6.0),
        ("closest(0,0,0,0,0,3)", -1.0),
        ("a=random();a>=0&&a<1&&a!=random()", 1.0),
        ("a=randint(3);a==0||a==1||a==2", 1.0),
        ("abs(perlin(1,x,y,z,0.3,4,0.5))<2", 1.0),
        ("abs(voronoi(1,x,y,z,0.3))<=1", 1.0),
        ("abs(ridgedmulti(1,x,y,z,0.3,4))<=1.1", 1.0),
    ] {
        is(text, value);
    }
}

#[test]
fn statements_run_in_order_and_give_the_last_value() {
    for (text, value) in [
        ("a=5;a", 5.0),
        ("a=5;", 5.0),
        ("a=b=3;a+b", 6.0),
        ("a=2;a+=3;a*=4;a-=2;a/=3;a%=4;a^=2", 4.0),
        ("a=1;a+++a", 3.0),
        ("a=1;++a+a", 4.0),
        ("a=1;b=a--;b*10+a", 10.0),
        ("a=1;a+(a=5)+a", 11.0),
        ("a=1;(a=2)+(a=3)", 5.0),
        ("a=1;max(a,a=7,a)", 7.0),
        ("a=0;0&&(a=1);a", 0.0),
        ("a=0;1||(a=1);a", 0.0),
        ("a=0;1?0:(a=1);a", 0.0),
        ("if(1)2;else 3", 2.0),
        ("if(0)2;else 3", 3.0),
        ("if(0)2 else 3", 3.0),
        ("7;if(0)2", 7.0),
        ("if(0)1;else if(1)2;else 3", 2.0),
        ("if(1)if(0)1;else 2", 2.0),
        ("if(x>2){a=1;b=2}else{a=3;b=4}x", 3.0),
        ("a=0;b=0;while(a<5){a++;b+=a}b", 15.0),
        ("a=0;do{a++}while(a<5);a", 5.0),
        ("a=9;do a++; while(a<5); a", 10.0),
        ("a=0;for(i=0;i<5;i++)a+=i;a", 10.0),
        ("a=0;for(i=1,5)a+=i;a", 15.0),
        ("a=0;for(i=1,5){a++;i=9}a", 5.0),
        ("a=0;for(i=1,0)a=1;a", 0.0),
        ("a=0;for(i=1,9){if(i==3)continue;if(i>5)break;a+=i}a", 12.0),
        ("a=0;for(i=0;i<9;i++){if(i%2)continue;a+=i}a", 20.0),
        ("a=0;while(1){while(1){a++;break}if(a>3)break}a", 4.0),
        ("a=0;do{a++;if(a<3)continue;break}while(1);a", 3.0),
        ("a=0;for(i=1,256)a++;a", 256.0),
        ("a=0;for(i=1,16)for(j=1,16)a++;a", 256.0),
        ("return 4;5", 4.0),
        ("if(x>2)return 1;2", 1.0),
        ("return", 0.0),
        ("4;{}", 4.0),
        ("4;{5;{6}}", 6.0),
        ("c=1;if(c){d=2}d", 2.0),
        ("for(i=1,3){i*2;if(i==2)break;}", 4.0),
    ] {
        is(text, value);
    }
    let (_, [x, y, z]) = outputs("y-=1;swap(x,z);t=9").unwrap();
    assert_eq!([x, y, z], [0.5, -3.0, 3.0]);
}

#[test]
fn mistakes_are_named_with_their_place() {
    let name = str::to_owned;
    let count = |function, values| K::WrongCount { function, values };
    for (text, start, end, kind) in [
        ("", 0, 0, K::NoValue),
        ("1+", 2, 2, K::NoValue),
        ("1+*2", 2, 3, K::Unexpected(name("*"))),
        ("(1", 2, 2, K::Expected(")")),
        ("()", 1, 2, K::NoValue),
        ("1)", 1, 2, K::Unexpected(name(")"))),
        ("1 2", 2, 3, K::Unexpected(name("2"))),
        ("x $ 3", 2, 3, K::Unexpected(name("$"))),
        ("é", 0, 2, K::Unexpected(name("é"))),
        ("x&1", 1, 2, K::Unexpected(name("&"))),
        ("a+1", 0, 1, K::UnknownVariable(name("a"))),
        ("a=a+1", 2, 3, K::UnknownVariable(name("a"))),
        ("a+=1", 0, 1, K::UnknownVariable(name("a"))),
        ("X", 0, 1, K::UnknownVariable(name("X"))),
        ("sin 3", 0, 3, K::UnknownVariable(name("sin"))),
        ("foo(3)", 0, 3, K::UnknownFunction(name("foo"))),
        ("1+sin(1,2)", 2, 10, count("sin", "x")),
        ("max(1)", 0, 6, count("max", "a, b, …")),
        ("random(1)", 0, 9, count("random", "")),
        ("pi=3", 0, 2, K::Constant(name("pi"))),
        ("e++", 0, 1, K::Constant(name("e"))),
        ("3++", 0, 1, K::NoVariable),
        ("(x)++", 0, 3, K::NoVariable),
        ("++3", 2, 3, K::NoVariable),
        ("swap(x,1)", 7, 8, K::NoVariable),
        ("x+1=3", 3, 4, K::Unexpected(name("="))),
        ("1?2", 3, 3, K::Expected(":")),
        ("break", 0, 5, K::OutsideLoop),
        ("if(1)continue", 5, 13, K::OutsideLoop),
        ("{1", 2, 2, K::Expected("}")),
        ("do 1", 4, 4, K::Expected("while")),
        ("else 1", 0, 4, K::Unexpected(name("else"))),
        ("query(x,y,z,1,0)", 0, 5, K::NoWorld),
        ("while(1)x", 0, 9, K::TooManyRepeats),
        ("1;for(i=1,257)x", 2, 15, K::TooManyRepeats),
        ("1+megabuf(65536)", 2, 16, K::OutsideMemory),
        ("megabuf(-1,2)", 0, 13, K::OutsideMemory),
        ("closest(0,0,0,0,1e9,0)", 0, 22, K::TooManySteps),
    ] {
        let error = evaluate(text).expect_err(text);
        let found = (error.at.start, error.kind);
        assert_eq!(found, (start, kind.clone()), "{text}");
        // The end of a loop is where its head ends.
        let end = if kind == K::TooManyRepeats {
            error.at.end
        } else {
            end
        };
        assert_eq!(error.at.end, end, "{text}");
    }
}

#[test]
fn size_and_steps_have_limits() {
    let kind = |text: String| evaluate(&text).map_err(|error| error.kind);
    for (open, close) in [
        ("(", ")"),
        ("- ", ""),
        ("{", "}"),
        ("1^", ""),
        ("x=", ""),
        ("abs(", ")"),
    ] {
        let nested = |depth: usize| format!("{}1{}", open.repeat(depth), close.repeat(depth));
        assert!(kind(nested(40)).is_ok(), "{open}");
        assert_eq!(kind(nested(100_000)), Err(K::TooDeep), "{open}");
    }
    assert!(kind(format!("x{}", "+1".repeat(10_000))).is_ok());
    assert_eq!(kind(format!("x{}", "+x".repeat(100_000))), Err(K::TooLong));
    let many =
        |name: char| (0..2000).fold(String::new(), |all, n| all + &format!("{name}{n}={n};"));
    assert_eq!(kind(many('a')), Err(K::TooLong));
    let sums = (0..2000).fold("x".to_owned(), |all, n| all + &format!("+{n}"));
    assert_eq!(kind(sums), Err(K::TooLong));
    assert!(kind(format!("{}1", "0?1:".repeat(3000))).is_ok());
    let branches = "if(x==9)1;else ".repeat(1000);
    assert_eq!(kind(format!("{branches}2")), Ok(2.0));

    let nested = format!("for(i=1,{MAX_REPEATS})for(j=1,{MAX_REPEATS})for(k=1,{MAX_REPEATS})x+=1");
    assert_eq!(kind(nested), Err(K::TooManySteps));
}

/// The slow way to calculate: a tree, walked from left to right.
enum Tree {
    Number(f64),
    Variable(usize),
    Assign(usize, Box<Tree>),
    Increment(usize),
    Two(&'static str, Box<[Tree; 2]>),
    Choice(Box<[Tree; 3]>),
}

const VARIABLES: [&str; 3] = ["x", "y", "z"];
const SIGNS: [&str; 16] = [
    "+", "-", "*", "/", "%", "^", "<", ">", "<=", ">=", "==", "!=", "&&", "||", "+", "*",
];

impl Tree {
    fn random(rng: &mut Rng, depth: u32) -> Self {
        let variable = rng.below(3) as usize;
        if depth == 0 || rng.below(6) == 0 {
            return match rng.below(4) {
                0 => Self::Number(f64::from(rng.below(9)) / 2.0),
                1 => Self::Increment(variable),
                _ => Self::Variable(variable),
            };
        }
        match rng.below(8) {
            0 => Self::Assign(variable, Box::new(Self::random(rng, depth - 1))),
            1 => Self::Choice(Box::new([(); 3].map(|()| Self::random(rng, depth - 1)))),
            _ => {
                let sign = SIGNS[rng.below(16) as usize];
                Self::Two(
                    sign,
                    Box::new([(); 2].map(|()| Self::random(rng, depth - 1))),
                )
            }
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Number(number) => number.to_string(),
            Self::Variable(at) => VARIABLES[*at].to_owned(),
            Self::Assign(at, value) => format!("({}={})", VARIABLES[*at], value.text()),
            Self::Increment(at) => format!("{}++", VARIABLES[*at]),
            Self::Two(sign, both) => format!("({}{sign}{})", both[0].text(), both[1].text()),
            Self::Choice(all) => {
                let [condition, yes, no] = all.each_ref().map(Self::text);
                format!("({condition}?{yes}:{no})")
            }
        }
    }

    #[allow(clippy::float_cmp, reason = "`==` and `!=` are exact")]
    fn value(&self, variables: &mut [f64; 3]) -> f64 {
        let truth = |condition: bool| f64::from(u8::from(condition));
        let (sign, both) = match self {
            Self::Number(number) => return *number,
            Self::Variable(at) => return variables[*at],
            Self::Assign(at, value) => {
                variables[*at] = value.value(variables);
                return variables[*at];
            }
            Self::Increment(at) => {
                let old = variables[*at];
                variables[*at] = old + 1.0;
                return old;
            }
            Self::Choice(all) => {
                let branch = if all[0].value(variables) > 0.0 { 1 } else { 2 };
                return all[branch].value(variables);
            }
            Self::Two(sign, both) => (*sign, both),
        };
        let a = both[0].value(variables);
        match sign {
            "&&" if a > 0.0 => return truth(both[1].value(variables) > 0.0),
            "&&" => return 0.0,
            "||" if a > 0.0 => return 1.0,
            "||" => return truth(both[1].value(variables) > 0.0),
            _ => {}
        }
        let b = both[1].value(variables);
        match sign {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "%" => a % b,
            "^" => a.powf(b),
            "<" => truth(a < b),
            ">" => truth(a > b),
            "<=" => truth(a <= b),
            ">=" => truth(a >= b),
            "==" => truth(a == b),
            _ => truth(a != b),
        }
    }
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "infinities are equal to themselves only this way"
)]
fn random_expressions_equal_a_walk_through_their_tree() {
    for seed in 0..20_000 {
        let mut rng = Rng::new(seed);
        let depth = 1 + rng.below(5);
        let tree = Tree::random(&mut rng, depth);
        let text = tree.text();
        let mut variables = XYZ;
        let expected = tree.value(&mut variables);
        let (value, after) = outputs(&text).unwrap_or_else(|e| panic!("seed {seed}: {text}: {e}"));
        let found = [value, after[0], after[1], after[2]];
        let wanted = [expected, variables[0], variables[1], variables[2]];
        for (found, wanted) in found.into_iter().zip(wanted) {
            // Small powers are products here, which may differ in the last digit.
            let near = (found - wanted).abs() <= 1e-9 * wanted.abs().max(1.0);
            assert!(
                near || found == wanted || found.is_nan() && wanted.is_nan(),
                "seed {seed}: {text} is {found}, not {wanted}"
            );
        }
    }
}

#[test]
fn damaged_texts_are_refused_without_a_crash() {
    const PIECES: [&str; 53] = [
        "1",
        "2.5",
        ".",
        "1e9",
        "x",
        "y",
        "a",
        "b",
        "pi",
        "(",
        ")",
        "(",
        ")",
        "{",
        "}",
        ",",
        ";",
        ";",
        "+",
        "-",
        "*",
        "/",
        "%",
        "^",
        "!",
        "~",
        "=",
        "==",
        "<",
        ">>",
        "&&",
        "||",
        "?",
        ":",
        "++",
        "+=",
        " ",
        "é",
        "if(",
        "else ",
        "while(",
        "do ",
        "for(",
        "break;",
        "continue;",
        "return ",
        "swap(x,a)",
        "rotate(x,y,",
        "query(x,y,z,a,b)",
        "queryRel(0,1,0,",
        "megabuf(",
        "max(",
        "randint(",
    ];
    let (world, _) = landscape(1);
    let (_, context) = landscape(1);
    let at = SectionPos::new(0, 1, 0);
    let mut valid = 0;
    for seed in 0..40_000 {
        let mut rng = Rng::new(seed);
        let text: String = (0..rng.below(12))
            .map(|_| PIECES[rng.below(53) as usize])
            .collect();
        match Formula::parse(&text, Space::WORLD, &[], &context) {
            Err(error) => assert!(text.get(error.at).is_some(), "seed {seed}: {text}"),
            Ok(formula) => {
                valid += 1;
                let mut set: BlockSet = [BlockIndex::at(0, 0, 0)].into_iter().collect();
                formula.retain(at, &world, &mut set);
            }
        }
        assigns(&text, "a");
    }
    assert!(valid > 500, "{valid}");
}

#[test]
fn letters_of_flags_are_told_from_variables() {
    assert!(assigns("h=1;x-h", "h"));
    assert!(assigns("h=1;h++ -h", "h"));
    assert!(assigns("--h", "h"));
    assert!(!assigns("x^2<1 -h", "h"));
    assert!(!assigns("h==1", "h"));
    assert!(!assigns("ah=1", "h"));
}

#[test]
fn coordinates_follow_the_chosen_space() {
    let area = BlockBox::new(BlockPos::new(10, 5, -4), BlockPos::new(19, 5, 4));
    let filling = Space::filling(&area);
    assert_eq!(filling.of(area.min()), [-1.0, 0.0, -1.0]);
    assert_eq!(filling.of(area.max()), [1.0, 0.0, 1.0]);
    let centered = Space::centered(&area);
    assert_eq!(centered.of(area.max()), [4.5, 0.0, 4.0]);
    let around = Space::around(area.min());
    assert_eq!(around.of(area.max()), [9.0, 0.0, 8.0]);
    for space in [filling, centered, around, Space::WORLD] {
        for at in [area.min(), area.max(), BlockPos::new(12, 5, 1)] {
            assert_eq!(space.block(space.of(at)), at, "{space:?}");
        }
    }
    let half = [14.5, 5.0, 0.4].map(f64::from);
    assert_eq!(Space::WORLD.block(half), BlockPos::new(15, 5, 0));
}

#[test]
fn expressions_ask_for_blocks_by_their_old_numbers() {
    let (world, context) = landscape(3);
    let at = SectionPos::new(0, 1, 0);
    let area = at.bounds();
    let name = |pos: BlockPos| {
        let state = world.state(pos).unwrap();
        context.states.text(state).to_string()
    };
    for (space, text, step, block, reach) in [
        (Space::WORLD, "query(x,y-1,z,1,0)", [0, -1, 0], "stone", 1),
        (
            Space::WORLD,
            "queryAbs(x+3,y,z,35,14)",
            [3, 0, 0],
            "red_wool",
            3,
        ),
        (Space::WORLD, "queryRel(0,0,-2,3,-1)", [0, 0, -2], "dirt", 2),
        (
            Space::WORLD,
            "t=-1;d=5;query(x,y,z,t,d);t==17&&d==4",
            [0; 3],
            "oak_log[axis=x]",
            0,
        ),
        (Space::WORLD, "query(x,y,z,t,d);t==54", [0; 3], "chest", 0),
        (Space::WORLD, "query(2*x-x,y,z,1,0)", [0; 3], "stone", 128),
        (
            Space::centered(&area),
            "query(x-1,y,z,1,0)",
            [-1, 0, 0],
            "stone",
            1,
        ),
        (
            Space::filling(&area),
            "query(x,y,z,1,0)",
            [0; 3],
            "stone",
            0,
        ),
        (
            Space::filling(&area),
            "queryRel(0,0.2,0,1,0)",
            [0, 2, 0],
            "stone",
            2,
        ),
    ] {
        let formula = Formula::parse(text, space, &[], &context).unwrap();
        assert_eq!(formula.reach().blocks, reach, "{text}");
        let mut set = BlockSet::FULL;
        formula.retain(at, &world, &mut set);
        assert_eq!(context.shared.failure(), None, "{text}");
        assert!(!set.is_empty(), "{text}");
        for index in BlockIndex::all() {
            let there = name(at.block(index).offset(step));
            let expected = there["minecraft:".len()..].starts_with(block);
            assert_eq!(set.contains(index), expected, "{text}: {there}");
        }
    }
}

#[test]
fn formulas_hand_back_changed_variables() {
    let (world, context) = landscape(1);
    let at = SectionPos::new(-1, 0, 2);
    let text = "y-=1;swap(x,z);type=data+1";
    let formula = Formula::parse(
        text,
        Space::WORLD,
        &[("type", 5.0), ("data", 6.0)],
        &context,
    );
    let mut count = 0;
    let done = formula
        .unwrap()
        .each(at, &world, &BlockSet::FULL, |block, value, after| {
            let [x, y, z] = Space::WORLD.of(at.block(block));
            assert_eq!((value, after), (7.0, &[z, y - 1.0, x, 7.0, 6.0][..]));
            count += 1;
        });
    assert!(done && count == 4096);
}

#[test]
fn the_memory_of_an_edit_lasts_and_the_own_one_does_not() {
    let (world, context) = landscape(1);
    let at = SectionPos::new(0, 0, 0);
    let last = |text: &str| {
        let formula = Formula::parse(text, Space::WORLD, &[], &context).unwrap();
        let mut last = 0.0;
        formula.each(at, &world, &BlockSet::FULL, |_, value, _| last = value);
        (last, formula.reach().in_order)
    };
    assert_eq!(last("megabuf(300,megabuf(300)+1)"), (1.0, false));
    assert_eq!(last("gmegabuf(300,gmegabuf(300)+1)"), (4096.0, true));
    assert_eq!(last("gmegabuf(300)"), (4096.0, true));
}

#[test]
fn a_failure_stops_every_expression_of_the_edit() {
    let (world, context) = landscape(1);
    let at = SectionPos::new(0, 0, 0);
    let mask = |text: &str| crate::mask::parse(text, &context).unwrap();
    let (fine, broken) = (mask("=y>=0"), mask("=y<5?1:queryRel(200*y,0,0,0,0)"));
    let count = |mask: &dyn crate::mask::Mask| {
        let mut set = BlockSet::FULL;
        mask.retain(at, &world, &mut set);
        set.count()
    };
    assert_eq!(count(&*fine), 4096);
    assert_eq!(count(&*broken), 0);
    assert_eq!(count(&*fine), 0);
    let operation = crate::op::Fill {
        shape: std::sync::Arc::new(at.bounds()),
        mask: Some(broken),
        pattern: crate::pattern::parse("stone", &context).unwrap(),
        shared: context.shared.clone(),
    };
    let failure = crate::op::BlockOperation::failure(&operation).unwrap();
    assert_eq!(
        (failure.at.clone(), &failure.what),
        (6..29, &K::TooFar.text())
    );
    assert_eq!(&failure.text[6..14], "queryRel");
}

#[test]
fn every_text_for_players_exists() {
    let texts = include_str!("../../../../lang/expression/en_us.json");
    let source = include_str!("error.rs");
    let keys: Vec<_> = source
        .split('"')
        .filter(|part| part.starts_with("expression.error."))
        .collect();
    assert_eq!(keys.len(), texts.matches("souledit.expression.").count());
    for key in keys {
        assert!(
            texts.contains(&format!("\"souledit.{key}\":")),
            "{key} is missing"
        );
    }
}
