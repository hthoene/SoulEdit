//! What agents send and get.

use std::collections::BTreeMap;

use soulkit_api::sdk::BlockPos;
use soulkit_api::tools::WorldName;
use soulkit_api::{record, words};

words! {
    /// The form of a step, within the box between `from` and `to`.
    pub enum Form {
        /// The whole box.
        Box = "box",
        /// The largest ellipsoid in it.
        Sphere = "sphere",
        /// The largest upright cylinder in it.
        Cylinder = "cylinder",
        /// Round below, a point on top.
        Cone = "cone",
        /// Fills the box below and gets narrower to a point or ridge on top, such as a hipped roof.
        Pyramid = "pyramid",
    }
}

words! {
    /// How much of a form.
    pub enum Part {
        /// All of it.
        All = "all",
        /// Its outermost blocks on all sides.
        Shell = "shell",
        /// Its outermost blocks without floor and ceiling.
        Walls = "walls",
    }
}

words! {
    /// An axis.
    pub enum Along {
        /// West to east.
        X = "x",
        /// Up.
        Y = "y",
        /// North to south.
        Z = "z",
    }
}

record! {
    /// One step: a shape with a pattern, a drawing with a legend, or a clipboard.
    pub struct Step {
        /// A shape between `from` and `to` that is filled with `pattern`.
        shape: Option<Form>,
        /// One corner of the shape.
        from: Option<BlockPos>,
        /// The opposite corner. Both belong to it.
        to: Option<BlockPos>,
        /// How much of the shape.
        part: Part = Part::All,
        /// The blocks for the shape, for example `oak_planks`, `70%stone,30%andesite`,
        /// `oak_stairs[facing=north,half=bottom]` or `air`.
        pattern: Option<String>,
        /// The biome the blocks of the shape get, for example `desert`. With or without a pattern.
        biome: Option<String>,
        /// A drawing: layers from the lowest to the highest, each a list of rows from north to south,
        /// each letter a block from west to east. A blank changes nothing.
        layers: Option<Vec<Vec<String>>>,
        /// What each letter of the drawing is: a pattern.
        legend: BTreeMap<String, String> = BTreeMap::new(),
        /// How many times the drawing is put on top of itself.
        repeat: u32 = 1,
        /// The clipboard to paste, by its name.
        clipboard: Option<String>,
        /// Where a drawing begins, its lowest block in the north-west; or where the origin of a clipboard
        /// comes to lie.
        at: Option<BlockPos>,
        /// By how many degrees the clipboard is turned clockwise, seen from above.
        turn: i32 = 0,
        /// The axis along which the clipboard is mirrored, before it is turned.
        flip: Option<Along>,
        /// Whether air of the clipboard is pasted.
        air: bool = true,
        /// Whether the entities of the clipboard are pasted too, such as animals, armour stands and pictures.
        entities: bool = false,
        /// Whether its biomes are.
        biomes: bool = false,
        /// Only where these blocks are, as a mask: `air`, `!air`, `stone,dirt`, `#logs`. With a
        /// clipboard: only these of its blocks.
        replace: Option<String>,
    }
}

record! {
    /// What to build.
    pub struct Build {
        /// The world.
        world: WorldName,
        /// A few words for the list of builds, such as `small house at the pond`.
        name: String,
        /// The steps in their order. Later ones replace what earlier ones have put.
        steps: Vec<Step>,
        /// Also change what belongs to somebody else. A person is asked first. Normally such blocks are
        /// left out.
        include_owned: bool = false,
    }
}

record! {
    /// A place that belongs to somebody or is protected.
    pub struct Place {
        /// `region` or `plot`.
        kind: String,
        /// Its name.
        name: String,
        /// Whose it is. Empty: that of the server.
        owners: Vec<String>,
        /// Whether builds leave it out.
        left_out: bool,
        /// Its lowest corner.
        from: BlockPos,
        /// Its highest corner.
        to: BlockPos,
    }
}

record! {
    /// Blocks that were left out because they belong to somebody.
    pub struct Left {
        /// `region` or `plot`.
        kind: String,
        /// Its name.
        name: String,
        /// Whose it is.
        owners: Vec<String>,
        /// How many blocks.
        blocks: u64,
    }
}

record! {
    /// What a build, an undo or a redo has done, or would do.
    pub struct Built {
        /// The id of the build, for `undo` and `redo`. Missing for a preview.
        build: Option<String>,
        /// What it is called.
        name: Option<String>,
        /// Blocks changed.
        changed: u64,
        /// Entities added or removed.
        entities: u64 = 0,
        /// Blocks left out.
        left_out: u64 = 0,
        /// Whose they are.
        owned: Vec<Left>,
        /// What else there is to know.
        text: Option<String>,
    }
}

record! {
    /// Where to look.
    pub struct Look {
        /// The world.
        world: WorldName,
        /// One corner.
        from: BlockPos,
        /// The opposite corner.
        to: BlockPos,
        /// Count only these blocks, as a mask: `!air`, `#logs`.
        mask: Option<String>,
    }
}

record! {
    /// How often there is a block.
    pub struct Count {
        /// The block.
        block: String,
        /// How many.
        count: u64,
    }
}

record! {
    /// What is there.
    pub struct Seen {
        /// The blocks, the most frequent first, at most 40 kinds.
        blocks: Vec<Count>,
        /// How many kinds more there are.
        more: u64 = 0,
        /// Regions and plots there, at most 40.
        places: Vec<Place>,
        /// What else there is to know.
        text: Option<String>,
    }
}

record! {
    /// What to copy.
    pub struct Copy {
        /// The world.
        world: WorldName,
        /// One corner.
        from: BlockPos,
        /// The opposite corner.
        to: BlockPos,
        /// The name of the clipboard, a new one or one that is replaced.
        clipboard: String,
        /// The block that lies at `at` when it is pasted. Missing: the lowest corner in the north-west.
        origin: Option<BlockPos>,
        /// Only these blocks, as a mask; the others become air.
        mask: Option<String>,
        /// Whether entities are copied too.
        entities: bool = false,
        /// Whether biomes are.
        biomes: bool = false,
    }
}

record! {
    /// A schematic and a clipboard.
    pub struct Load {
        /// The schematic, as `schematics` lists it.
        schematic: String,
        /// The name of the clipboard, a new one or one that is replaced.
        clipboard: String,
    }
}

record! {
    /// A clipboard and a schematic.
    pub struct Save {
        /// The name of the clipboard.
        clipboard: String,
        /// The name of the schematic, also with folders: `houses/small`.
        schematic: String,
        /// Replace the schematic if it is there. A person is asked first.
        overwrite: bool = false,
    }
}

record! {
    /// A clipboard, once it is filled or saved.
    pub struct Held {
        /// Its name.
        clipboard: Option<String>,
        /// Its blocks along x, y and z.
        size: Option<BlockPos>,
        /// Where its lowest corner lies, counted from `at`.
        lowest: Option<BlockPos>,
        /// Its blocks without air.
        blocks: Option<u64>,
        /// Its entities.
        entities: Option<u64>,
        /// The schematic.
        schematic: Option<String>,
        /// What else there is to know.
        text: Option<String>,
    }
}

record! {
    /// Which schematics.
    pub struct Named {
        /// A part of the name. Missing: all.
        name: Option<String>,
    }
}

record! {
    /// Schematics.
    pub struct Schematics {
        /// Their names, at most 200.
        schematics: Vec<String>,
        /// Whether there are more.
        more: bool = false,
    }
}

record! {
    /// Which build.
    pub struct Which {
        /// The world.
        world: WorldName,
        /// The id of the build, as `builds` lists it. Missing: the latest one whose turn it is.
        build: Option<String>,
        /// Also change what belongs to somebody else. A person is asked first.
        include_owned: bool = false,
    }
}

record! {
    /// Which builds.
    pub struct There {
        /// The world.
        world: WorldName,
    }
}

record! {
    /// A build.
    pub struct Known {
        /// Its id.
        build: String,
        /// What it is called.
        name: String,
        /// Blocks it has changed.
        changed: u64,
        /// The lowest corner of what it is about.
        from: BlockPos,
        /// The highest corner.
        to: BlockPos,
        /// How many minutes ago it was.
        minutes_ago: u64,
        /// Whether it is taken back.
        undone: bool = false,
        /// Whether it was stopped before its end.
        stopped: bool = false,
    }
}

record! {
    /// Builds.
    pub struct Builds {
        /// The latest first, at most 30.
        builds: Vec<Known>,
    }
}
