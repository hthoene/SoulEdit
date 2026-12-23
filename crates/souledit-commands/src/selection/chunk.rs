//! `//chunk`: selects whole chunks.

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{ExtendSelection, Selection, SelectionKind};

use super::change::with_volume;
use crate::common::args::{Optional, Switch, arguments};
use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::Kind;
use crate::common::message::Message;
use crate::common::suggest::Offers;
use crate::{Call, Command, Failure, SenderKind};

/// Blocks along x and z.
const WIDTH: i32 = 16;
/// Blocks along y that are selected at once.
const HEIGHT: i32 = 256;

arguments! {
    struct Input {
        coordinates: Option<Place> = Optional(ChunkPlace),
        selection: bool = Switch('s'),
        chunks: bool = Switch('c'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/chunk"],
    familiar: &[],
    permission: "souledit.selection.chunk",
    sender: SenderKind::Any,
    text: "selection.chunk",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let world = call.world()?;
        let touched = if input.selection {
            let area = call.session.with(|session| session.selections.shape(&world));
            area?.bounds()
        } else {
            let at = place(call, &input)?;
            BlockBox::new(at, at)
        };
        let far = || Failure::from(Message::new("common.selection.too-far"));
        let mut area = whole(&touched).ok_or_else(far)?;
        if call.settings.selection.chunk_full_height {
            let heights = call.host.heights(&world);
            let heights =
                heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(&*world))?;
            let (mut low, mut high) = (area.min(), area.max());
            (low.y, high.y) = (*heights.start(), *heights.end());
            area = BlockBox::new(low, high);
        }
        let selection = call.session.change(|session| {
            let selection = session.selections.of(&world);
            *selection = if selection.kind() == SelectionKind::Extend {
                Selection::Extend(ExtendSelection(Some(area)))
            } else {
                Selection::Cuboid(area.into())
            };
            selection.clone()
        });
        let (low, high) = (area.min(), area.max());
        let done = if touched.min().section().chunk() == touched.max().section().chunk() {
            Message::new("selection.chunk.one").arg(format!("{}, {}", low.x >> 4, low.z >> 4))
        } else {
            Message::new("selection.chunk.many").arg(format!(
                "{}, {} – {}, {}",
                low.x >> 4,
                low.z >> 4,
                high.x >> 4,
                high.z >> 4
            ))
        };
        let done = done.arg(low.y).arg(high.y);
        Ok(with_volume(vec![done], &selection))
    },
};

/// A block in the wanted chunk.
fn place(call: &Call<'_>, input: &Input) -> Result<BlockPos, Failure> {
    let here = call.host.position();
    let Some(place) = &input.coordinates else {
        return Ok(here.ok_or_else(|| Message::new("selection.needs-coordinates"))?);
    };
    let axis = |given: Coordinate, here: Option<i32>, size: i32| {
        let size = if input.chunks { size } else { 1 };
        let start = match (given.relative, here) {
            (true, Some(here)) => here.div_euclid(size),
            (true, None) => return Err(Message::new("common.needs-position")),
            (false, _) => 0,
        };
        let block = start
            .checked_add(given.number)
            .and_then(|at| at.checked_mul(size));
        block.ok_or_else(|| Message::new("common.selection.too-far"))
    };
    let y = match place.y {
        Some(y) => axis(y, here.map(|at| at.y), HEIGHT)?,
        None => here.map_or(0, |at| at.y),
    };
    Ok(BlockPos::new(
        axis(place.x, here.map(|at| at.x), WIDTH)?,
        y,
        axis(place.z, here.map(|at| at.z), WIDTH)?,
    ))
}

/// All chunks and sections a box touches; `None` beyond the range of numbers.
fn whole(area: &BlockBox) -> Option<BlockBox> {
    let low = |at: i32, size: i32| at.div_euclid(size).checked_mul(size);
    let high = |at: i32, size: i32| low(at, size)?.checked_add(size - 1);
    let (min, max) = (area.min(), area.max());
    Some(BlockBox::new(
        BlockPos::new(low(min.x, WIDTH)?, low(min.y, HEIGHT)?, low(min.z, WIDTH)?),
        BlockPos::new(high(max.x, WIDTH)?, high(max.y, HEIGHT)?, high(max.z, WIDTH)?),
    ))
}

/// One number, counted from the sender or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Coordinate {
    relative: bool,
    number: i32,
}

/// The coordinates of a chunk and perhaps of a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    x: Coordinate,
    y: Option<Coordinate>,
    z: Coordinate,
}

/// `x,z` or `x,y,z`; whether that means blocks or chunks is up to a flag.
#[derive(Clone, Copy, Debug)]
struct ChunkPlace;

impl Kind for ChunkPlace {
    type Value = Place;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<Place, Fault> {
        let number = |part: &str| {
            let digits = part.strip_prefix('~');
            let number = match digits {
                Some("") => 0,
                _ => digits.unwrap_or(part).parse().ok()?,
            };
            Some(Coordinate {
                relative: digits.is_some(),
                number,
            })
        };
        let parts: Option<Vec<_>> = text.split(',').take(4).map(number).collect();
        match parts.as_deref() {
            Some(&[x, z]) => Ok(Place { x, y: None, z }),
            Some(&[x, y, z]) => Ok(Place { x, y: Some(y), z }),
            _ => Err(Fault::all(text, Message::new("selection.chunk.not-place"))),
        }
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        offers.add("~,~");
    }

    fn explain(&self) -> Message {
        Message::new("selection.chunk.place")
    }
}
