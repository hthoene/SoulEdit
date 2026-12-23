//! Splits an expression into numbers, names and signs.

use std::ops::Range;

use super::{ExprError, ExprErrorKind};

/// The smallest piece with a meaning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token<'a> {
    /// A number.
    Number(f64),
    /// A variable, constant, function or word of the language.
    Name(&'a str),
    /// An operator, bracket or separator.
    Sign(&'static str),
}

/// A token and its bytes in the text.
pub type Placed<'a> = (Token<'a>, Range<usize>);

/// All signs, longer ones before those they begin with.
const SIGNS: &[&str] = &[
    "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "~=", "&&", "||", "+=", "-=", "*=", "/=", "%=",
    "^=", "+", "-", "*", "/", "%", "^", "<", ">", "=", "!", "~", "?", ":", "(", ")", "{", "}", ",",
    ";",
];

/// The signs that give a variable a new value.
pub const ASSIGNMENTS: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "^="];

/// The words that begin a statement and are no names.
pub const WORDS: &[&str] = &[
    "if", "else", "while", "do", "for", "break", "continue", "return",
];

const fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Splits a whole text.
pub fn tokens(text: &str) -> Result<Vec<Placed<'_>>, ExprError> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(first) = text[at..].chars().next() {
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }
        let rest = &text[at..];
        let (token, length) = if let Some((number, length)) = number(rest) {
            (Token::Number(number), length)
        } else if first.is_ascii_alphabetic() || first == '_' {
            let length = rest.bytes().take_while(|&b| in_name(b)).count();
            (Token::Name(&rest[..length]), length)
        } else if let Some(sign) = SIGNS.iter().find(|&&sign| rest.starts_with(sign)) {
            (Token::Sign(sign), sign.len())
        } else {
            return Err(ExprError {
                at: at..at + first.len_utf8(),
                kind: ExprErrorKind::Unexpected(first.to_string()),
            });
        };
        tokens.push((token, at..at + length));
        at += length;
    }
    Ok(tokens)
}

/// The number a text begins with, and its length.
fn number(text: &str) -> Option<(f64, usize)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let rest = bytes.get(from..).unwrap_or_default();
        rest.iter().take_while(|b| b.is_ascii_digit()).count()
    };
    let whole = digits(0);
    let mut end = whole;
    if bytes.get(end) == Some(&b'.') {
        let decimals = digits(end + 1);
        if whole + decimals == 0 {
            return None;
        }
        end += 1 + decimals;
    }
    if end == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    Some((text[..end].parse().ok()?, end))
}

/// How many bytes at the beginning of a text belong to an expression that stands in a mask or
/// pattern: up to a space, comma, `]` or single `&` outside of its brackets.
pub(crate) fn length(text: &str) -> usize {
    let mut open = 0_usize;
    let mut bytes = text.bytes().enumerate().peekable();
    while let Some((at, byte)) = bytes.next() {
        match byte {
            b'(' | b'{' => open += 1,
            b')' | b'}' => open = open.saturating_sub(1),
            b' ' | b',' if open == 0 => return at,
            b']' => return at,
            b'&' if bytes.next_if(|&(_, next)| next == b'&').is_none() => return at,
            _ => {}
        }
    }
    text.len()
}

/// Whether an expression gives the variable `name` a value with an operator. Tells the letters
/// of flags from variables at the end of a line, so the text may be faulty.
pub fn assigns(text: &str, name: &str) -> bool {
    let Ok(tokens) = tokens(text) else {
        return false;
    };
    let is = |at: usize, signs: &[&str]| {
        let token = tokens.get(at).map(|(token, _)| token);
        matches!(token, Some(Token::Sign(sign)) if signs.contains(sign))
    };
    let mut names = tokens.iter().enumerate();
    names.any(|(at, (token, _))| {
        *token == Token::Name(name)
            && (is(at + 1, ASSIGNMENTS)
                || is(at + 1, &["++", "--"])
                || at > 0 && is(at - 1, &["++", "--"]))
    })
}
