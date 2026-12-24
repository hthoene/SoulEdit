//! Reads an expression and turns it into operations in one go, without a tree in between.

use std::collections::HashMap;
use std::ops::Range;

use super::op::{Code, Op, REGISTERS, Register, compute};
use super::token::{ASSIGNMENTS, Placed, Token, WORDS, tokens};
use super::{ExprError, ExprErrorKind, Space, functions};
use crate::op::Reach;
use crate::parse::MAX_DISTANCE;

/// The most variables, the result of the last statement being one of them.
const MAX_VARIABLES: usize = 256;
/// The first register for results on their way.
const FIRST_TEMPORARY: usize = MAX_VARIABLES;
/// The first register for fixed numbers.
pub(super) const FIRST_CONSTANT: usize = 512;
/// The most operations.
const MAX_OPS: usize = 1 << 14;
/// How deep brackets, signs and statements may be nested.
const MAX_DEPTH: u32 = 100;

/// The names that stand for a number.
const CONSTANTS: &[(&str, f64)] = &[
    ("pi", std::f64::consts::PI),
    ("e", std::f64::consts::E),
    ("true", 1.0),
    ("false", 0.0),
];

/// The variables an expression gets from outside.
#[derive(Clone, Copy, Debug)]
pub struct Variables<'a> {
    /// Their names. `x`, `y` and `z` come first where there are blocks to ask for.
    pub names: &'a [&'a str],
    /// Whether there are blocks to ask for.
    pub world: bool,
}

/// How far the blocks lie that an expression asks for.
#[derive(Clone, Copy, Debug, Default)]
struct Looks {
    any: bool,
    /// The furthest steps from the own block that are known from the text.
    near: [f64; 3],
    /// Whether some place is only known when the expression runs.
    unknown: bool,
    /// Whether some place is one of the world, whatever the coordinates of the expression are.
    absolute: bool,
}

/// An expression, ready to run.
#[derive(Clone, Debug)]
pub struct Expression {
    pub(super) ops: Vec<Op>,
    /// What each variable starts with.
    pub(super) variables: Vec<f64>,
    pub(super) constants: Vec<f64>,
    /// Where in the text the operations stand that can fail.
    places: Vec<(usize, Range<usize>)>,
    /// One bit for each variable from outside whose value matters.
    reads: u64,
    looks: Looks,
    pub(super) random: bool,
    shares: bool,
}

impl Expression {
    /// Reads an expression.
    pub fn parse(text: &str, variables: Variables<'_>) -> Result<Self, ExprError> {
        let tokens = tokens(text)?;
        let mut compiler = Compiler::new(text, &tokens, variables)?;
        compiler.program()?;
        Ok(compiler.out)
    }

    /// Whether the value depends on what the variable with this number starts with.
    pub const fn reads(&self, variable: u32) -> bool {
        self.reads >> variable & 1 == 1
    }

    /// Whether two runs with the same variables give the same value.
    pub const fn is_pure(&self) -> bool {
        !self.random && !self.looks.any && !self.shares
    }

    /// Whether it asks for blocks.
    pub const fn looks_around(&self) -> bool {
        self.looks.any
    }

    /// Whether it uses the memory of the whole edit, so that the order of the blocks matters.
    pub const fn shares_memory(&self) -> bool {
        self.shares
    }

    /// Whether it takes no more than a moment and only the variables decide: it has no loops, asks
    /// for no blocks and leaves nothing behind.
    pub fn is_quick(&self) -> bool {
        let is_loop = |(at, op): (usize, &Op)| {
            matches!(op.code, Code::Jump | Code::JumpUnless) && usize::from(op.to) <= at
        };
        !self.looks.any && !self.shares && !self.ops.iter().enumerate().any(is_loop)
    }

    /// What it reads of the world.
    pub fn reach(&self, space: &Space) -> Reach {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let blocks = if !self.looks.any {
            0
        } else if self.looks.unknown || self.looks.absolute && *space != Space::WORLD {
            MAX_DISTANCE.unsigned_abs()
        } else {
            space.blocks(self.looks.near) as u32
        };
        Reach {
            in_order: self.shares,
            ..Reach::blocks(blocks)
        }
    }

    /// The error of the operation with this number.
    pub(super) fn error(&self, op: usize, kind: ExprErrorKind) -> ExprError {
        let place = self.places.iter().find(|(own, _)| *own == op);
        let at = place.map_or(0..0, |(_, at)| at.clone());
        ExprError { at, kind }
    }
}

/// A value while reading: known already or in a register when the expression runs.
#[derive(Clone, Copy, Debug)]
enum Value {
    Known(f64),
    In(Register),
}

/// The jumps out of a loop that still need their goal.
#[derive(Debug, Default)]
struct Loop {
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

/// How a function that asks for blocks takes its place.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Own,
    Relative,
    Absolute,
}

struct Compiler<'a> {
    tokens: &'a [Placed<'a>],
    next: usize,
    /// The length of the text.
    end: usize,
    world: bool,
    out: Expression,
    names: HashMap<&'a str, Register>,
    /// The variables that get a value somewhere, and whether that can happen while a formula
    /// around it still needs the old one.
    assigned: HashMap<&'a str, bool>,
    constants: HashMap<u64, Register>,
    temporaries: usize,
    depth: u32,
    loops: Vec<Loop>,
    /// The value of the last statement, if it is not in `result` yet.
    pending: Option<Value>,
    result: Register,
    /// The last operation something jumps to.
    target: usize,
}

type Step<T> = Result<T, ExprError>;

fn register(place: usize) -> Register {
    // All places are below `REGISTERS`.
    Register::try_from(place % REGISTERS).unwrap_or(0)
}

impl<'a> Compiler<'a> {
    fn new(text: &str, tokens: &'a [Placed<'a>], variables: Variables<'a>) -> Step<Self> {
        let out = Expression {
            ops: Vec::new(),
            variables: Vec::new(),
            constants: Vec::new(),
            places: Vec::new(),
            reads: 0,
            looks: Looks::default(),
            random: false,
            shares: false,
        };
        let mut compiler = Self {
            tokens,
            next: 0,
            end: text.len(),
            world: variables.world,
            out,
            names: HashMap::new(),
            assigned: HashMap::new(),
            constants: HashMap::new(),
            temporaries: 0,
            depth: 0,
            loops: Vec::new(),
            pending: None,
            result: 0,
            target: 0,
        };
        for name in variables.names {
            compiler.declare(name, 0.0)?;
        }
        // No name of the text can be empty.
        compiler.result = compiler.declare("", 0.0)?;
        compiler.find_assigned();
        Ok(compiler)
    }

    // Tokens

    fn token(&self, at: usize) -> Option<Token<'a>> {
        self.tokens.get(at).map(|(token, _)| *token)
    }

    fn peek(&self) -> Option<Token<'a>> {
        self.token(self.next)
    }

    fn is_sign(&self, at: usize, signs: &[&str]) -> bool {
        matches!(self.token(at), Some(Token::Sign(sign)) if signs.contains(&sign))
    }

    fn eat(&mut self, token: Token<'_>) -> bool {
        let found = self.peek() == Some(token);
        self.next += usize::from(found);
        found
    }

    fn sign(&mut self, sign: &'static str) -> bool {
        self.eat(Token::Sign(sign))
    }

    fn expect(&mut self, sign: &'static str) -> Step<()> {
        if self.sign(sign) {
            return Ok(());
        }
        Err(self.error(ExprErrorKind::Expected(sign)))
    }

    /// The bytes of the next token, or the end of the text.
    fn here(&self) -> Range<usize> {
        let next = self.tokens.get(self.next);
        next.map_or(self.end..self.end, |(_, at)| at.clone())
    }

    /// The bytes from a token on to the last one read.
    fn since(&self, token: usize) -> Range<usize> {
        let start = self.tokens.get(token).map_or(self.end, |(_, at)| at.start);
        let last = self.next.checked_sub(1).and_then(|at| self.tokens.get(at));
        start..last.map_or(start, |(_, at)| at.end.max(start))
    }

    fn error(&self, kind: ExprErrorKind) -> ExprError {
        ExprError {
            at: self.here(),
            kind,
        }
    }

    /// The error for a token that does not fit here.
    fn unexpected(&self) -> ExprError {
        self.error(match self.peek() {
            None => ExprErrorKind::NoValue,
            Some(Token::Number(number)) => ExprErrorKind::Unexpected(number.to_string()),
            Some(Token::Name(text) | Token::Sign(text)) => {
                ExprErrorKind::Unexpected(text.to_owned())
            }
        })
    }

    /// Looks through the text for everything that gives a variable a value.
    fn find_assigned(&mut self) {
        for at in 0..self.tokens.len() {
            if self.is_sign(at, &["++", "--"]) {
                // In front of the name or behind it.
                self.note_assigned(at + 1, at);
                if let Some(before) = at.checked_sub(1) {
                    self.note_assigned(before, before);
                }
            } else if self.is_sign(at + 1, ASSIGNMENTS) {
                self.note_assigned(at, at);
            } else if let Some(Token::Name(name)) = self.token(at)
                && self.is_sign(at + 1, &["("])
            {
                let changed = match name {
                    "rotate" | "swap" => 0..2,
                    "query" | "queryRel" | "queryAbs" => 3..5,
                    _ => continue,
                };
                for name in self.names_in_call(at + 1, changed) {
                    self.note_assigned(name, at);
                }
            }
        }
    }

    /// Notes that the name at a token gets a value by something that begins at `start`.
    fn note_assigned(&mut self, name: usize, start: usize) {
        let Some(Token::Name(name)) = self.token(name) else {
            return;
        };
        let begins_statement = match start.checked_sub(1).and_then(|at| self.token(at)) {
            None | Some(Token::Name("else" | "do") | Token::Sign(";" | "{" | "}" | ")")) => true,
            Some(Token::Sign("(")) => {
                start.checked_sub(2).and_then(|at| self.token(at)) == Some(Token::Name("for"))
            }
            _ => false,
        };
        *self.assigned.entry(name).or_default() |= !begins_statement;
    }

    /// The tokens of those arguments of a call that are nothing but a name.
    fn names_in_call(&self, bracket: usize, arguments: Range<usize>) -> Vec<usize> {
        let (mut open, mut argument) = (0_usize, 0);
        let mut names = Vec::new();
        for at in bracket..self.tokens.len() {
            match self.token(at) {
                Some(Token::Sign("(")) => open += 1,
                Some(Token::Sign(")")) => open -= 1,
                Some(Token::Sign(",")) if open == 1 => argument += 1,
                Some(Token::Name(_))
                    if arguments.contains(&argument)
                        && self.is_sign(at - 1, &["(", ","])
                        && self.is_sign(at + 1, &[")", ","]) =>
                {
                    names.push(at);
                }
                _ => {}
            }
            if open == 0 || argument >= arguments.end {
                break;
            }
        }
        names
    }

    // Registers and operations

    fn declare(&mut self, name: &'a str, start: f64) -> Step<Register> {
        let variables = &mut self.out.variables;
        if variables.len() == MAX_VARIABLES {
            return Err(self.error(ExprErrorKind::TooLong));
        }
        let place = register(variables.len());
        variables.push(start);
        self.names.insert(name, place);
        Ok(place)
    }

    fn temporary(&mut self) -> Step<Register> {
        let place = FIRST_TEMPORARY + self.temporaries;
        if place >= FIRST_CONSTANT {
            return Err(self.error(ExprErrorKind::TooLong));
        }
        self.temporaries += 1;
        Ok(register(place))
    }

    fn place_of(&mut self, value: Value) -> Step<Register> {
        let number = match value {
            Value::In(place) => return Ok(place),
            Value::Known(number) => number,
        };
        if let Some(place) = self.constants.get(&number.to_bits()) {
            return Ok(*place);
        }
        let place = FIRST_CONSTANT + self.out.constants.len();
        if place >= REGISTERS {
            return Err(self.error(ExprErrorKind::TooLong));
        }
        self.out.constants.push(number);
        self.constants.insert(number.to_bits(), register(place));
        Ok(register(place))
    }

    /// Adds an operation and answers its number.
    fn emit(&mut self, code: Code, to: Register, [a, b]: [Register; 2]) -> Step<usize> {
        self.emit_op(Op {
            code,
            function: 0,
            to,
            a,
            b,
        })
    }

    fn emit_op(&mut self, op: Op) -> Step<usize> {
        if self.out.ops.len() == MAX_OPS {
            return Err(self.error(ExprErrorKind::TooLong));
        }
        self.out.ops.push(op);
        Ok(self.out.ops.len() - 1)
    }

    /// Adds an operation that can fail, for the text from a token on.
    fn emit_risky(
        &mut self,
        (code, start): (Code, usize),
        to: Register,
        values: [Register; 2],
    ) -> Step<usize> {
        let at = self.since(start);
        let op = self.emit(code, to, values)?;
        self.out.places.push((op, at));
        Ok(op)
    }

    /// The number of the next operation, as a goal of jumps.
    fn label(&mut self) -> usize {
        self.target = self.out.ops.len();
        self.target
    }

    /// Lets jumps go on at the next operation.
    fn land(&mut self, jumps: Vec<usize>) {
        let to = self.label();
        for jump in jumps {
            self.aim(jump, to);
        }
    }

    fn aim(&mut self, jump: usize, to: usize) {
        // At most `MAX_OPS`.
        self.out.ops[jump].to = Register::try_from(to).unwrap_or(0);
    }

    fn jump(&mut self) -> Step<usize> {
        self.emit(Code::Jump, 0, [0; 2])
    }

    fn jump_to(&mut self, to: usize) -> Step<()> {
        let jump = self.jump()?;
        self.aim(jump, to);
        Ok(())
    }

    fn jump_unless(&mut self, condition: Value) -> Step<usize> {
        let a = self.place_of(condition)?;
        self.emit(Code::JumpUnless, 0, [a, 0])
    }

    /// Puts a value into a register.
    fn store(&mut self, to: Register, value: Value) -> Step<()> {
        let from = self.place_of(value)?;
        if from == to {
            return Ok(());
        }
        let count = self.out.ops.len();
        // A result on its way can go to its goal at once.
        if (FIRST_TEMPORARY..FIRST_CONSTANT).contains(&usize::from(from))
            && self.target < count
            && let Some(last) = self.out.ops.last_mut()
            && last.code.has_result()
            && last.to == from
        {
            last.to = to;
            return Ok(());
        }
        self.emit(Code::Move, to, [from; 2]).map(drop)
    }

    /// Adds an operation that only calculates, or its result if the values are known. The
    /// temporary registers from `mark` on are free again.
    fn calculate(
        &mut self,
        (code, function): (Code, u8),
        [a, b]: [Value; 2],
        mark: usize,
    ) -> Step<Value> {
        let mut op = Op {
            code,
            function,
            to: 0,
            a: 0,
            b: 0,
        };
        if let (Value::Known(a), Value::Known(b)) = (a, b) {
            return Ok(Value::Known(compute(op, a, b)));
        }
        op.a = self.place_of(a)?;
        op.b = self.place_of(b)?;
        self.temporaries = mark;
        op.to = self.temporary()?;
        self.emit_op(op)?;
        Ok(Value::In(op.to))
    }

    fn one(&mut self, code: Code, value: Value, mark: usize) -> Step<Value> {
        self.calculate((code, 0), [value; 2], mark)
    }

    fn two(&mut self, code: Code, values: [Value; 2], mark: usize) -> Step<Value> {
        self.calculate((code, 0), values, mark)
    }

    // Statements

    fn program(&mut self) -> Step<()> {
        if self.tokens.is_empty() {
            return Err(self.error(ExprErrorKind::NoValue));
        }
        self.statements()?;
        if self.peek().is_some() {
            return Err(self.unexpected());
        }
        let value = self.pending.take().unwrap_or(Value::In(self.result));
        let a = self.place_of(value)?;
        self.emit(Code::Return, 0, [a; 2]).map(drop)
    }

    /// Reads statements up to a `}` or the end.
    fn statements(&mut self) -> Step<()> {
        loop {
            while self.sign(";") {}
            if matches!(self.peek(), None | Some(Token::Sign("}"))) {
                return Ok(());
            }
            self.statement()?;
            let closed = self.next.checked_sub(1).and_then(|at| self.token(at));
            let ends = matches!(self.peek(), None | Some(Token::Sign(";" | "}")));
            if !ends && closed != Some(Token::Sign("}")) {
                return Err(self.unexpected());
            }
        }
    }

    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Step<T>) -> Step<T> {
        if self.depth == MAX_DEPTH {
            return Err(self.error(ExprErrorKind::TooDeep));
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    fn statement(&mut self) -> Step<()> {
        self.nested(|own| {
            let mark = own.temporaries;
            let word = match own.peek() {
                Some(Token::Name(name)) => WORDS.iter().find(|&&word| word == name),
                Some(Token::Sign("{")) => Some(&"{"),
                _ => None,
            };
            let Some(&word) = word else {
                let value = own.expression()?;
                own.temporaries = mark;
                own.pending = Some(value);
                return Ok(());
            };
            own.keep_pending()?;
            let start = own.next;
            own.next += 1;
            match word {
                "{" => {
                    own.statements()?;
                    own.expect("}")?;
                }
                "if" => own.branch()?,
                "while" => own.while_loop(start)?,
                "do" => own.do_loop(start)?,
                "for" => own.for_loop(start)?,
                "return" => {
                    let bare = matches!(own.peek(), None | Some(Token::Sign(";" | "}")));
                    let value = if bare {
                        Value::Known(0.0)
                    } else {
                        own.expression()?
                    };
                    let a = own.place_of(value)?;
                    own.emit(Code::Return, 0, [a; 2])?;
                }
                "break" | "continue" => {
                    let jump = own.jump()?;
                    let Some(around) = own.loops.last_mut() else {
                        own.next = start;
                        return Err(own.error(ExprErrorKind::OutsideLoop));
                    };
                    if word == "break" {
                        around.breaks.push(jump);
                    } else {
                        around.continues.push(jump);
                    }
                }
                _ => {
                    own.next = start;
                    return Err(own.unexpected());
                }
            }
            own.keep_pending()?;
            own.temporaries = mark;
            Ok(())
        })
    }

    /// Puts the value of the last statement where it is found whatever comes next.
    fn keep_pending(&mut self) -> Step<()> {
        match self.pending.take() {
            Some(value) => self.store(self.result, value),
            None => Ok(()),
        }
    }

    /// A statement inside another one.
    fn body(&mut self) -> Step<()> {
        self.statement()?;
        self.keep_pending()
    }

    fn condition(&mut self) -> Step<usize> {
        self.expect("(")?;
        let mark = self.temporaries;
        let value = self.expression()?;
        self.expect(")")?;
        self.temporaries = mark;
        self.jump_unless(value)
    }

    fn branch(&mut self) -> Step<()> {
        let mut ends = Vec::new();
        loop {
            let unless = self.condition()?;
            self.body()?;
            let before = self.next;
            self.sign(";");
            if !self.eat(Token::Name("else")) {
                self.next = before;
                ends.push(unless);
                break;
            }
            ends.push(self.jump()?);
            self.land(vec![unless]);
            if !self.eat(Token::Name("if")) {
                self.body()?;
                break;
            }
        }
        self.land(ends);
        Ok(())
    }

    /// Begins the body of a loop: counts how often it runs. Answers the operation to finish in
    /// [`end_loop`](Self::end_loop).
    fn pass(&mut self, start: usize, counter: Register) -> Step<usize> {
        self.loops.push(Loop::default());
        self.emit_risky((Code::Pass, start), 0, [counter, 0])
    }

    fn counter(&mut self) -> Step<Register> {
        let counter = self.temporary()?;
        self.store(counter, Value::Known(0.0))?;
        Ok(counter)
    }

    /// Ends a loop whose passes begin at `top`. `exits` leave it.
    fn end_loop(&mut self, top: usize, pass: usize, mut exits: Vec<usize>) {
        // At most `MAX_OPS`.
        self.out.ops[pass].b = Register::try_from(self.out.ops.len() - top).unwrap_or(0);
        exits.extend(self.loops.pop().unwrap_or_default().breaks);
        self.land(exits);
    }

    /// Lets the `continue` of the innermost loop go on here.
    fn land_continues(&mut self) {
        let continues = self.loops.last_mut();
        let jumps = continues.map(|own| std::mem::take(&mut own.continues));
        self.land(jumps.unwrap_or_default());
    }

    fn while_loop(&mut self, start: usize) -> Step<()> {
        let counter = self.counter()?;
        let top = self.label();
        let unless = self.condition()?;
        let pass = self.pass(start, counter)?;
        self.body()?;
        self.land_continues();
        self.jump_to(top)?;
        self.end_loop(top, pass, vec![unless]);
        Ok(())
    }

    fn do_loop(&mut self, start: usize) -> Step<()> {
        let counter = self.counter()?;
        let top = self.label();
        let pass = self.pass(start, counter)?;
        self.body()?;
        self.sign(";");
        if !self.eat(Token::Name("while")) {
            return Err(self.error(ExprErrorKind::Expected("while")));
        }
        self.land_continues();
        let unless = self.condition()?;
        self.jump_to(top)?;
        self.end_loop(top, pass, vec![unless]);
        Ok(())
    }

    fn for_loop(&mut self, start: usize) -> Step<()> {
        self.expect("(")?;
        let name = match self.peek() {
            Some(Token::Name(name)) if self.is_sign(self.next + 1, &["="]) => Some(name),
            _ => None,
        };
        self.expression()?;
        if let Some(name) = name
            && self.sign(",")
        {
            return self.counting_loop(start, name);
        }
        self.expect(";")?;
        let counter = self.counter()?;
        let mark = self.temporaries;
        let top = self.label();
        let condition = self.expression()?;
        self.expect(";")?;
        self.temporaries = mark;
        let unless = self.jump_unless(condition)?;
        let into = self.jump()?;
        let step = self.label();
        self.expression()?;
        self.temporaries = mark;
        self.expect(")")?;
        self.jump_to(top)?;
        self.land(vec![into]);
        let pass = self.pass(start, counter)?;
        self.body()?;
        self.land_continues();
        self.jump_to(step)?;
        self.end_loop(top, pass, vec![unless]);
        Ok(())
    }

    /// `for (i = 1, 5)`: both ends are only computed once, and the body cannot change how often it
    /// runs.
    fn counting_loop(&mut self, start: usize, name: &'a str) -> Step<()> {
        let variable = self.names.get(name).copied().unwrap_or(self.result);
        let current = self.temporary()?;
        self.emit(Code::Move, current, [variable; 2])?;
        let last = self.temporary()?;
        let value = self.expression()?;
        self.expect(")")?;
        self.store(last, value)?;
        let counter = self.counter()?;
        let mark = self.temporaries;
        let top = self.label();
        let values = [Value::In(current), Value::In(last)];
        let goes_on = self.two(Code::LessOrEqual, values, mark)?;
        self.temporaries = mark;
        let unless = self.jump_unless(goes_on)?;
        let pass = self.pass(start, counter)?;
        self.emit(Code::Move, variable, [current; 2])?;
        self.body()?;
        self.land_continues();
        let one = self.place_of(Value::Known(1.0))?;
        self.emit(Code::Add, current, [current, one])?;
        self.jump_to(top)?;
        self.end_loop(top, pass, vec![unless]);
        Ok(())
    }

    // Values

    /// The name at a token as a variable that is about to change.
    fn variable(&self, token: usize) -> Step<Register> {
        let Some((own, at)) = self.tokens.get(token) else {
            return Err(self.error(ExprErrorKind::NoVariable));
        };
        let error = |kind| {
            let at = at.clone();
            Err(ExprError { at, kind })
        };
        let Token::Name(name) = own else {
            return error(ExprErrorKind::NoVariable);
        };
        if CONSTANTS.iter().any(|(own, _)| own == name) {
            return error(ExprErrorKind::Constant((*name).to_owned()));
        }
        match self.names.get(name) {
            Some(place) => Ok(*place),
            None => error(ExprErrorKind::UnknownVariable((*name).to_owned())),
        }
    }

    /// The same, but a new name becomes a variable that starts with a number.
    fn variable_or_new(&mut self, token: usize, start: f64) -> Step<Register> {
        match (self.variable(token), self.token(token)) {
            (Err(error), Some(Token::Name(name)))
                if matches!(error.kind, ExprErrorKind::UnknownVariable(_)) =>
            {
                self.declare(name, start)
            }
            (result, _) => result,
        }
    }

    fn note_read(&mut self, variable: Register) {
        self.out.reads |= 1_u64.checked_shl(variable.into()).unwrap_or(0);
    }

    /// The value of a variable. If it may change while the value is still needed, a copy.
    fn read(&mut self, token: usize) -> Step<Value> {
        let place = self.variable(token)?;
        self.note_read(place);
        let Some(Token::Name(name)) = self.token(token) else {
            return Ok(Value::In(place));
        };
        if self.assigned.get(name) != Some(&true) {
            return Ok(Value::In(place));
        }
        let copy = self.temporary()?;
        self.emit(Code::Move, copy, [place; 2])?;
        Ok(Value::In(copy))
    }

    fn expression(&mut self) -> Step<Value> {
        self.nested(|own| {
            let token = own.next;
            let operator = match own.token(token + 1) {
                Some(Token::Sign(sign)) if ASSIGNMENTS.contains(&sign) => sign,
                _ => return own.choice(),
            };
            if !matches!(own.peek(), Some(Token::Name(_))) {
                return own.choice();
            }
            let mark = own.temporaries;
            own.next += 2;
            if operator == "=" {
                // Read first, since the variable may not exist before.
                let value = own.expression()?;
                let to = own.variable_or_new(token, 0.0)?;
                own.store(to, value)?;
            } else {
                let to = own.variable(token)?;
                let old = own.read(token)?;
                let by = own.expression()?;
                let value = own.operate(operator, [old, by], mark)?;
                own.store(to, value)?;
            }
            own.temporaries = mark;
            own.changed(token)
        })
    }

    /// The value of a variable that was just changed.
    fn changed(&mut self, token: usize) -> Step<Value> {
        // Reading it back does not make the value from outside matter.
        let reads = self.out.reads;
        let value = self.read(token)?;
        self.out.reads = reads;
        Ok(value)
    }

    fn choice(&mut self) -> Step<Value> {
        let mark = self.temporaries;
        let mut condition = self.binary(0)?;
        if !self.is_sign(self.next, &["?"]) {
            return Ok(condition);
        }
        let mut ends = Vec::new();
        self.temporaries = mark;
        let to = self.temporary()?;
        let inner = self.temporaries;
        while self.sign("?") {
            let unless = self.jump_unless(condition)?;
            self.temporaries = inner;
            let value = self.expression()?;
            self.store(to, value)?;
            ends.push(self.jump()?);
            self.expect(":")?;
            self.land(vec![unless]);
            self.temporaries = inner;
            condition = self.binary(0)?;
        }
        self.store(to, condition)?;
        self.land(ends);
        self.temporaries = inner;
        Ok(Value::In(to))
    }

    /// Reads operators with two values that bind at least as tight as `level`.
    fn binary(&mut self, level: u8) -> Step<Value> {
        let mark = self.temporaries;
        let mut left = self.power()?;
        while let Some(Token::Sign(sign)) = self.peek()
            && let Some(own) = level_of(sign)
            && own >= level
        {
            self.next += 1;
            left = match sign {
                "||" | "&&" => self.logic(sign, left, own, mark)?,
                _ => {
                    let right = self.nested(|compiler| compiler.binary(own + 1))?;
                    self.operate(sign, [left, right], mark)?
                }
            };
        }
        Ok(left)
    }

    /// `&&` and `||`: the right side only counts, and only runs, if the left one does not decide.
    fn logic(&mut self, sign: &str, left: Value, level: u8, mark: usize) -> Step<Value> {
        let left = self.one(Code::Truth, left, mark)?;
        self.temporaries = mark;
        let to = self.temporary()?;
        self.store(to, left)?;
        let decided = if sign == "&&" {
            self.jump_unless(Value::In(to))?
        } else {
            let unless = self.jump_unless(Value::In(to))?;
            let decided = self.jump()?;
            self.land(vec![unless]);
            decided
        };
        let inner = self.temporaries;
        let right = self.nested(|compiler| compiler.binary(level + 1))?;
        let right = self.one(Code::Truth, right, inner)?;
        self.store(to, right)?;
        self.temporaries = inner;
        self.land(vec![decided]);
        Ok(Value::In(to))
    }

    /// An operator, also as the first half of an assignment.
    fn operate(&mut self, sign: &str, [a, b]: [Value; 2], mark: usize) -> Step<Value> {
        let (code, values) = match sign {
            "+" | "+=" => (Code::Add, [a, b]),
            "-" | "-=" => (Code::Subtract, [a, b]),
            "*" | "*=" => (Code::Multiply, [a, b]),
            "/" | "/=" => (Code::Divide, [a, b]),
            "%" | "%=" => (Code::Remainder, [a, b]),
            "<<" => (Code::Left, [a, b]),
            ">>" => (Code::Right, [a, b]),
            "<" => (Code::Less, [a, b]),
            ">" => (Code::Less, [b, a]),
            "<=" => (Code::LessOrEqual, [a, b]),
            ">=" => (Code::LessOrEqual, [b, a]),
            "==" => (Code::Equal, [a, b]),
            "!=" => (Code::Unequal, [a, b]),
            "~=" => (Code::Near, [a, b]),
            _ => return self.raise(a, b, mark),
        };
        self.two(code, values, mark)
    }

    /// A power; small whole ones, which most formulas have, as a product.
    fn raise(&mut self, base: Value, exponent: Value, mark: usize) -> Step<Value> {
        if let (Value::In(_), Value::Known(exponent)) = (base, exponent) {
            let inner = self.temporaries;
            #[allow(clippy::float_cmp, reason = "exactly these numbers")]
            if exponent == 2.0 {
                return self.two(Code::Multiply, [base; 2], mark);
            } else if exponent == 3.0 {
                let square = self.two(Code::Multiply, [base; 2], inner)?;
                return self.two(Code::Multiply, [square, base], mark);
            } else if exponent == 4.0 {
                let square = self.two(Code::Multiply, [base; 2], mark)?;
                return self.two(Code::Multiply, [square; 2], mark);
            }
        }
        self.two(Code::Power, [base, exponent], mark)
    }

    fn power(&mut self) -> Step<Value> {
        let mark = self.temporaries;
        let base = self.prefix()?;
        if !self.sign("^") {
            return Ok(base);
        }
        let exponent = self.nested(Self::power)?;
        self.raise(base, exponent, mark)
    }

    fn prefix(&mut self) -> Step<Value> {
        let mark = self.temporaries;
        let Some(Token::Sign(sign @ ("-" | "+" | "!" | "~" | "++" | "--"))) = self.peek() else {
            return self.postfix();
        };
        self.next += 1;
        if let "++" | "--" = sign {
            let token = self.next;
            let to = self.variable(token)?;
            let old = self.read(token)?;
            self.next += 1;
            let values = [old, Value::Known(1.0)];
            let value = self.operate(&sign[..1], values, mark)?;
            self.store(to, value)?;
            self.temporaries = mark;
            return self.changed(token);
        }
        let value = self.nested(Self::prefix)?;
        match sign {
            "-" => self.one(Code::Negate, value, mark),
            "!" => self.one(Code::Not, value, mark),
            "~" => self.one(Code::Complement, value, mark),
            _ => Ok(value),
        }
    }

    fn postfix(&mut self) -> Step<Value> {
        let mark = self.temporaries;
        let token = self.next;
        let mut value = self.primary()?;
        loop {
            if self.sign("!") {
                value = self.one(Code::Factorial, value, mark)?;
            } else if self.is_sign(self.next, &["++", "--"]) {
                if self.next != token + 1 {
                    return Err(ExprError {
                        at: self.since(token),
                        kind: ExprErrorKind::NoVariable,
                    });
                }
                let to = self.variable(token)?;
                let code = if self.sign("++") {
                    Code::Add
                } else {
                    self.next += 1;
                    Code::Subtract
                };
                self.temporaries = mark;
                let old = self.temporary()?;
                self.emit(Code::Move, old, [to; 2])?;
                let one = self.place_of(Value::Known(1.0))?;
                self.emit(code, to, [to, one])?;
                value = Value::In(old);
            } else {
                return Ok(value);
            }
        }
    }

    fn primary(&mut self) -> Step<Value> {
        let token = self.next;
        match self.peek() {
            Some(Token::Number(number)) => {
                self.next += 1;
                Ok(Value::Known(number))
            }
            Some(Token::Sign("(")) => {
                self.next += 1;
                let value = self.expression()?;
                self.expect(")")?;
                Ok(value)
            }
            Some(Token::Name(name)) if !WORDS.contains(&name) => {
                if self.is_sign(token + 1, &["("]) {
                    return self.call(name);
                }
                if let Some((_, number)) = CONSTANTS.iter().find(|(own, _)| *own == name) {
                    self.next += 1;
                    return Ok(Value::Known(*number));
                }
                let value = self.read(token)?;
                self.next += 1;
                Ok(value)
            }
            None | Some(Token::Sign(")" | "}" | ";" | "," | ":")) => {
                Err(self.error(ExprErrorKind::NoValue))
            }
            _ => Err(self.unexpected()),
        }
    }

    // Functions

    /// Reads the brackets of a call and answers where each argument begins.
    fn arguments(&mut self, mut each: impl FnMut(&mut Self, usize) -> Step<()>) -> Step<usize> {
        self.expect("(")?;
        let mut count = 0;
        if self.sign(")") {
            return Ok(0);
        }
        loop {
            each(self, count)?;
            count += 1;
            if !self.sign(",") {
                self.expect(")")?;
                return Ok(count);
            }
        }
    }

    /// Reads arguments into registers one after the other and answers the first one.
    fn row(
        &mut self,
        start: usize,
        (function, values): (&'static str, &'static str),
        counts: &[usize],
    ) -> Step<(Register, usize)> {
        let first = register(FIRST_TEMPORARY + self.temporaries);
        let most = counts.iter().copied().max().unwrap_or(0);
        let count = self.arguments(|own, at| {
            let mark = own.temporaries;
            let value = own.expression()?;
            if at < most {
                own.temporaries = mark;
                let to = own.temporary()?;
                own.store(to, value)?;
            }
            Ok(())
        })?;
        self.check_count(start, (function, values), counts.contains(&count))?;
        Ok((first, count))
    }

    fn check_count(
        &self,
        start: usize,
        (function, values): (&'static str, &'static str),
        fits: bool,
    ) -> Step<()> {
        if fits {
            return Ok(());
        }
        Err(ExprError {
            at: self.since(start),
            kind: ExprErrorKind::WrongCount { function, values },
        })
    }

    fn call(&mut self, name: &'a str) -> Step<Value> {
        let start = self.next;
        let mark = self.temporaries;
        self.next += 1;
        if let Some(function) = functions::find(name) {
            let mut values = [Value::Known(0.0); 2];
            let count = self.arguments(|own, at| {
                let value = own.expression()?;
                if let Some(place) = values.get_mut(at) {
                    *place = value;
                }
                Ok(())
            })?;
            let (names, wanted) = match function.code {
                Code::Call => ("x", 1),
                _ => ("y, x", 2),
            };
            self.check_count(start, (function.name, names), count == wanted)?;
            if wanted == 1 {
                values[1] = values[0];
            }
            return self.calculate((function.code, function.number), values, mark);
        }
        let result = match name {
            "min" => return self.extreme(start, "min", Code::Min),
            "max" => return self.extreme(start, "max", Code::Max),
            "swap" | "rotate" => {
                self.turn(start, name == "rotate")?;
                self.temporaries = mark;
                return Ok(Value::Known(0.0));
            }
            "random" => {
                self.out.random = true;
                self.row(start, ("random", ""), &[0])?;
                (Code::Random, [0; 2])
            }
            "randint" => {
                self.out.random = true;
                let (a, _) = self.row(start, ("randint", "n"), &[1])?;
                (Code::RandomBelow, [a; 2])
            }
            "perlin" => {
                let names = "seed, x, y, z, frequency, octaves, persistence";
                let (a, _) = self.row(start, ("perlin", names), &[7])?;
                (Code::Perlin, [a; 2])
            }
            "voronoi" => {
                let names = "seed, x, y, z, frequency";
                let (a, _) = self.row(start, ("voronoi", names), &[5])?;
                (Code::Voronoi, [a; 2])
            }
            "ridgedmulti" => {
                let names = "seed, x, y, z, frequency, octaves";
                let (a, _) = self.row(start, ("ridgedmulti", names), &[6])?;
                (Code::Ridged, [a; 2])
            }
            "query" => return self.query(start, "query", Look::Own),
            "queryRel" => return self.query(start, "queryRel", Look::Relative),
            "queryAbs" => return self.query(start, "queryAbs", Look::Absolute),
            "megabuf" => return self.buffer(start, "megabuf", [Code::Load, Code::Store]),
            "gmegabuf" => {
                self.out.shares = true;
                return self.buffer(start, "gmegabuf", [Code::LoadShared, Code::StoreShared]);
            }
            "closest" | "gclosest" => {
                let shared = name == "gclosest";
                self.out.shares |= shared;
                let name = if shared { "gclosest" } else { "closest" };
                let names = "x, y, z, index, count, stride";
                let (a, _) = self.row(start, (name, names), &[6])?;
                let code = if shared {
                    Code::ClosestShared
                } else {
                    Code::Closest
                };
                (code, [a; 2])
            }
            _ => {
                self.next = start;
                let kind = ExprErrorKind::UnknownFunction(name.to_owned());
                return Err(self.error(kind));
            }
        };
        self.temporaries = mark;
        let to = self.temporary()?;
        self.emit_risky((result.0, start), to, result.1)?;
        Ok(Value::In(to))
    }

    /// `min` and `max` of any number of values.
    fn extreme(&mut self, start: usize, name: &'static str, code: Code) -> Step<Value> {
        let mark = self.temporaries;
        let mut best = None;
        let count = self.arguments(|own, _| {
            let value = own.expression()?;
            best = Some(match best {
                None => value,
                Some(best) => own.two(code, [best, value], mark)?,
            });
            Ok(())
        })?;
        self.check_count(start, (name, "a, b, …"), count >= 2)?;
        Ok(best.unwrap_or(Value::Known(0.0)))
    }

    /// `swap(x, y)` and `rotate(x, y, angle)`.
    fn turn(&mut self, start: usize, rotates: bool) -> Step<()> {
        let mut places = [0; 2];
        let mut old = [Value::Known(0.0); 2];
        let mut angle = Value::Known(0.0);
        let count = self.arguments(|own, at| {
            if at >= 2 {
                angle = own.expression()?;
                return Ok(());
            }
            let token = own.next;
            if !own.is_sign(token + 1, &[",", ")"]) {
                return Err(own.error(ExprErrorKind::NoVariable));
            }
            places[at] = own.variable(token)?;
            own.note_read(places[at]);
            // A copy in any case: both change while the old values are still needed.
            let copy = own.temporary()?;
            own.emit(Code::Move, copy, [places[at]; 2])?;
            old[at] = Value::In(copy);
            own.next += 1;
            Ok(())
        })?;
        let (names, wanted) = if rotates {
            (("rotate", "x, y, angle"), 3)
        } else {
            (("swap", "x, y"), 2)
        };
        self.check_count(start, names, count == wanted)?;
        let [x, y] = old;
        let new = if rotates {
            let mut part = |name: &str| {
                let function = functions::find(name).map_or(0, |found| found.number);
                let mark = self.temporaries;
                self.calculate((Code::Call, function), [angle; 2], mark)
            };
            let (cos, sin) = (part("cos")?, part("sin")?);
            let mut mixed = |code, a: [Value; 2], b: [Value; 2]| {
                let mark = self.temporaries;
                let a = self.two(Code::Multiply, a, mark)?;
                let inner = self.temporaries;
                let b = self.two(Code::Multiply, b, inner)?;
                self.two(code, [a, b], mark)
            };
            [
                mixed(Code::Subtract, [x, cos], [y, sin])?,
                mixed(Code::Add, [x, sin], [y, cos])?,
            ]
        } else {
            [y, x]
        };
        for (to, value) in places.into_iter().zip(new) {
            let from = self.place_of(value)?;
            self.emit(Code::Move, to, [from; 2])?;
        }
        Ok(())
    }

    /// `megabuf(index)` and `megabuf(index, value)`.
    fn buffer(&mut self, start: usize, name: &'static str, codes: [Code; 2]) -> Step<Value> {
        let mark = self.temporaries;
        let (a, count) = self.row(start, (name, "index, value"), &[1, 2])?;
        self.temporaries = mark;
        let to = self.temporary()?;
        self.emit_risky((codes[count - 1], start), to, [a, a + 1])?;
        Ok(Value::In(to))
    }

    fn query(&mut self, start: usize, name: &'static str, look: Look) -> Step<Value> {
        if !self.world {
            self.next = start;
            return Err(self.error(ExprErrorKind::NoWorld));
        }
        let mark = self.temporaries;
        let first = register(FIRST_TEMPORARY + mark);
        let mut steps = [None; 3];
        let mut found = [None; 2];
        let count = self.arguments(|own, at| {
            let token = own.next;
            let named = matches!(own.peek(), Some(Token::Name(name))
                if CONSTANTS.iter().all(|(own, _)| *own != name));
            let before = own.temporaries;
            let value = if at >= 3 && named && own.is_sign(token + 1, &[",", ")"]) {
                // A new variable takes anything, and any variable gets what was found.
                let place = own.variable_or_new(token, -1.0)?;
                let value = own.read(token)?;
                own.next += 1;
                if let Some(slot) = found.get_mut(at - 3) {
                    *slot = Some(place);
                }
                value
            } else {
                own.expression()?
            };
            if let Some(step) = steps.get_mut(at) {
                *step = match (look, value) {
                    (Look::Relative, Value::Known(by)) => Some(by),
                    (Look::Relative, _) => None,
                    _ => own.step(&own.tokens[token..own.next], at),
                };
            }
            if at < 5 {
                own.temporaries = before;
                let to = own.temporary()?;
                own.store(to, value)?;
            }
            Ok(())
        })?;
        let names = match look {
            Look::Relative => "dx, dy, dz, type, data",
            _ => "x, y, z, type, data",
        };
        self.check_count(start, (name, names), count == 5)?;
        let looks = &mut self.out.looks;
        looks.any = true;
        looks.absolute |= look == Look::Absolute;
        for (near, step) in looks.near.iter_mut().zip(steps) {
            match step {
                Some(step) => *near = near.max(step.abs()),
                None => looks.unknown = true,
            }
        }
        let code = match look {
            Look::Own => Code::Query,
            Look::Relative => Code::QueryRelative,
            Look::Absolute => Code::QueryAbsolute,
        };
        let to = self.temporary()?;
        self.emit_risky((code, start), to, [first; 2])?;
        for (place, from) in found.into_iter().zip([first + 3, first + 4]) {
            if let Some(place) = place {
                self.emit(Code::Move, place, [from; 2])?;
            }
        }
        // The result moves to the first free register, over the arguments.
        self.temporaries = mark;
        let result = self.temporary()?;
        self.emit(Code::Move, result, [to; 2])?;
        Ok(Value::In(result))
    }

    /// How far `x`, `x+2` or `x-2` is from the own coordinate of an axis; `None` for anything
    /// else.
    fn step(&self, tokens: &[Placed<'a>], axis: usize) -> Option<f64> {
        let own = ["x", "y", "z"][axis];
        let (Token::Name(name), _) = tokens.first()? else {
            return None;
        };
        if *name != own || self.assigned.contains_key(own) {
            return None;
        }
        match tokens {
            [_] => Some(0.0),
            [_, (Token::Sign("+" | "-"), _), (Token::Number(by), _)] => Some(*by),
            _ => None,
        }
    }
}

/// How tight an operator with two values binds.
fn level_of(sign: &str) -> Option<u8> {
    Some(match sign {
        "||" => 0,
        "&&" => 1,
        "==" | "!=" | "~=" => 2,
        "<" | ">" | "<=" | ">=" => 3,
        "<<" | ">>" => 4,
        "+" | "-" => 5,
        "*" | "/" | "%" => 6,
        _ => return None,
    })
}
