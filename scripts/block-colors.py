#!/usr/bin/env python3
"""Makes SoulEdit's table of block colours from a client of the game that you have.

    python3 block-colors.py <client.jar> [block-colors.txt]

The client of a version lies in the folder of the game: .minecraft/versions/<version>/<version>.jar.
Take the version your server runs. Put the table into the folder of the plugin, plugins/souledit/,
and type /souledit reload.

Needs Python 3.9 or newer and nothing else. For every opaque full block whose faces have colours of
their own it writes the mean colour over all six faces, and how uneven the block looks, from 0 for
the plainest to 100. The others, such as grass and leaves, keep the colours of maps.
"""

import json
import re
import struct
import sys
import zipfile
import zlib

HEAD = "souledit-block-colors 1"
WHOLE = {"from": [0, 0, 0], "to": [16, 16, 16]}
# How many values a pixel has in each kind of PNG.
CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}


def linear(value):
    value /= 255
    return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4


def coded(value):
    value = value * 12.92 if value <= 0.0031308 else 1.055 * value ** (1 / 2.4) - 0.055
    return round(min(max(value, 0), 1) * 255)


LINEAR = [linear(value) for value in range(256)]
# Eyes tell differences of dark colours better, hence the root.
SEEN = [value ** (1 / 3) for value in LINEAR]


def short(name):
    return name.split(":", 1)[-1]


def chunks(data):
    """The parts of a PNG by their names."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("no PNG")
    found, at = {}, 8
    while at + 8 <= len(data):
        length, name = struct.unpack_from(">I4s", data, at)
        found[name] = found.get(name, b"") + data[at + 8 : at + 8 + length]
        at += length + 12
    return found


def unfiltered(data, stride, step, height):
    """The rows of a picture. Each is stored as its difference from what is left of or above it."""
    above = bytearray(stride)
    for start in range(0, height * (stride + 1), stride + 1):
        kind, row = data[start], bytearray(data[start + 1 : start + 1 + stride])
        for at in range(stride):
            left = row[at - step] if at >= step else 0
            up = above[at]
            if kind == 1:
                guess = left
            elif kind == 2:
                guess = up
            elif kind == 3:
                guess = (left + up) // 2
            elif kind == 4:
                corner = above[at - step] if at >= step else 0
                near = left + up - corner
                guess = min((left, up, corner), key=lambda value: abs(near - value))
            else:
                guess = 0
            row[at] = (row[at] + guess) & 255
        yield row
        above = row


def picture(data):
    """The pixels of a PNG as (red, green, blue, alpha). Of one that moves, whose pictures are below
    each other, those of the first."""
    parts = chunks(data)
    width, height, depth, kind, _, _, interlaced = struct.unpack(">IIBBBBB", parts[b"IHDR"])
    if interlaced or kind not in CHANNELS:
        raise ValueError("an unusual kind of PNG")
    channels = CHANNELS[kind]
    stride = (width * channels * depth + 7) // 8
    rows = unfiltered(
        zlib.decompress(parts[b"IDAT"]), stride, max(channels * depth // 8, 1), min(width, height)
    )
    palette, clear = parts.get(b"PLTE", b""), parts.get(b"tRNS", b"")
    # The one colour of a picture without alpha that stands for nothing.
    nothing = struct.unpack(f">{len(clear) // 2}H", clear) if kind in (0, 2) and clear else None
    # Grey tones of few bits are spread over the whole range; numbers of a palette are not.
    largest = (1 << depth) - 1

    def color(values):
        if kind == 3:
            alpha = clear[values[0]] if values[0] < len(clear) else 255
            return (*palette[values[0] * 3 : values[0] * 3 + 3], alpha)
        tones = [value * 255 // largest for value in values]
        alpha = tones.pop() if kind in (4, 6) else 255 * (tuple(values) != nothing)
        return (*(tones * 3 if len(tones) == 1 else tones), alpha)

    pixels = []
    for row in rows:
        if depth == 16:
            values = struct.unpack(f">{len(row) // 2}H", row)
        elif depth == 8:
            values = row
        else:
            shifts = range(8 - depth, -1, -depth)
            values = [byte >> shift & largest for byte in row for shift in shifts]
        ends = range(0, width * channels, channels)
        pixels += [color(values[at : at + channels]) for at in ends]
    return pixels


class Client:
    """The files of a client."""

    def __init__(self, path):
        self.jar = zipfile.ZipFile(path)
        self.files = set(self.jar.namelist())
        self.faces = {}

    def json(self, path):
        return json.loads(self.jar.read(path)) if path in self.files else None

    def model(self, name):
        """The elements and textures of a model with those of its parents."""
        elements, textures, seen = None, {}, set()
        while name and name not in seen:
            seen.add(name)
            data = self.json(f"assets/minecraft/models/{short(name)}.json") or {}
            textures = {**data.get("textures", {}), **textures}
            elements = elements or data.get("elements")
            name = data.get("parent")
        return elements or [], textures

    def face(self, textures, name):
        """Mean values of a texture, `None` if it can be seen through: for each part of the colour
        its light, how light it looks, and the square of that."""
        for _ in textures:
            if isinstance(name, str) and name.startswith("#"):
                name = textures.get(name[1:])
        if isinstance(name, dict):
            name = name.get("sprite")
        path = f"assets/minecraft/textures/{short(name or '')}.png"
        if path not in self.files:
            return None
        if path not in self.faces:
            self.faces[path] = self.measure(path)
        return self.faces[path]

    def measure(self, path):
        try:
            pixels = picture(self.jar.read(path))
            is_opaque = all(pixel[3] == 255 for pixel in pixels)
        except (ValueError, KeyError, IndexError, struct.error, zlib.error) as error:
            print(f"left out: {path}: {error}", file=sys.stderr)
            return None
        if not pixels or not is_opaque:
            return None
        means = []
        for part in list(zip(*pixels))[:3]:
            seen = [SEEN[value] for value in part]
            sums = sum(LINEAR[value] for value in part), sum(seen), sum(one * one for one in seen)
            means.append([one / len(pixels) for one in sums])
        return means

    def look(self, block):
        """The colour of a block and how much it varies, `None` if it is no opaque full cube with
        colours of its own."""
        data = self.json(f"assets/minecraft/blockstates/{block}.json")
        first = next(iter(data.get("variants", {}).values()), None)
        if isinstance(first, list):
            first = first[0]
        if not first:
            return None
        elements, textures = self.model(first["model"])
        if len(elements) != 1 or any(elements[0].get(end) != at for end, at in WHOLE.items()):
            return None
        sides = elements[0].get("faces", {}).values()
        if len(sides) != 6 or any("tintindex" in side for side in sides):
            return None
        faces = [self.face(textures, side["texture"]) for side in sides]
        if None in faces:
            return None
        color, spread = "", 0
        for part in zip(*faces):
            light, seen, square = (sum(values) / 6 for values in zip(*part))
            color += f"{coded(light):02x}"
            spread += max(square - seen * seen, 0) ** 0.5
        # Without the last digits, which are chance, plain blocks are equally plain.
        return color, round(spread, 9)


def table(client):
    """The lines of the table."""
    version = client.json("version.json")
    states = re.compile(r"assets/minecraft/blockstates/(\w+)\.json")
    blocks = sorted(found[1] for found in map(states.fullmatch, client.files) if found)
    if not version or not blocks:
        sys.exit("This is no client of Minecraft: a server has no textures.")
    looks = {block: look for block in blocks if (look := client.look(block))}
    if not looks:
        sys.exit("No block of this client can be read. Is there a newer block-colors.py?")
    ranks = sorted(spread for _, spread in looks.values())
    first = {spread: at for at, spread in reversed(list(enumerate(ranks)))}
    yield HEAD
    yield f"version {version['world_version']} {version['name']}"
    yield f"blocks {len(looks)}"
    for block, (color, spread) in looks.items():
        yield f"{color} {round(100 * first[spread] / max(len(ranks) - 1, 1))} {block}"


def main():
    if len(sys.argv) not in (2, 3) or sys.argv[1].startswith("-"):
        sys.exit(__doc__.strip())
    path = sys.argv[2] if len(sys.argv) == 3 else "block-colors.txt"
    try:
        lines = list(table(Client(sys.argv[1])))
        with open(path, "w", encoding="utf-8", newline="\n") as file:
            file.write("\n".join(lines) + "\n")
    except (OSError, zipfile.BadZipFile) as error:
        sys.exit(f"That did not work: {error}")
    print(f"{path}: {len(lines) - 3} blocks, {lines[1]}. Put it into plugins/souledit/ and type /souledit reload.")


if __name__ == "__main__":
    main()
