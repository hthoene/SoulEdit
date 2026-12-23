//! The binary form: big-endian, lengths before content.

use std::io::{self, Read};
use std::sync::Arc;

use super::{Budget, Compound, Limits, Tag};

/// Why data is no NBT, or none we accept.
#[derive(Debug)]
pub enum NbtError {
    /// The source failed.
    Io(io::Error),
    /// The data ends in the middle of a value.
    Truncated,
    /// There is no type of value with this number.
    UnknownType(u8),
    /// The outermost value is not a compound.
    NoCompound,
    /// A length is negative, or a list without a type has entries.
    InvalidLength(i32),
    /// A text is not in the format's variant of UTF-8.
    InvalidText,
    /// Deeper than [`Limits::depth`].
    TooDeep,
    /// Larger than [`Limits::bytes`].
    TooLarge,
    /// A text of more than 65535 bytes or a list of more than `i32::MAX` entries cannot be
    /// written.
    TooLong,
}

/// A compound in its binary form, cheap to share, to compare and to store: what block entities and
/// entities carry through the engine. Equal content has equal bytes.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct EncodedCompound(Arc<[u8]>);

pub(super) mod kind {
    pub const END: u8 = 0;
    pub const BYTE: u8 = 1;
    pub const SHORT: u8 = 2;
    pub const INT: u8 = 3;
    pub const LONG: u8 = 4;
    pub const FLOAT: u8 = 5;
    pub const DOUBLE: u8 = 6;
    pub const BYTE_ARRAY: u8 = 7;
    pub const STRING: u8 = 8;
    pub const LIST: u8 = 9;
    pub const COMPOUND: u8 = 10;
    pub const INT_ARRAY: u8 = 11;
    pub const LONG_ARRAY: u8 = 12;
}

/// Reads a whole file or message: a compound with a name, which is mostly empty. Reads single
/// bytes, so a file needs a buffer around it.
pub fn read_named(source: impl Read, limits: Limits) -> Result<(String, Compound), NbtError> {
    let mut reader = Reader {
        source,
        budget: Budget::new(limits),
    };
    if reader.byte()? != kind::COMPOUND {
        return Err(NbtError::NoCompound);
    }
    Ok((reader.text()?, reader.compound()?))
}

/// Writes a whole file or message, the counterpart of [`read_named`].
pub fn write_named(name: &str, compound: &Compound, into: &mut Vec<u8>) -> Result<(), NbtError> {
    into.push(kind::COMPOUND);
    write_text(name, into)?;
    write_compound(compound, into)
}

impl EncodedCompound {
    /// The binary form of a compound.
    pub fn new(compound: &Compound) -> Result<Self, NbtError> {
        let mut bytes = Vec::new();
        write_compound(compound, &mut bytes)?;
        Ok(Self(bytes.into()))
    }

    /// The binary form of a compound without entries.
    pub fn empty() -> Self {
        Self([kind::END].into())
    }

    /// Whether there are no entries.
    pub fn is_empty(&self) -> bool {
        *self.0 == [kind::END]
    }

    /// Takes over stored bytes after checking them.
    pub fn from_bytes(bytes: &[u8], limits: Limits) -> Result<Self, NbtError> {
        // Writing it again also sorts the entries, on which equality relies.
        Self::new(&decode(bytes, limits)?)
    }

    /// The tree. The bytes were checked when this was made, so only the limits can fail.
    pub fn decode(&self, limits: Limits) -> Result<Compound, NbtError> {
        decode(&self.0, limits)
    }

    /// The entries as in a file, with the closing mark but without the type and name before them.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for EncodedCompound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EncodedCompound({} bytes)", self.0.len())
    }
}

fn decode(mut bytes: &[u8], limits: Limits) -> Result<Compound, NbtError> {
    Reader {
        source: &mut bytes,
        budget: Budget::new(limits),
    }
    .compound()
}

/// So many bytes can be reserved before they have arrived.
const SHORT: usize = 256;

pub(super) struct Reader<R> {
    pub source: R,
    pub budget: Budget,
}

impl<R: Read> Reader<R> {
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], NbtError> {
        let mut bytes = [0; N];
        self.source.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    pub fn byte(&mut self) -> Result<u8, NbtError> {
        Ok(self.array::<1>()?[0])
    }

    pub fn length(&mut self) -> Result<usize, NbtError> {
        let length = i32::from_be_bytes(self.array()?);
        usize::try_from(length).map_err(|_| NbtError::InvalidLength(length))
    }

    /// Reads `length` bytes and reserves only for what really arrives.
    fn bytes(&mut self, length: usize) -> Result<Vec<u8>, NbtError> {
        let mut bytes = Vec::with_capacity(length.min(SHORT));
        if length <= SHORT {
            // Most texts, and quicker than what follows.
            bytes.resize(length, 0);
            self.source.read_exact(&mut bytes)?;
            return Ok(bytes);
        }
        let mut part = self.source.by_ref().take(length as u64);
        if part.read_to_end(&mut bytes)? < length {
            return Err(NbtError::Truncated);
        }
        Ok(bytes)
    }

    /// Reads an array of numbers of `N` bytes.
    fn numbers<const N: usize, T>(&mut self, number: fn([u8; N]) -> T) -> Result<Vec<T>, NbtError> {
        let length = self.length()?;
        self.budget.take(length, N).ok_or(NbtError::TooLarge)?;
        let bytes = self.bytes(length.checked_mul(N).ok_or(NbtError::TooLarge)?)?;
        Ok(bytes
            .as_chunks::<N>()
            .0
            .iter()
            .map(|&b| number(b))
            .collect())
    }

    pub fn text(&mut self) -> Result<String, NbtError> {
        let length = usize::from(u16::from_be_bytes(self.array()?));
        self.budget.take(length, 1).ok_or(NbtError::TooLarge)?;
        let bytes = self.bytes(length)?;
        // The format differs from UTF-8 only in how it writes zero (as two bytes, the first of
        // which UTF-8 never has) and characters beyond 16 bits.
        String::from_utf8(bytes).or_else(|e| from_modified_utf8(e.as_bytes()))
    }

    pub fn compound(&mut self) -> Result<Compound, NbtError> {
        self.budget.enter().ok_or(NbtError::TooDeep)?;
        let mut entries = Vec::new();
        loop {
            let kind = self.byte()?;
            if kind == kind::END {
                break;
            }
            let entry = size_of::<(Box<str>, Tag)>();
            self.budget.take(1, entry).ok_or(NbtError::TooLarge)?;
            let name = self.text()?.into();
            entries.push((name, self.value(kind)?));
        }
        self.budget.depth += 1;
        Ok(Compound::from_entries(entries))
    }

    fn list(&mut self) -> Result<Vec<Tag>, NbtError> {
        self.budget.enter().ok_or(NbtError::TooDeep)?;
        let kind = self.byte()?;
        let length = self.length()?;
        if kind == kind::END && length > 0 {
            return Err(NbtError::InvalidLength(
                i32::try_from(length).unwrap_or(i32::MAX),
            ));
        }
        self.budget
            .take(length, size_of::<Tag>())
            .ok_or(NbtError::TooLarge)?;
        let mut values = Vec::new();
        for _ in 0..length {
            values.push(match self.value(kind)? {
                Tag::Compound(compound) => unwrap_mixed(compound),
                value => value,
            });
        }
        self.budget.depth += 1;
        Ok(values)
    }

    pub fn value(&mut self, kind: u8) -> Result<Tag, NbtError> {
        Ok(match kind {
            kind::BYTE => Tag::Byte(i8::from_be_bytes(self.array()?)),
            kind::SHORT => Tag::Short(i16::from_be_bytes(self.array()?)),
            kind::INT => Tag::Int(i32::from_be_bytes(self.array()?)),
            kind::LONG => Tag::Long(i64::from_be_bytes(self.array()?)),
            kind::FLOAT => Tag::Float(f32::from_be_bytes(self.array()?)),
            kind::DOUBLE => Tag::Double(f64::from_be_bytes(self.array()?)),
            kind::BYTE_ARRAY => Tag::ByteArray(self.numbers(i8::from_be_bytes)?),
            kind::STRING => Tag::String(self.text()?),
            kind::LIST => Tag::List(self.list()?),
            kind::COMPOUND => Tag::Compound(self.compound()?),
            kind::INT_ARRAY => Tag::IntArray(self.numbers(i32::from_be_bytes)?),
            kind::LONG_ARRAY => Tag::LongArray(self.numbers(i64::from_be_bytes)?),
            unknown => return Err(NbtError::UnknownType(unknown)),
        })
    }
}

/// In files a list has one type. The game stores a mixed one as compounds, in which a value that
/// is no compound stands alone under an empty name.
fn unwrap_mixed(mut compound: Compound) -> Tag {
    if is_wrapper(&compound)
        && let Some(value) = compound.remove("")
    {
        return value;
    }
    Tag::Compound(compound)
}

fn is_wrapper(compound: &Compound) -> bool {
    compound.iter().len() == 1 && compound.get("").is_some()
}

pub(super) const fn kind_of(tag: &Tag) -> u8 {
    match tag {
        Tag::Byte(_) => kind::BYTE,
        Tag::Short(_) => kind::SHORT,
        Tag::Int(_) => kind::INT,
        Tag::Long(_) => kind::LONG,
        Tag::Float(_) => kind::FLOAT,
        Tag::Double(_) => kind::DOUBLE,
        Tag::ByteArray(_) => kind::BYTE_ARRAY,
        Tag::String(_) => kind::STRING,
        Tag::List(_) => kind::LIST,
        Tag::Compound(_) => kind::COMPOUND,
        Tag::IntArray(_) => kind::INT_ARRAY,
        Tag::LongArray(_) => kind::LONG_ARRAY,
    }
}

pub(super) fn write_length(length: usize, into: &mut Vec<u8>) -> Result<(), NbtError> {
    let length = i32::try_from(length).map_err(|_| NbtError::TooLong)?;
    into.extend(length.to_be_bytes());
    Ok(())
}

pub(super) fn write_text(text: &str, into: &mut Vec<u8>) -> Result<(), NbtError> {
    let start = into.len();
    into.extend([0; 2]);
    for c in text.chars() {
        let mut buffer = [0; 4];
        if c == '\0' {
            into.extend([0xc0, 0x80]);
        } else if c.len_utf8() < 4 {
            into.extend(c.encode_utf8(&mut buffer).as_bytes());
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let [high, low] = unit.to_be_bytes();
                into.extend([
                    0xe0 | high >> 4,
                    0x80 | (high & 15) << 2 | low >> 6,
                    0x80 | low & 63,
                ]);
            }
        }
    }
    let length = u16::try_from(into.len() - start - 2).map_err(|_| NbtError::TooLong)?;
    into[start..start + 2].copy_from_slice(&length.to_be_bytes());
    Ok(())
}

fn write_compound(compound: &Compound, into: &mut Vec<u8>) -> Result<(), NbtError> {
    for (name, value) in compound.iter() {
        into.push(kind_of(value));
        write_text(name, into)?;
        write_value(value, into)?;
    }
    into.push(kind::END);
    Ok(())
}

fn write_list(values: &[Tag], into: &mut Vec<u8>) -> Result<(), NbtError> {
    let kind = values.first().map_or(kind::END, kind_of);
    let looks_wrapped = |v: &Tag| matches!(v, Tag::Compound(c) if is_wrapper(c));
    let mixed = values
        .iter()
        .any(|v| kind_of(v) != kind || looks_wrapped(v));
    into.push(if mixed { kind::COMPOUND } else { kind });
    write_length(values.len(), into)?;
    for value in values {
        if mixed && (kind_of(value) != kind::COMPOUND || looks_wrapped(value)) {
            into.push(kind_of(value));
            write_text("", into)?;
            write_value(value, into)?;
            into.push(kind::END);
        } else {
            write_value(value, into)?;
        }
    }
    Ok(())
}

pub(super) fn write_value(value: &Tag, into: &mut Vec<u8>) -> Result<(), NbtError> {
    match value {
        Tag::Byte(v) => into.extend(v.to_be_bytes()),
        Tag::Short(v) => into.extend(v.to_be_bytes()),
        Tag::Int(v) => into.extend(v.to_be_bytes()),
        Tag::Long(v) => into.extend(v.to_be_bytes()),
        Tag::Float(v) => into.extend(v.to_be_bytes()),
        Tag::Double(v) => into.extend(v.to_be_bytes()),
        Tag::String(v) => write_text(v, into)?,
        Tag::List(v) => write_list(v, into)?,
        Tag::Compound(v) => write_compound(v, into)?,
        Tag::ByteArray(v) => {
            write_length(v.len(), into)?;
            into.extend(v.iter().flat_map(|n| n.to_be_bytes()));
        }
        Tag::IntArray(v) => {
            write_length(v.len(), into)?;
            into.extend(v.iter().flat_map(|n| n.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            write_length(v.len(), into)?;
            into.extend(v.iter().flat_map(|n| n.to_be_bytes()));
        }
    }
    Ok(())
}

/// Text of 16-bit units with one to three bytes each. A unit that is half of a character is
/// replaced, since Rust's text cannot hold it.
fn from_modified_utf8(bytes: &[u8]) -> Result<String, NbtError> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut rest = bytes.iter().map(|&b| u16::from(b));
    while let Some(first) = rest.next() {
        let mut next = || match rest.next() {
            Some(b) if b & 0xc0 == 0x80 => Ok(b & 63),
            _ => Err(NbtError::InvalidText),
        };
        units.push(match first {
            0..=0x7f => first,
            0xc0..=0xdf => (first & 31) << 6 | next()?,
            0xe0..=0xef => (first & 15) << 12 | next()? << 6 | next()?,
            _ => return Err(NbtError::InvalidText),
        });
    }
    Ok(String::from_utf16_lossy(&units))
}

impl From<io::Error> for NbtError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Truncated
        } else {
            Self::Io(error)
        }
    }
}

impl std::fmt::Display for NbtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "reading failed: {error}"),
            Self::Truncated => f.write_str("the data ends too early"),
            Self::UnknownType(kind) => write!(f, "unknown type {kind}"),
            Self::NoCompound => f.write_str("the outermost value is not a compound"),
            Self::InvalidLength(length) => write!(f, "invalid length {length}"),
            Self::InvalidText => f.write_str("a text is damaged"),
            Self::TooDeep => f.write_str("nested too deep"),
            Self::TooLarge => f.write_str("larger than allowed"),
            Self::TooLong => f.write_str("a text or list is too long to be written"),
        }
    }
}

impl std::error::Error for NbtError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::parse;
    use crate::common::testing::Rng;

    const LIMITS: Limits = Limits::of_bytes(1 << 16);

    fn compound(snbt: &str) -> Compound {
        match parse(snbt, LIMITS) {
            Ok(Tag::Compound(compound)) => compound,
            other => panic!("{other:?}"),
        }
    }

    fn sample() -> Compound {
        let mut sample = compound(
            "{b:1b,s:-2s,i:3,l:4L,f:0.5f,d:-1e300d,ba:[B;1b,-1b],ia:[I;5],la:[L;6L],\
             list:[{x:1},{y:[[],[1s]]}],mixed:[1,a,{b:2},{'':3},[L;]],empty:{}}",
        );
        sample.insert("text", Tag::String("a\0ü€😀".into()));
        sample
    }

    #[test]
    fn everything_survives_writing_and_reading() {
        let mut bytes = Vec::new();
        write_named("root", &sample(), &mut bytes).unwrap();
        let (name, read) = read_named(&bytes[..], LIMITS).unwrap();
        assert_eq!((name.as_str(), read), ("root", sample()));
        let encoded = EncodedCompound::new(&sample()).unwrap();
        let again = EncodedCompound::from_bytes(encoded.as_bytes(), LIMITS).unwrap();
        assert_eq!(again, encoded);
    }

    #[test]
    fn a_small_compound_has_the_documented_bytes() {
        let mut bytes = Vec::new();
        write_named("", &compound("{n:[1s,2s],t:'\u{1f600}'}"), &mut bytes).unwrap();
        let list = [9, 0, 1, b'n', 2, 0, 0, 0, 2, 0, 1, 0, 2];
        let text = [8, 0, 1, b't', 0, 6, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80];
        assert_eq!(bytes, [&[10, 0, 0][..], &list, &text, &[0]].concat());
    }

    #[test]
    fn damaged_data_is_refused_or_read_but_never_panics() {
        let mut bytes = Vec::new();
        write_named("", &sample(), &mut bytes).unwrap();
        for end in 0..bytes.len() {
            let cut = read_named(&bytes[..end], LIMITS);
            assert!(matches!(cut, Err(NbtError::Truncated)), "{end}: {cut:?}");
        }
        for seed in 0..20_000 {
            let mut rng = Rng::new(seed);
            let mut damaged = bytes.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(u32::try_from(bytes.len()).unwrap()) as usize;
                damaged[at] = rng.next_u64().to_le_bytes()[0];
            }
            // Any answer is fine as long as there is one.
            let _ = read_named(&damaged[..], LIMITS);
        }
    }

    #[test]
    fn lengths_and_depth_are_checked_before_memory_is_reserved() {
        let huge_array = [7, 0, 0, 0x7f, 0xff, 0xff, 0xff];
        let huge_list = [9, 0, 0, 1, 0x7f, 0xff, 0xff, 0xff];
        let untyped = [9, 0, 0, 0, 0, 0, 0, 5];
        let negative = [7, 0, 0, 0xff, 0xff, 0xff, 0xff];
        let read = |value: &[u8]| read_named(&[&[10, 0, 0], value].concat()[..], LIMITS);
        assert!(matches!(read(&huge_array), Err(NbtError::TooLarge)));
        assert!(matches!(read(&huge_list), Err(NbtError::TooLarge)));
        assert!(matches!(read(&untyped), Err(NbtError::InvalidLength(5))));
        assert!(matches!(read(&negative), Err(NbtError::InvalidLength(-1))));
        let deep = [10, 0, 0].repeat(600);
        assert!(matches!(
            read_named(&deep[..], LIMITS),
            Err(NbtError::TooDeep)
        ));
    }
}
