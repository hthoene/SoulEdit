"""Schematics of older versions of the game and of other programs, for the scenarios. All are made here."""

import gzip
import struct
import zlib


class Byte(int):
    """A number of 8 bits."""


class Short(int):
    """A number of 16 bits."""


class Ints(list):
    """An array of numbers of 32 bits, no list."""


class Longs(list):
    """An array of numbers of 64 bits without a sign."""


class Long(int):
    """A number of 64 bits."""


# The number of each type in NBT and how it is written.
NUMBERS = {Byte: (1, ">b"), Short: (2, ">h"), int: (3, ">i"), Long: (4, ">q"), float: (6, ">d")}


def text(value):
    data = value.encode()
    return struct.pack(">H", len(data)) + data


def tag(value):
    """The type of a value and its bytes. What it has given may be part of another value."""
    kind = type(value)
    if kind is tuple:
        return value
    if kind in NUMBERS:
        number, form = NUMBERS[kind]
        return number, struct.pack(form, value)
    if kind is bytes:
        return 7, struct.pack(">i", len(value)) + value
    if kind is str:
        return 8, text(value)
    if kind is Ints:
        return 11, struct.pack(f">i{len(value)}i", len(value), *value)
    if kind is Longs:
        return 12, struct.pack(f">i{len(value)}Q", len(value), *value)
    if kind is list:
        entries = [tag(entry) for entry in value]
        head = struct.pack(">bi", entries[0][0] if entries else 0, len(entries))
        return 9, head + b"".join(data for _, data in entries)
    fields = ((name, *tag(field)) for name, field in value.items())
    return 10, b"".join(bytes([number]) + text(name) + data for name, number, data in fields) + b"\0"


def write(path, root, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(gzip.compress(b"\x0a" + text(root) + tag(value)[1], 1))


def sponge(version, size, corner, palette, blocks, **more):
    """A file of the Sponge format 1 or 2; `blocks` are numbers of the palette, all below 128."""
    names = ("Width", "Height", "Length")
    return {
        "Version": version,
        **{name: Short(length) for name, length in zip(names, size)},
        "Offset": Ints(corner),
        "PaletteMax": len(palette),
        "Palette": {name: number for number, name in enumerate(palette)},
        "BlockData": bytes(blocks),
        **more,
    }


SIGN = {f"Text{line}": f'{{"text":"Line {line}"}}' for line in range(1, 5)}


def of_1_16(path, corner):
    """Version 2 of Minecraft 1.16.5: 4 x 4 x 4 blocks with a chest, a sign, a pig and a biome."""
    palette = [
        "minecraft:air",
        "minecraft:grass_path",
        "minecraft:chest[facing=east,type=single,waterlogged=false]",
        "minecraft:oak_sign[rotation=4,waterlogged=false]",
        "mod:lamp",
    ]
    sword = {
        "Slot": Byte(3),
        "id": "minecraft:diamond_sword",
        "Count": Byte(1),
        "tag": {"Damage": 7, "display": {"Name": '{"text":"Old sword"}'}},
    }
    pig = {
        "Pos": [2.5, 0.0, 2.5],
        "Id": "minecraft:pig",
        "UUID": Ints([1, 2, 3, 4]),
        "CustomName": '{"text":"Olaf"}',
        "NoAI": Byte(1),
        "NoGravity": Byte(1),
    }
    chest = {"Pos": Ints([1, 0, 0]), "Id": "minecraft:chest", "Items": [sword]}
    sign = {"Pos": Ints([2, 0, 0]), "Id": "minecraft:sign", **SIGN}
    file = sponge(
        2,
        (4, 4, 4),
        corner,
        palette,
        [1, 2, 3, 4] + [0] * 60,
        DataVersion=2586,
        BlockEntities=[chest, sign],
        Entities=[pig],
        BiomePaletteMax=1,
        BiomePalette={"minecraft:mountains": 0},
        BiomeData=bytes(16),
    )
    write(path, "Schematic", file)


def of_1_13(path, corner):
    """Version 1, which does not tell the version of the game: a slab and a sign of 1.13.2."""
    palette = ["minecraft:stone_slab[type=bottom,waterlogged=false]", "minecraft:sign[rotation=4,waterlogged=false]"]
    sign = {"Pos": Ints([1, 0, 0]), "Id": "minecraft:sign", **SIGN}
    write(path, "Schematic", sponge(1, (2, 1, 1), corner, palette, [0, 1], TileEntities=[sign]))


def structure_of_1_13(path):
    """A file of a structure block of 1.13: a slab, a trapped chest and an armour stand."""
    stack = {"Slot": Byte(0), "id": "minecraft:stone_slab", "Count": Byte(5)}
    stand = {
        "id": "minecraft:armor_stand",
        "UUIDMost": Long(1),
        "UUIDLeast": Long(2),
        "CustomName": '{"text":"Bert"}',
        "NoGravity": Byte(1),
    }
    file = {
        "DataVersion": 1519,
        "size": [2, 1, 1],
        "palette": [
            {"Name": "minecraft:stone_slab", "Properties": {"type": "bottom", "waterlogged": "false"}},
            {"Name": "minecraft:trapped_chest", "Properties": {"facing": "north", "type": "single"}},
        ],
        "blocks": [
            {"pos": [0, 0, 0], "state": 0},
            # The two kinds of chests had the same type up to 1.13.
            {"pos": [1, 0, 0], "state": 1, "nbt": {"id": "minecraft:chest", "Items": [stack]}},
        ],
        "entities": [{"pos": [0.5, 0.5, 0.5], "blockPos": [0, 0, 0], "nbt": stand}],
    }
    write(path, "", file)


def of_1_12(path, corner):
    """A .schematic of 1.12.2, whose blocks are numbers. Every block at x 15 of the corner's chunk has
    its other half or its trunk in the next one: 32 x 2 x 3 blocks."""
    size = (32, 2, 3)
    kinds, data = bytearray(32 * 2 * 3), bytearray(32 * 2 * 3)

    def put(x, y, z, kind, value=0):
        at = (y * 3 + z) * 32 + x
        kinds[at], data[at] = kind, value

    put(0, 0, 0, 35, 14)
    put(1, 0, 0, 26, 0)
    put(2, 0, 0, 176, 4)
    put(3, 0, 0, 63, 4)
    put(4, 0, 0, 64, 0)
    put(4, 1, 0, 64, 9)
    put(5, 0, 0, 253)
    put(6, 0, 0, 85)
    put(7, 0, 0, 85)
    put(15, 0, 0, 54, 3)
    put(16, 0, 0, 54, 3)
    put(16, 0, 2, 17, 0)
    put(15, 0, 2, 18, 0)
    wool = {"Slot": Byte(3), "id": "minecraft:wool", "Damage": Short(14), "Count": Byte(5)}
    entities = [
        {"id": "minecraft:bed", "x": 1, "y": 0, "z": 0, "color": 11},
        {"id": "minecraft:banner", "x": 2, "y": 0, "z": 0, "Base": 1},
        {"id": "minecraft:sign", "x": 3, "y": 0, "z": 0, **SIGN},
        {"id": "minecraft:chest", "x": 15, "y": 0, "z": 0, "Items": [wool]},
    ]
    stand = {
        "id": "minecraft:armor_stand",
        "Pos": [10.5, 0.0, 1.5],
        "UUIDMost": Long(3),
        "UUIDLeast": Long(4),
        "CustomName": "Kurt",
        "NoGravity": Byte(1),
    }
    file = {
        **{name: Short(length) for name, length in zip(("Width", "Height", "Length"), size)},
        "Materials": "Alpha",
        "Blocks": bytes(kinds),
        "Data": bytes(data),
        "TileEntities": entities,
        "Entities": [stand],
        **{f"WEOrigin{axis}": at for axis, at in zip("XYZ", corner)},
        **{f"WEOffset{axis}": 0 for axis in "XYZ"},
    }
    write(path, "Schematic", file)


# The number each version gave its data; before 1.9 there was none.
DATA_VERSIONS = {"1.12": 1343, "1.11": 922, "1.9": 184, "1.8": None, "1.7": None, "1.6": None, "1.2": None}


def region_with_numbers(path, corner, version):
    """A region file of a version from 1.2 to 1.12 with the two chunks from `corner` on, along x. What
    stands at x 15 of the first one has its other half or its trunk in the next one."""
    x0, y0, z0 = corner
    number = int(version[2:])
    is_named = number < 11

    def kind(name, new):
        return name if is_named else f"minecraft:{new}"

    # Up to 1.7 items were numbers.
    wool = {"Slot": Byte(3), "id": "minecraft:wool" if number > 7 else Short(35), "Damage": Short(14), "Count": Byte(5)}
    pig = {
        "id": kind("Pig", "pig"),
        "Pos": [x0 + 5.5, y0 + 10.0, z0 + 5.5],
        "Motion": [0.0, 0.0, 0.0],
        "UUIDMost": Long(5),
        "UUIDLeast": Long(6),
        "CustomName": "Paula",
        "NoAI": Byte(1),
        "NoGravity": Byte(1),
        "Invulnerable": Byte(1),
        **({} if number > 8 else {"HealF": 10.0, "Equipment": [{}] * 5}),
    }
    crystal = {
        "id": kind("EnderCrystal", "ender_crystal"),
        "Pos": [x0 + 8.5, y0 + 5.0, z0 + 8.5],
        "Motion": [0.0, 0.0, 0.0],
        **({"UUIDMost": Long(7), "UUIDLeast": Long(8)} if number > 2 else {}),
    }
    first = [(0, 0, 35, 14), (1, 0, 26, 0), (2, 0, 63, 4), (3, 0, 253, 0), (4, 0, 85, 0), (5, 0, 85, 0)]
    # The hinge of the door is on the right.
    first += [(6, 0, 64, 0), (6, 0, 64, 9, 1), (15, 0, 54, 3), (15, 2, 18, 0)]
    # Up to 1.6 the data value says what a pot holds: nothing, a poppy, a fern.
    first += [(x, 0, 140, value if number < 7 else 0) for x, value in ((7, 0), (8, 1), (9, 11))]
    lines = SIGN if number > 7 else {"Text1": "1999", "Text2": '"Line" 2', "Text3": "Line 3", "Text4": ""}
    data = [
        {"id": kind("Sign", "sign"), "x": 2, **lines},
        {"id": kind("Chest", "chest"), "x": 15, "Items": [wool]},
    ]
    if number > 11:
        data.append({"id": "minecraft:bed", "x": 1, "color": 11})
    if number > 6:
        items = ((0, ""), (38, "minecraft:red_flower"), (31, "minecraft:tallgrass"))
        for x, (item, name), value in zip((7, 8, 9), items, (0, 0, 2)):
            held = name if number > 7 else item
            data.append({"id": kind("FlowerPot", "flower_pot"), "x": x, "Item": held, "Data": value})
    data = [{**entry, "x": x0 + entry["x"], "y": y0, "z": z0} for entry in data]
    chunks = [(0, first, data, [pig, crystal]), (1, [(0, 0, 54, 3), (0, 2, 17, 0)], [], [])]
    table, body = bytearray(8192), b""
    for east, blocks, block_data, entities in chunks:
        kinds, values = bytearray(4096), bytearray(2048)
        for x, z, block, value, *up in blocks:
            at = ((y0 & 15) + sum(up)) * 256 + z * 16 + x
            kinds[at] = block
            values[at // 2] |= value << at % 2 * 4
        level = {
            "xPos": (x0 >> 4) + east,
            "zPos": z0 >> 4,
            "TerrainPopulated": Byte(1),
            "LightPopulated": Byte(1),
            # Of the desert.
            "Biomes": bytes([2] * 256),
            "Sections": [{"Y": Byte(y0 >> 4), "Blocks": bytes(kinds), "Data": bytes(values)}],
            "TileEntities": block_data,
            "Entities": entities,
        }
        if number == 2:
            # As 1.2 has made it of an older world: the upper half of a door says nothing.
            level["convertedFromAlphaFormat"] = Byte(1)
        root = {"Level": level}
        if DATA_VERSIONS[version]:
            root["DataVersion"] = DATA_VERSIONS[version]
        packed = zlib.compress(b"\x0a" + text("") + tag(root)[1])
        packed = struct.pack(">IB", len(packed) + 1, 2) + packed
        packed += bytes(-len(packed) % 4096)
        slot = 4 * ((z0 >> 4) % 32 * 32 + ((x0 >> 4) + east) % 32)
        table[slot : slot + 4] = struct.pack(">I", (2 + len(body) // 4096) << 8 | len(packed) // 4096)
        body += packed
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(bytes(table) + body)


def before_1_12(path, corner, version):
    """A .schematic as 1.9, 1.10 or 1.11 would have written it, 6 x 2 x 2 blocks: a chest, a sign, a
    spawner, a frame with a clock on wool, an armour stand with a helmet and a
    donkey with a chest. The data of two more
    chests is broken or from before 1.9, and the type of one more entity is unknown."""
    is_named = version != "1.11"

    def kind(name, new):
        return name if is_named else f"minecraft:{new}"

    size = (6, 2, 2)
    kinds, data = bytearray(6 * 2 * 2), bytearray(6 * 2 * 2)
    # A frame hangs on the south side of the last one.
    for x, (number, value) in enumerate([(54, 3), (63, 4), (52, 0), (54, 2), (54, 3), (35, 14)]):
        kinds[x], data[x] = number, value

    def stack(slot, name, count=1, damage=0, **tag):
        more = {"tag": tag} if tag else {}
        return {"Slot": Byte(slot), "id": f"minecraft:{name}", "Count": Byte(count), "Damage": Short(damage), **more}

    items = [
        stack(0, "wool", 5, 14),
        stack(1, "diamond_sword", 1, 7, ench=[{"id": Short(16), "lvl": Short(5)}]),
        stack(2, "potion", Potion="minecraft:swiftness"),
        stack(3, "spawn_egg", EntityTag={"id": kind("PigZombie", "zombie_pigman")}),
    ]
    old = [{"Slot": Byte(0), "id": Short(1), "Count": Byte(1), "Damage": Short(0)}]
    blocks = [
        {"id": kind("Chest", "chest"), "x": 0, "Items": items},
        {"id": kind("Sign", "sign"), "x": 1, **SIGN},
        {"id": kind("MobSpawner", "mob_spawner"), "x": 2, "Delay": Short(20), "SpawnData": {"id": kind("Skeleton", "skeleton")}},
        # No type at all.
        {"x": 3, "Items": items},
        {"id": "Chest", "x": 4, "Items": old},
    ]

    def entity(number, name, pos, **more):
        ids = {"UUIDMost": Long(9), "UUIDLeast": Long(number)}
        return {"id": name, "Pos": pos, "Rotation": [0.0, 0.0], **ids, **more}

    x, y, z = corner
    still = {"NoGravity": Byte(1), "Invulnerable": Byte(1)}
    # Up to 1.10 all horses had one type.
    donkey = {"id": "EntityHorse", "Type": 1} if is_named else {"id": "minecraft:donkey"}
    entities = [
        entity(
            1,
            kind("ItemFrame", "item_frame"),
            [5.5, 0.5, 1.03125],
            **{f"Tile{axis}": at for axis, at in zip("XYZ", (x + 5, y, z + 1))},
            Facing=Byte(0),
            Item=stack(0, "clock"),
            ItemRotation=Byte(2),
        ),
        entity(
            2,
            kind("ArmorStand", "armor_stand"),
            [1.5, 1.0, 1.5],
            CustomName=f"Stand {version}",
            ArmorItems=[{}, {}, {}, stack(0, "golden_helmet")],
            **still,
        ),
        entity(
            3,
            donkey.pop("id"),
            [3.5, 1.0, 1.5],
            CustomName=f"Donkey {version}",
            NoAI=Byte(1),
            ChestedHorse=Byte(1),
            Items=[stack(2, "wool", 5, 14)],
            **donkey,
            **still,
        ),
        entity(4, "IronChest.Golem", [4.5, 1.0, 1.5]),
    ]
    file = {
        **{name: Short(length) for name, length in zip(("Width", "Height", "Length"), size)},
        "Materials": "Alpha",
        "Blocks": bytes(kinds),
        "Data": bytes(data),
        "TileEntities": [{"y": 0, "z": 0, **block} for block in blocks],
        "Entities": entities,
        **{f"WEOrigin{axis}": at for axis, at in zip("XYZ", corner)},
        **{f"WEOffset{axis}": 0 for axis in "XYZ"},
    }
    write(path, "Schematic", file)


def full_of_pots(path):
    """A .schematic with 16 x 256 x 16 flower pots, whose data is larger than what the server takes
    for a chunk."""
    count = 16 * 256 * 16
    # The longest name that is passed on.
    item = "minecraft:" + "x" * 90
    pots = [
        {"id": "minecraft:flower_pot", "x": n % 16, "y": n // 256, "z": n // 16 % 16, "Item": item, "Data": 0}
        for n in range(count)
    ]
    size = {"Width": Short(16), "Height": Short(256), "Length": Short(16)}
    kinds = {"Blocks": bytes([140]) * count, "Data": bytes(count)}
    write(path, "Schematic", {**size, "Materials": "Alpha", **kinds, "TileEntities": pots, "Entities": []})


def region(position, size, palette, blocks, **more):
    """A region of a file of Litematica; `blocks` are numbers of the palette."""
    bits = max(2, (len(palette) - 1).bit_length())
    # One large number, cut into longs, the lowest one first.
    whole = sum(number << at * bits for at, number in enumerate(blocks))
    longs = [whole >> at & (1 << 64) - 1 for at in range(0, len(blocks) * bits, 64)]
    return {
        "Position": dict(zip("xyz", position)),
        "Size": dict(zip("xyz", size)),
        "BlockStatePalette": [{"Name": f"minecraft:{name}"} for name in palette],
        "BlockStates": Longs(longs),
        **more,
    }


def litematic(path):
    """Two regions of 1.16.5: 3 blocks in a row, named from the last one, and 5 x 5 blocks above."""
    stack = {"Slot": Byte(3), "id": "minecraft:diamond_sword", "Count": Byte(1), "tag": {"Damage": 7}}
    chest = {"id": "minecraft:chest", "x": 0, "y": 0, "z": 0, "Items": [stack]}
    pig = {
        "id": "minecraft:pig",
        "Pos": [-0.5, 0.0, 0.5],
        "UUID": Ints([1, 2, 3, 5]),
        "CustomName": '{"text":"Hugo"}',
        "NoAI": Byte(1),
        "NoGravity": Byte(1),
    }
    row = region(
        (2, 0, 0), (-3, 1, 1), ["air", "chest", "grass_path"], [1, 2, 0], TileEntities=[chest], Entities=[pig]
    )
    palette = ["air", "stone", "glass", "gold_block", "lapis_block"]
    above = region((0, 2, 3), (5, 1, 5), palette, [(at * at + 2) % 5 for at in range(25)])
    file = {"MinecraftDataVersion": 2586, "Version": 5, "Regions": {"Row": row, "Above/2": above}}
    write(path, "", file)


def full_chests(path, corner, layers):
    """Layers of 32 x 32 full chests of 1.16.5, which take a while to upgrade."""
    items = tag([{"Slot": Byte(slot), "id": "minecraft:cobblestone", "Count": Byte(64)} for slot in range(27)])
    chests = [
        {"Pos": Ints([x, y, z]), "Id": "minecraft:chest", "Items": items}
        for y in range(layers)
        for z in range(32)
        for x in range(32)
    ]
    size = (32, layers, 32)
    palette = ["minecraft:chest[facing=north,type=single,waterlogged=false]"]
    file = sponge(2, size, corner, palette, bytes(1024 * layers), DataVersion=2586, BlockEntities=chests)
    write(path, "Schematic", file)
