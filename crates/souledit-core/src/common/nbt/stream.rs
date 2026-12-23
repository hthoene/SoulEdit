//! NBT piece by piece, for files that are too large to lie in memory as a tree.

use std::io::{self, Read, Write};

use super::binary::{Reader, kind, kind_of, write_length, write_text, write_value};
use super::{Budget, Compound, EncodedCompound, Limits, NbtError, Tag};

/// Containers inside this many others are only a `?` in [`Stream::path`].
const NAMED_DEPTH: usize = 4;
/// The most containers inside each other, as in the game.
const MOST_OPEN: usize = 512;

/// Reads a file from the front to the end. Holds one value at a time.
#[derive(Debug)]
pub struct Stream<R> {
    source: Counted<R>,
    name: String,
    /// The containers around the next value; the outermost compound is not among them.
    open: Vec<Open>,
    path: String,
    /// Bytes of the array begun last that nobody has read.
    unread: u64,
    is_quiet: bool,
    is_over: bool,
}

/// What comes next in a [`Stream`]. Values in lists have an empty name.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A compound begins.
    Compound(Box<str>),
    /// A list begins.
    List {
        /// Its name.
        name: Box<str>,
        /// The number of its values, as the file claims.
        length: u32,
    },
    /// An array: [`Stream::read`] gives its bytes. What is not read is left out.
    Numbers {
        /// Its name.
        name: Box<str>,
        /// Its numbers.
        numbers: Numbers,
    },
    /// Any other value.
    Value(Box<str>, Tag),
    /// The compound or list begun last ends.
    End,
}

/// The numbers of an array, as the file claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// Bytes per number: 1, 4 or 8.
    pub size: u8,
    /// How many there are.
    pub length: u32,
}

#[derive(Debug)]
struct Open {
    /// `None` in a compound; in a list the type of its values and how many are left.
    list: Option<(u8, u32)>,
    /// The length of the path outside of it.
    outside: usize,
}

/// Counts what is read and stops at a bound.
#[derive(Debug)]
struct Counted<R> {
    source: R,
    count: u64,
    most: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.source.read(into)?;
        self.count += count as u64;
        Ok(count)
    }
}

impl<R: Read> Stream<R> {
    /// Begins a file of at most `most` bytes. Reads single bytes, so the source needs a buffer
    /// around it.
    pub fn open(source: R, most: u64) -> Result<Self, NbtError> {
        let count = 0;
        let mut stream = Self {
            source: Counted {
                source,
                count,
                most,
            },
            name: String::new(),
            open: Vec::new(),
            path: String::new(),
            unread: 0,
            is_quiet: false,
            is_over: false,
        };
        let mut reader = stream.reader();
        if reader.byte()? != kind::COMPOUND {
            return Err(NbtError::NoCompound);
        }
        stream.name = reader.text()?;
        Ok(stream)
    }

    /// The name of the outermost compound.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The names of the containers around the next value, with `/` between them. The outermost
    /// compound is not named.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// How many bytes were read.
    pub const fn position(&self) -> u64 {
        self.source.count
    }

    /// While it is quiet, names are empty, texts too, and nothing is reserved: for parts of a file
    /// that nobody wants.
    pub const fn be_quiet(&mut self, is_quiet: bool) {
        self.is_quiet = is_quiet;
    }

    /// The next event; `None` when the outermost compound has ended.
    pub fn next_event(&mut self) -> Result<Option<Event>, NbtError> {
        self.skip(u64::MAX)?;
        if self.is_over {
            return Ok(None);
        }
        if self.source.count > self.source.most {
            return Err(NbtError::TooLarge);
        }
        let (kind, name) = match self.open.last_mut() {
            Some(Open {
                list: Some((_, 0)), ..
            }) => return Ok(Some(self.close())),
            Some(Open {
                list: Some((kind, left)),
                ..
            }) => {
                *left -= 1;
                (*kind, Box::default())
            }
            _ => {
                let kind = self.reader().byte()?;
                if kind == kind::END {
                    self.is_over = self.open.is_empty();
                    return Ok((!self.is_over).then(|| self.close()));
                }
                (kind, self.text()?.into_boxed_str())
            }
        };
        self.begin(kind, name).map(Some)
    }

    fn begin(&mut self, kind: u8, name: Box<str>) -> Result<Event, NbtError> {
        let size = match kind {
            kind::COMPOUND => {
                self.enter(&name, None)?;
                return Ok(Event::Compound(name));
            }
            kind::LIST => {
                let of = self.reader().byte()?;
                let length = self.length()?;
                if of == kind::END && length > 0 {
                    return Err(NbtError::InvalidLength(length.cast_signed()));
                }
                self.enter(&name, Some((of, length)))?;
                return Ok(Event::List { name, length });
            }
            kind::BYTE_ARRAY => 1,
            kind::INT_ARRAY => 4,
            kind::LONG_ARRAY => 8,
            kind::STRING => return Ok(Event::Value(name, Tag::String(self.text()?))),
            _ => return Ok(Event::Value(name, self.reader().value(kind)?)),
        };
        let length = self.length()?;
        self.unread = u64::from(length) * u64::from(size);
        let numbers = Numbers { size, length };
        Ok(Event::Numbers { name, numbers })
    }

    /// Reads bytes of the array that [`next_event`](Self::next_event) has begun: fills the buffer unless the
    /// array ends before.
    pub fn read(&mut self, into: &mut [u8]) -> Result<usize, NbtError> {
        let count = usize::try_from(self.unread).map_or(into.len(), |left| left.min(into.len()));
        self.source.read_exact(&mut into[..count])?;
        self.unread -= count as u64;
        Ok(count)
    }

    /// Leaves out bytes of the array that [`next_event`](Self::next_event) has begun, at most so many. `true`
    /// if none are left. [`next_event`](Self::next_event) does the same with all of them at once.
    pub fn skip(&mut self, most: u64) -> Result<bool, NbtError> {
        let count = self.unread.min(most);
        if self.source.count.saturating_add(self.unread) > self.source.most {
            return Err(NbtError::TooLarge);
        }
        let mut part = self.source.by_ref().take(count);
        if io::copy(&mut part, &mut io::sink())? < count {
            return Err(NbtError::Truncated);
        }
        self.unread -= count;
        Ok(self.unread == 0)
    }

    /// Gives back what it was read from.
    pub fn into_source(self) -> R {
        self.source.source
    }

    /// The compound that [`next_event`](Self::next_event) has begun, as a whole.
    pub fn compound(&mut self, limits: Limits) -> Result<Compound, NbtError> {
        self.close();
        let mut reader = Reader {
            source: &mut self.source,
            budget: Budget::new(limits),
        };
        reader.compound()
    }

    /// Reads what follows the outermost compound, so that the source can check the whole file.
    pub fn finish(&mut self) -> Result<(), NbtError> {
        let mut rest = self.source.by_ref().take(1);
        io::copy(&mut rest, &mut io::sink())?;
        Ok(())
    }

    fn enter(&mut self, name: &str, list: Option<(u8, u32)>) -> Result<(), NbtError> {
        if self.open.len() >= MOST_OPEN {
            return Err(NbtError::TooDeep);
        }
        let outside = self.path.len();
        if !self.open.is_empty() {
            self.path.push('/');
        }
        let is_named = self.open.len() < NAMED_DEPTH;
        self.path.push_str(if is_named { name } else { "?" });
        self.open.push(Open { list, outside });
        Ok(())
    }

    fn close(&mut self) -> Event {
        if let Some(closed) = self.open.pop() {
            self.path.truncate(closed.outside);
        }
        Event::End
    }

    fn text(&mut self) -> Result<String, NbtError> {
        if !self.is_quiet {
            return self.reader().text();
        }
        let length = u16::from_be_bytes(self.reader().array()?);
        let mut rest = usize::from(length);
        let mut bytes = [0; 64];
        while rest > 0 {
            let count = rest.min(bytes.len());
            self.source.read_exact(&mut bytes[..count])?;
            rest -= count;
        }
        Ok(String::new())
    }

    fn length(&mut self) -> Result<u32, NbtError> {
        let length = self.reader().length()?;
        u32::try_from(length).map_err(|_| NbtError::TooLarge)
    }

    /// For single values; the longest is a text of 64 KiB.
    const fn reader(&mut self) -> Reader<&mut Counted<R>> {
        Reader {
            source: &mut self.source,
            budget: Budget::new(Limits::of_bytes(1 << 17)),
        }
    }
}

/// Writes a file from the front to the end. The caller sees to it that what is begun ends and that
/// lists and arrays are as long as announced.
#[derive(Debug)]
pub struct StreamWriter<W> {
    into: W,
    /// What was put together and not handed on.
    buffer: Vec<u8>,
}

impl<W: Write> StreamWriter<W> {
    /// Begins a file with the outermost compound.
    pub fn open(into: W, name: &str) -> Result<Self, NbtError> {
        let mut writer = Self {
            into,
            buffer: Vec::new(),
        };
        writer.compound(name)?;
        Ok(writer)
    }

    fn head(&mut self, kind: u8, name: &str) -> Result<(), NbtError> {
        self.buffer.push(kind);
        write_text(name, &mut self.buffer)
    }

    /// Begins a compound in a compound. In a list of compounds nothing begins them.
    pub fn compound(&mut self, name: &str) -> Result<(), NbtError> {
        self.head(kind::COMPOUND, name)
    }

    /// Ends a compound.
    pub fn end(&mut self) -> Result<(), NbtError> {
        self.buffer.push(kind::END);
        self.hand_on()
    }

    /// Begins a list of so many compounds.
    pub fn compounds(&mut self, name: &str, length: usize) -> Result<(), NbtError> {
        self.head(kind::LIST, name)?;
        let of = if length == 0 {
            kind::END
        } else {
            kind::COMPOUND
        };
        self.buffer.push(of);
        write_length(length, &mut self.buffer)
    }

    /// Begins an array of so many bytes.
    pub fn bytes(&mut self, name: &str, length: usize) -> Result<(), NbtError> {
        self.head(kind::BYTE_ARRAY, name)?;
        write_length(length, &mut self.buffer)
    }

    /// A value of a compound.
    pub fn value(&mut self, name: &str, value: &Tag) -> Result<(), NbtError> {
        self.head(kind_of(value), name)?;
        write_value(value, &mut self.buffer)
    }

    /// A compound in a compound.
    pub fn encoded(&mut self, name: &str, value: &EncodedCompound) -> Result<(), NbtError> {
        self.head(kind::COMPOUND, name)?;
        self.raw(value.as_bytes())
    }

    /// The entries of a compound that has begun, and its end.
    pub fn rest(&mut self, entries: &Compound) -> Result<(), NbtError> {
        for (name, value) in entries.iter() {
            self.value(name, value)?;
        }
        self.end()
    }

    /// Bytes of an array.
    pub fn raw(&mut self, bytes: &[u8]) -> Result<(), NbtError> {
        self.buffer.extend_from_slice(bytes);
        self.hand_on()
    }

    /// Hands on the rest and answers what it was written to.
    pub fn finish(mut self) -> Result<W, NbtError> {
        self.into.write_all(&self.buffer)?;
        Ok(self.into)
    }

    fn hand_on(&mut self) -> Result<(), NbtError> {
        if self.buffer.len() >= 1 << 13 {
            self.into.write_all(&self.buffer)?;
            self.buffer.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{parse, read_named, write_named};
    use super::*;
    use crate::common::testing::Rng;

    const LIMITS: Limits = Limits::of_bytes(1 << 16);

    fn sample() -> Vec<u8> {
        let text = "{a:{b:{c:1,list:[1s,2s]}},n:[I;1,2,3],l:[{x:1},{x:2}],s:'text',e:[]}";
        let Ok(Tag::Compound(tree)) = parse(text, LIMITS) else {
            panic!()
        };
        let mut bytes = Vec::new();
        write_named("root", &tree, &mut bytes).unwrap();
        bytes
    }

    /// Everything a stream tells, with the path before each event.
    fn events(bytes: &[u8]) -> Result<Vec<String>, NbtError> {
        let mut stream = Stream::open(bytes, 1 << 16)?;
        let mut all = Vec::new();
        loop {
            let path = stream.path().to_owned();
            let Some(event) = stream.next_event()? else {
                stream.finish()?;
                return Ok(all);
            };
            all.push(match event {
                Event::Compound(name) => format!("{path} {{{name}"),
                Event::List { name, length } => format!("{path} [{name}*{length}"),
                Event::Numbers { name, numbers } => {
                    let mut first = [0; 4];
                    let read = stream.read(&mut first)?;
                    format!("{path} {name}*{} {:?}", numbers.length, &first[..read])
                }
                Event::Value(name, value) => format!("{path} {name}={value:?}"),
                Event::End => format!("{path} }}"),
            });
        }
    }

    #[test]
    fn a_file_is_told_from_the_front_to_the_end() {
        let told = events(&sample()).unwrap();
        let expected = [
            " {a",
            "a {b",
            "a/b c=Int(1)",
            "a/b [list*2",
            "a/b/list =Short(1)",
            "a/b/list =Short(2)",
            "a/b/list }",
            "a/b }",
            "a }",
            " [e*0",
            "e }",
            " [l*2",
            "l {",
            "l/ x=Int(1)",
            "l/ }",
            "l {",
            "l/ x=Int(2)",
            "l/ }",
            "l }",
            " n*3 [0, 0, 0, 1]",
            " s=String(\"text\")",
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn a_quiet_stream_leaves_out_texts_only() {
        let bytes = sample();
        let mut stream = Stream::open(&bytes[..], 1 << 16).unwrap();
        stream.be_quiet(true);
        let mut last = None;
        let mut count = 0;
        while let Some(event) = stream.next_event().unwrap() {
            last = Some(event);
            count += 1;
        }
        assert_eq!(count, events(&bytes).unwrap().len());
        let empty = Event::Value(Box::default(), Tag::String(String::new()));
        assert_eq!(last, Some(empty));
    }

    #[test]
    fn a_compound_can_be_taken_as_a_whole() {
        let bytes = sample();
        let mut stream = Stream::open(&bytes[..], 1 << 16).unwrap();
        assert_eq!(stream.name(), "root");
        assert_eq!(
            stream.next_event().unwrap(),
            Some(Event::Compound("a".into()))
        );
        let whole = stream.compound(LIMITS).unwrap();
        assert!(matches!(whole.get("b"), Some(Tag::Compound(_))));
        assert_eq!(stream.path(), "");
        assert!(matches!(
            stream.next_event().unwrap(),
            Some(Event::List { .. })
        ));
    }

    #[test]
    fn what_is_written_piece_by_piece_is_a_file() {
        let mut writer = StreamWriter::open(Vec::new(), "").unwrap();
        writer.compound("a").unwrap();
        writer.value("n", &Tag::Int(5)).unwrap();
        writer.end().unwrap();
        writer.bytes("b", 2).unwrap();
        writer.raw(&[1, 255]).unwrap();
        writer.compounds("l", 1).unwrap();
        writer.value("x", &Tag::Byte(1)).unwrap();
        writer.rest(&Compound::new()).unwrap();
        writer.compounds("none", 0).unwrap();
        writer.end().unwrap();
        let (_, read) = read_named(&writer.finish().unwrap()[..], LIMITS).unwrap();
        let expected = parse("{a:{n:5},b:[B;1b,-1b],l:[{x:1b}],none:[]}", LIMITS).unwrap();
        assert_eq!(Tag::Compound(read), expected);
    }

    #[test]
    fn damaged_files_end_with_an_error_and_never_panic() {
        let bytes = sample();
        for end in 0..bytes.len() {
            let cut = events(&bytes[..end]);
            assert!(matches!(cut, Err(NbtError::Truncated)), "{end}: {cut:?}");
        }
        for seed in 0..20_000 {
            let mut rng = Rng::new(seed);
            let mut damaged = bytes.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(u32::try_from(bytes.len()).unwrap()) as usize;
                damaged[at] = rng.next_u64().to_le_bytes()[0];
            }
            let _ = events(&damaged);
        }
        let deep = [10, 0, 0].repeat(600);
        assert!(matches!(events(&deep), Err(NbtError::TooDeep)));
        let long = [&[10, 0, 0, 7, 0, 0, 0x7f, 0xff, 0xff, 0xff][..], &[0; 99]].concat();
        assert!(matches!(events(&long), Err(NbtError::TooLarge)));
    }
}
