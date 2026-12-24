//! `//image`: an image of blocks on the ground.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::engine::Memory;
use souledit_core::op::{self, Operation};
use souledit_core::picture::{Picture, PictureReading};
use soulkit::arguments;
use soulkit::command::kind::{Choice, Whole};
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Or, Required};
use soulkit::message::{Message, Tone};

use crate::brush::image::{ImageName, open, wrong};
use crate::edit::check_volume;
use crate::limits::Limit;
use crate::run::Then;
use crate::schematic::Running;
use crate::web::{Incoming, OrWeb, Origin};
use crate::{Command, Next, Outcome, SoulEdit, Task};

/// The most blocks along each side.
const EDGE: Whole<u32> = Whole(1, 1_000_000);

const TRUTH: Choice<bool> = Choice(&[(&["true"], true), (&["false"], false)]);

arguments! {
    struct Input for SoulEdit {
        image: Origin = Required(OrWeb(ImageName)),
        randomize: bool = Or(TRUTH, "true"),
        complexity: u8 = Or(Whole(0_u8, 100), "100"),
        size: Option<[u32; 2]> = Optional(Size),
    }
}

/// `width,height`.
#[derive(Clone, Copy, Debug)]
struct Size;

impl Kind<SoulEdit> for Size {
    type Value = [u32; 2];

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<[u32; 2], Fault> {
        let Some((width, height)) = text.split_once(',') else {
            return Err(Fault::all(text, self.explain()));
        };
        let number = |start: usize, part: &str| {
            let number = EDGE.parse(part, caller);
            number.map_err(|fault| Fault::new(start..start + part.len(), fault.what))
        };
        Ok([number(0, width)?, number(width.len() + 1, height)?])
    }

    /// A mistake in it is told as one, instead of taking the text for an argument before it.
    fn fits(&self, text: &str, _: &dyn Caller<SoulEdit>) -> bool {
        text.contains(',')
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("generation.image.size")
    }
}

/// The blocks of an image around its middle.
fn area(middle: BlockPos, size: [u32; 2]) -> BlockBox {
    // The kind of the size and the setting for images allow far less.
    let [width, depth] = size.map(|n| i32::try_from(n).unwrap_or(i32::MAX));
    let corner = middle.offset([-(width / 2), 0, -(depth / 2)]);
    BlockBox::new(corner, corner.offset([width - 1, 0, depth - 1]))
}

/// An image that is read to be laid.
struct Laying {
    running: Running,
    stage: Stage,
    size: Option<[u32; 2]>,
    /// The memory of all images that are read.
    memory: Arc<Memory>,
    /// The most blocks the image may cover.
    most_blocks: u64,
    /// Lays the image over so many blocks.
    then: Option<Then<(Picture, [u32; 2])>>,
    next: Option<Next>,
}

enum Stage {
    File(Incoming, u32),
    Pixels(Box<PictureReading>, [u32; 2]),
    Over,
}

impl Laying {
    /// Goes on for some milliseconds; `true` once the image is there.
    fn go_on(&mut self) -> Result<bool, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::File(from, most) => {
                let rows = open(from, most)?;
                let size = self.size.unwrap_or(rows.size());
                // Before any memory is taken for it.
                check_volume(size.into_iter().map(u64::from).product(), self.most_blocks)?;
                let reading = PictureReading::new(rows, size, &self.memory);
                let reading = reading.map_err(|error| wrong(&error, most))?;
                self.stage = Stage::Pixels(Box::new(reading), size);
            }
            Stage::Pixels(mut reading, size) => {
                if let Some(picture) = reading.step().map_err(|error| wrong(&error, 0))? {
                    self.next = self.then.take().map(|then| then((picture, size)));
                    return Ok(true);
                }
                self.stage = Stage::Pixels(reading, size);
            }
            Stage::Over => return Ok(true),
        }
        Ok(false)
    }
}

impl Task for Laying {
    fn waits(&self) -> bool {
        matches!(&self.stage, Stage::File(from, _) if from.is_away())
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        if let Stage::File(from, _) = &mut self.stage {
            from.wait(show);
        }
    }

    fn step(&mut self) -> Option<Vec<Message>> {
        match self.go_on() {
            Ok(false) => None,
            Ok(true) => Some(Vec::new()),
            Err(what) => Some(vec![what.tone(Tone::Error)]),
        }
    }

    fn next(&mut self) -> Option<Next> {
        self.next.take()
    }
}

pub const COMMAND: Command = Command::with(&["/image"], "souledit.generation.image", |given, call| {
        let input = Input::read(given)?;
        let world = call.world()?;
        let at = call.placement(&world)?;
        let (randomize, complexity) = (input.randomize, input.complexity);
        let most = call.settings.brush.max_image_size;
        let running = call.state.schematics.begin(call.sender)?;
        let from = Incoming::new(call, input.image, call.state.images(), &running)?;
        Ok(Outcome::now(Laying {
            running,
            stage: Stage::File(from, most),
            size: input.size,
            memory: Arc::clone(&call.state.pictures),
            most_blocks: call.limits().get(Limit::Volume),
            then: Some(call.later(move |call, (picture, size)| {
                let region = call.region_of(world, Arc::new(area(at, size)))?;
                let context = call.context()?;
                let random = randomize.then(|| context.random());
                let matching = context.matching(complexity);
                let has_table = context.colors.measured().is_some();
                let image = op::Image::new(picture, region.shape.bounds(), matching, random);
                let mut outcome = call.edit(region, Operation::Block(Box::new(image)))?;
                if let Outcome::Edit(edit) = &mut outcome
                    && !has_table
                {
                    edit.add_line(Message::new("generation.image.maps").tone(Tone::Quiet));
                }
                Ok(outcome)
            })),
            next: None,
        }))
    })
    .text("generation.image")
    .takes(Input::PARAMS);
