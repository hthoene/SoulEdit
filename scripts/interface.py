#!/usr/bin/env python3
"""The interface for other plugins (docs/api.md) between real plugins on real servers: SoulEdit, and
the example Arena, which uses it, each as native and as WASM build, and a plugin in Java, which
JAVA_HOME switches on: a JDK of version 25 or newer.

usage: interface.py [native-native | wasm-native | native-wasm | wasm-wasm]...

The first word is the build of SoulEdit, the second that of Arena. All of them run side by side if
none is named. Builds the packages first; SKIP_BUILD=1 uses those in dist/. SERVER and LAYER are
those of server.py. By starting the servers you accept Minecraft's EULA
(https://aka.ms/MinecraftEULA).
"""

import hashlib
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import uuid

import java
from project import ROOT
from server import Server, build_tester, server_program

PAIRS = ["native-native", "wasm-native", "native-wasm", "wasm-wasm"]
# The blocks of the arena, and of what `high=319` makes of it.
ALL = 16 * 16 * 10
HUGE = 256 * 256 * 250


def report(*words):
    print(*words, flush=True)


class Trial(Server):
    """A server with both plugins, and what has gone wrong on it."""

    def __init__(self, pair, tester, visitor):
        self.pair, self.failed = pair, []
        ours, self.arena_wasm = (build == "wasm" for build in pair.split("-"))
        also = [("plugins/wasm", ROOT / "dist/arena.wasm") if self.arena_wasm else ("plugins", ROOT / "dist/arena.soul")]
        # Java beside each build of SoulEdit, once.
        self.has_java = bool(visitor) and not self.arena_wasm
        if self.has_java:
            also += [("plugins", java.layer()), ("plugins", visitor)]
        super().__init__(ours, probe=tester, also=also, name=f"interface-{pair}")

    def expect(self, what, pattern, start, seconds=20):
        """Goes on after a miss, so that one run shows all of them. Answers what it found."""

        def find():
            return next((m for l in self.lines[start:] if (m := re.search(pattern, l))), None)

        with self.news:
            found = self.news.wait_for(find, seconds)
        if found:
            report("ok ", f"{self.pair}: {what}:", re.sub(r"^.*?(INFO|WARN|ERROR)\S*\s*", "", found.string))
        else:
            tail = "\n     ".join(self.lines[start:][-8:])
            self.failed.append(what)
            report("FAILED", f"{self.pair}: {what}: no line like {pattern!r} in\n     {tail}")
        return found

    def try_it(self, what, command, pattern):
        start = len(self.lines)
        self.say(command)
        return start, self.expect(what, pattern, start)

    def order(self, what, command):
        """Gives an order; answers where the lines after it begin and the beginning of its id."""
        start, taken = self.try_it(what, f"arena {command}", r"arena \w+: taken as (\w+)")
        return start, taken and taken[1]

    def ends(self, what, order, end, seconds=60):
        start, name = order
        # Without an id the order was not taken, which counts already.
        return name and self.expect(what, f"the end of {name}: {end}", start, seconds)

    def does(self, what, command, end):
        self.ends(what, self.order(what, command), end)

    def turn(self, plugin, on):
        start = len(self.lines)
        self.say(f"soulshale plugins {'enable' if on else 'disable'} {plugin}")
        word = "(turned )?on|enabled" if on else "(turned )?off|disabled"
        self.expect(f"{plugin} is {'on' if on else 'off'}", rf"(?i){plugin}.* (is )?({word})", start)
        return start

    def settings(self, *changes, part="api"):
        """Changes settings of SoulEdit from this part on and has it read them."""
        file = next((self.folder / "plugins").rglob("souledit/config.toml"))
        before, api = file.read_text().split(f"\n[{part}]\n")
        for old, new in changes:
            if old not in api:
                sys.exit(f"{file} has no line {old}")
            api = api.replace(old, new, 1)
        file.write_text(f"{before}\n[{part}]\n{api}")
        self.try_it("settings are read again", "souledit reload", "Settings and texts are|config\\.toml")


def trial(server, tester):
    try_it, order, ends, does = server.try_it, server.order, server.ends, server.does
    try_it("a pattern", "arena check 50%stone,dirt", "arena Check: it can be read")
    try_it("no pattern", "arena check stone,nonsense", "SoulEdit refuses, unreadable: the pattern cannot be read")
    if server.arena_wasm:
        try_it("without the grant", "arena fill stone", "arena Fill: .*(?i:denied|grant)")
        try_it("the grant", "wasm grant arena plugins.call.souledit", "arena may call every function of souledit")
    else:
        try_it("the pages of a panel", "arena pages", "arena has tried the pages in .*, 0 faults")
    # Grass below a block that is put there would turn to dirt now and then.
    server.ask("gamerule random_tick_speed 0", "random_tick_speed")
    server.ask("forceload add 0 0 255 255", "force loaded")

    # The history of the plugin.
    does("an edit", "fill stone", f"set done, {ALL} changed, 0 left out")
    try_it("how it was", "arena state", f"State: ended, {ALL} blocks: set done")
    assert server.is_block((15, 79, 15), "stone")
    does("the same id again", "again", f"set done, {ALL} changed")
    does("undo", "undo", f"undo done, {ALL} changed")
    assert server.is_block((15, 79, 15), "air")
    does("undo once more", "undo", "undo done, 0 changed")
    does("redo", "redo", f"redo done, {ALL} changed")
    does("with a mask", "fill dirt mask=stone limit=100", "set limit, 100 changed")
    does("without a history", "fill dirt history=none", f"set done, {ALL - 100} changed")
    does("which has no undo", "undo", "undo failed, 0 changed, 0 left out, .*(?i:history|undo)")
    try_it("no block", "arena fill nonsense", "refuses, unreadable: the pattern cannot be read: .*nonsense")
    try_it("somebody who is not there", "arena fill stone player=nobody", "refuses, offline")
    try_it("a wrong field", "arena fill stone protect=true", "failed: .*the field protect")
    try_it("a word nobody knows", "arena fill stone history=diary", "failed: .*the field history")

    clipboards(server)
    patterns(server)

    # An edit that takes a while: how far it is, and ending it early.
    long = order("a long edit", "fill 50%stone,50%dirt high=319")
    try_it("how far it is", "arena state", "State: (running|waiting), ")
    server.expect("whose it is", "arena in minecraft:overworld: .*, [1-9][\\d,]* blocks", ask_until(server), 1)
    try_it("cancelling", "arena cancel", "Cancel: ")
    ended = ends("is cancelled", long, r"set cancelled, (\d+) changed")
    if ended and not 0 < int(ended[1]) < HUGE:
        server.failed.append("it is cancelled in the middle")
    if ended:
        does("and taken back", "undo", f"undo done, {ended[1]} changed")

    player(server, tester)
    brushes(server, tester)
    reloads(server)
    operator(server)
    if server.has_java:
        visits(server)

    entries = ",".join(["stone", "dirt", "sand", "glass", "gravel", "oak_log[axis=x]", "clay", "tuff"] * 25)
    for text in ("stone", entries):
        try_it("cost", f"arena cost {text}", "arena Cost: .* µs a call")
        # Forty orders for one chunk are open now.
        time.sleep(3)
    report("   ", f"{server.pair}: load {os.getloadavg()[0]:.0f} on {os.cpu_count()} processors")

    # The server stops during an edit; afterwards what it has changed can be taken back.
    long = order("an edit before the stop", "fill 50%stone,50%dirt high=319")
    server.expect("runs", "arena in minecraft:overworld: .*, [1-9][\\d,]* blocks", ask_until(server), 1)
    waiting = order("one behind it", "fill glass")
    kept = len(server.lines)
    server.stop()
    if server.pair == "native-native":
        # Whichever plugin was loaded last stops first: Arena then hears nothing any more.
        told = [l for l in server.lines[kept:] if f"the end of {long[1]}" in l or f"the end of {waiting[1]}" in l]
        report("ok ", f"{server.pair}: at the stop {len(told)} ends were told")
    problems = [l for l in server.lines if re.search(r"panick|crashed|ERROR", l)]
    if problems:
        server.failed.append("no crash")
        report("FAILED", f"{server.pair}:", *problems)


def clipboards(server):
    """Clipboards: copied, pasted with their chests, saved, loaded, put together by the section."""
    try_it, does, failed = server.try_it, server.does, server.failed
    ours = next((server.folder / "plugins").rglob("souledit/config.toml")).parent
    is_native = ours.parent.name == "plugins"
    here = server.folder / "plugins" / ("wasm/arena" if server.arena_wasm else "arena")
    here.mkdir(exist_ok=True)

    def holds(what, x, y, z, items):
        """What a container has; None if there is none."""
        answer = server.ask(f"data get block {x} {y} {z} Items", "has the following|no elements|not a block|Found no")
        if (items or "zzz") in answer if items is not None else "not a block" in answer:
            return report("ok ", f"{server.pair}: {what}")
        failed.append(what)
        return report("FAILED", f"{server.pair}: {what}: {answer}")

    def chest(x, y, z, item, count):
        server.ask(f'setblock {x} {y} {z} chest{{Items:[{{Slot:0b,id:"minecraft:{item}",count:{count}}}]}}', "Changed the block")

    # Every block with its data, over another chest, turned, and back again.
    does("an empty arena", "fill air", "set done")
    chest(1, 71, 1, "diamond", 3)
    chest(36, 71, 36, "emerald", 5)
    does("a copy", "copy house", f"copy done, .*house 16x10x16, origin 0 0 0, {ALL} blocks, 0 entities, closed")
    does("a paste", "paste house at=32,70,32", "paste done, 2 changed")
    holds("with the chest", 33, 71, 33, "minecraft:diamond")
    holds("over the other one", 36, 71, 36, None)
    does("its undo", "undo", "undo done, 2 changed")
    holds("the other one is back", 36, 71, 36, "minecraft:emerald")
    holds("the pasted one is gone", 33, 71, 33, None)
    does("without air", "paste house at=32,70,32 air=false", "paste done, 1 changed")
    holds("beside the other one", 36, 71, 36, "minecraft:emerald")
    does("a quarter turn", "paste house at=64,70,64 turn=90", "paste done, 1 changed")
    holds("the turned chest", 63, 71, 65, "minecraft:diamond")
    does("mirrored and at an angle", "paste house at=100,70,100 flip=x turn=22.5", "paste done, 1 changed")
    server.ask("execute if entity @e[type=item]", "Test failed")
    does("in a pattern", "fill #clipboard clipboard=house mask=air", "set done, ")

    # Files, and what is none.
    does("saving", "save house", r"save done, .*file house\.schem")
    does("the file is there", "save house", "save failed, .*house")
    does("replacing it", "save house overwrite", "save done")
    does("another format", "save house file=old format=sponge.2", r"save done, .*file old\.schem")
    does("loading", "load again file=house", f"load done, .*again 16x10x16, origin 0 0 0, {ALL} blocks")
    own = "save house file=own:house"
    if is_native and not server.arena_wasm:
        does("into the own folder", own, r"save done, .*file own:house\.schem")
        does("and out of it", "load again file=own:house", "load done, ")
        (here / "house.schem").unlink()
    else:
        try_it("no own folder", f"arena {own}", "Save: failed: .*the field file|save failed, ")
    schematics = ours / "schematics"
    (schematics / "link.schem").symlink_to(schematics / "house.schem")
    for file in ("../config", "/etc/passwd", "own:../souledit/config", "a/../../config", "link"):
        start, answer = try_it(f"not {file}", f"arena load no file={file}", r"arena Load: (SoulEdit refuses, |failed: |taken as )")
        if answer and "taken" in answer[1]:
            server.expect("which fails", "load failed, ", start)
    shutil.copy(schematics / "house.schem", here / "mine.schem")
    does("as bytes", "load bytes bytes=mine.schem", "load done, .*bytes 16x10x16")
    does("which has all", "paste bytes at=128,70,128", "paste done, 1 changed")
    holds("also the chest", 129, 71, 129, "minecraft:diamond")
    for size, end in ((1_000_000, "load failed, "), (1_000_001, None)):
        (here / "big").write_bytes(bytes(size))
        if end:
            does(f"{size} bytes are read", "load big bytes=big", end)
        else:
            try_it("one more is too much", "arena load big bytes=big", "SoulEdit refuses, limit: ")

    # By the section, in any order, with a part that nobody fills.
    try_it("a new one", "arena make parts size=16,16,48 origin=0,0,16", "parts 16x16x48, origin 0 0 16, 0 blocks, .*open")
    try_it("the last section", "arena put parts section=0,0,2 block=glass", "it is in")
    try_it("the first", "arena put parts section=0,0,0 block=dirt", "it is in")
    try_it("the first again", "arena put parts section=0,0,0 block=stone half", "it is in")
    try_it("beyond", "arena put parts section=0,1,0", "failed: .*the field sections")
    does("as it is", "paste parts at=160,80,176", "paste done, 6144 changed")
    try_it("counted", "arena read parts", "2 sections, 6144 blocks, 6144 of them no air")
    for at, block in (((160, 87, 160), "stone"), ((160, 88, 160), "air"), ((160, 80, 176), "air"), ((160, 95, 192), "glass")):
        if not server.is_block(at, block):
            failed.append(f"{block} at {at}")
    try_it("it is closed", "arena put parts", "SoulEdit refuses, closed: ")
    does("blocks", "blocks gold_block section=12,5,12 half", "blocks done, 2048 changed")
    does("and back", "undo", "undo done, 2048 changed")
    try_it("all of them", "arena list", "List: 4 clipboards: again .*; bytes .*; house .*; parts ")
    try_it("one goes", "arena forget parts", "it is gone")
    try_it("nobody knows it", "arena paste parts", "SoulEdit refuses, not-found: ")

    # Ended early, neither a clipboard nor half a file is left.
    does("much to copy", "fill 50%stone,50%dirt high=200", "set done")
    long = server.order("a long copy", "copy big high=200")
    try_it("cancelling it", "arena cancel", "Cancel: ")
    ended = server.ends("the copy is over", long, "copy (cancelled|done)")
    if ended and ended[1] == "cancelled":
        try_it("it is not there", "arena paste big", "refuses, not-found: ")
    does("all of it", "copy big high=200", "copy done")
    long = server.order("a long save", "save big")
    try_it("cancelling that", "arena cancel", "Cancel: ")
    ended = server.ends("the save is over", long, "save (cancelled|done)")
    left = [file.name for file in schematics.glob("big*")]
    if left != ([] if ended and ended[1] == "cancelled" else ["big.schem"]):
        failed.append(f"{left} is left")
    try_it("that one goes too", "arena forget big", "it is gone")
    does("cleared", "fill air high=200", "set done")


def patterns(server):
    """Patterns and masks that Arena adds, in the edits of the console and of Arena."""
    try_it, does, failed = server.try_it, server.does, server.failed

    def edits(what, line, pattern, seconds=60):
        """Has the console edit."""
        start = len(server.lines)
        server.say(line)
        return server.expect(what, pattern, start, seconds)

    def are(what, *blocks):
        for at, block in blocks:
            if not server.is_block(at, block):
                failed.append(f"{what}: no {block} at {at}")

    def select(high):
        for line in ("//world overworld", "//pos1 0,64,0", f"//pos2 63,{high},63"):
            server.say(line)

    select(127)
    if server.pair == "wasm-wasm":
        # Arena has a right that SoulEdit has not, so SoulEdit needs one in return.
        try_it("without a grant in return", "//set #checker[stone][dirt]", "(?i)denied|grant")
        try_it("the grant in return", "wasm grant souledit plugins.call.arena", "may call every function of arena")
    everything = "262,144 blocks changed"
    try_it("the list", "patterns checker", r"#checker\[block\]\[block\]")
    edits("a pattern of another plugin", "//set #checker[stone][dirt]", everything)
    are("the pattern", ((0, 64, 0), "stone"), ((1, 64, 0), "dirt"), ((62, 127, 63), "stone"), ((63, 127, 63), "dirt"))
    edits("and a mask", "//replace #every[4] #arena:checker[glass][sand]", "65,536 blocks changed")
    are("the mask", ((0, 64, 0), "glass"), ((1, 64, 0), "sand"), ((0, 65, 0), "dirt"), ((0, 68, 0), "glass"))
    edits("among ours", "//set 50%#grain[clay][stone],50%tuff", "blocks changed")
    for _ in range(3):
        edits("its undo", "//undo", "changed|undone|taken back")
    are("nothing is left", ((0, 64, 0), "air"), ((63, 127, 63), "air"))
    try_it("wrong arguments", "//set #checker[stone]", "The plugin arena says: Two blocks are needed")
    try_it("a wrong block", "//set #checker[stone][nonsense]", "The plugin arena says: There is no block nonsense")
    try_it("not there", "//set #arena:nonsense", "(?i)#arena:nonsense")
    does("for its own edit", "fill #checker[stone][dirt]", f"set done, {ALL} changed")
    does("which is taken back", "undo", f"undo done, {ALL} changed")

    # What goes wrong ends the edit, and what it has changed goes back.
    edits("an error", "//set #trouble[error]", "stopped: .*The plugin arena says: .*This one never works")
    edits("nonsense", "//set #trouble[nonsense]", "stopped: .*The plugin arena gives a wrong answer: .*4294967295")
    edits("in its own edit", "arena fill #trouble[error]", "set failed, .*This one never works")

    # The plugin goes, or comes anew, in the middle of an edit.
    select(255)
    for what, is_reload in (("switched off", False), ("loaded anew", True)):
        start = len(server.lines)
        server.say("//set #trouble[slow]")
        time.sleep(0.6)
        server.turn("arena", False)
        if is_reload:
            server.turn("arena", True)
        server.expect(f"{what} during an edit", "stopped: .*The plugin arena (is not there any more|says)", start, 30)
        if not is_reload:
            edits("without it", "//set #arena:checker[stone][dirt]", "The plugin arena is not there any more")
            server.turn("arena", True)
        edits("all of it goes back", "//undo", "changed|undone|taken back|nothing to undo")
        are(what, ((0, 64, 0), "air"), ((63, 255, 63), "air"), ((32, 160, 32), "air"))
        edits("the new one works", "//set #checker[stone][dirt]", "786,432 blocks changed")
        edits("and back", "//undo", "changed|undone|taken back")

    # SoulEdit goes while its workers wait for somebody slow.
    start = len(server.lines)
    server.say("//set #trouble[slow]")
    time.sleep(0.6)
    begin = time.monotonic()
    server.turn("souledit", False)
    if (took := time.monotonic() - begin) > 5:
        failed.append(f"switching SoulEdit off took {took:.1f} s")
    if any("did not end in time" in line for line in server.lines[start:]):
        failed.append("an edit did not end in time")
    server.turn("souledit", True)
    for _ in range(40):
        # What the console has done is read in the background.
        begin = len(server.lines)
        server.say("//size")
        time.sleep(0.25)
        if not any("still being loaded" in line for line in server.lines[begin:]):
            break
    select(255)
    edits("the undo after that", "//undo", "changed|undone|taken back|nothing to undo")
    are("after SoulEdit", ((0, 64, 0), "air"), ((63, 255, 63), "air"), ((32, 160, 32), "air"))
    if server.pair.startswith("wasm"):
        # A WASM plugin cannot call others while it is being switched on.
        try_it("it looks again", "souledit reload", "Settings and texts are|config\\.toml")
        time.sleep(1)
    select(127)
    edits("it is found again", "//set #checker[stone][dirt]", everything)
    if server.has_java:
        edits("one in Java", "//set #mirror", "262,144 blocks changed")
        are("upside down", ((0, 64, 0), "dirt"), ((0, 65, 0), "stone"))
        edits("of the same name", "//set #arenavisitor:checker", "131,072 blocks changed")
        edits("back", "//undo", "changed|undone|taken back")
        edits("and back", "//undo", "changed|undone|taken back")
    edits("the last undo", "//undo", "changed|undone|taken back")


def ask_until(server):
    """Asks for the status until the edit has changed something; where the lines begin."""
    start = len(server.lines)
    for _ in range(40):
        server.say("souledit status")
        time.sleep(0.25)
        if any(re.search(r"overworld: .*, [1-9][\d,]* blocks", l) for l in server.lines[start:]):
            break
    return start


def player(server, tester):
    """An edit for somebody: what they may not change, their limit, their undo."""
    does, try_it = server.does, server.try_it
    server.ask("fill 0 70 0 15 79 15 air", "filled|No blocks")
    builder = server.join(tester, name="Builder", op=False)
    server.ask("probe protect 8", "protected: 8")
    half = ALL // 2
    does("what a player may not change", "fill stone player=Builder", f"set done, {half} changed, {half} left out")
    if server.is_block((8, 70, 0), "stone"):
        server.failed.append("the protected half")
    does("the plugin cannot take it back", "undo", "undo failed")
    does("without protection", "fill dirt player=Builder protect=false history=plugin", f"set done, {ALL} changed")
    does("and back", "undo", f"undo done, {ALL} changed")
    server.settings(("enable = false", "enable = true"), part="inventory")
    builder.give("hotbar.0", "gold_block 64")
    fill = "fill gold_block player=Builder protect=false history=plugin"
    for what, order, end, left in (
        ("they pay", fill, "set done, 64 changed", 0),
        ("they get it back", "undo", "undo done, 64 changed", 64),
        ("they pay for the redo", "redo", "redo done, 64 changed", 0),
        ("and get it back once", "undo", "undo done, 64 changed", 64),
        ("the plugin pays for them", f"{fill} pay=false", f"set done, {ALL} changed", 64),
        ("nobody gets that back", "undo", f"undo done, {ALL} changed", 64),
    ):
        does(what, order, end)
        time.sleep(0.2)
        server.ask("clear Builder gold_block 0", f"Found {left}" if left else "No items")
    server.settings(("enable = true", "enable = false"), part="inventory")
    server.say("op Builder")
    heard = len(builder.heard)
    does("their limit", "fill sand player=Builder limit=7 tell=true", "set limit, 7 changed")
    builder.wait_for("chat", heard)
    builder.do("//undo")
    server.ask("execute if entity Builder", "Test")
    until(server, "the undo of the player", (0, 70, 0), "stone")
    server.ask("fill 0 70 0 15 79 15 sandstone", "filled")
    does("a copy for somebody", "copy gift", "copy done")
    try_it("handed over", "arena give gift player=Builder", "it is theirs")
    builder.go(200.5, -60, 200.5)
    builder.slowly("//paste", "//rotate 90")
    until(server, "they paste it", (200, -60, 200), "sandstone")
    for _ in range(20):
        # Turning it is an order of its own, which may still be on its way.
        if "origin 15 0 0" in server.ask("arena take theirs player=Builder", "arena Take: "):
            break
        time.sleep(0.2)
    try_it("taken as it is turned", "arena take theirs player=Builder", r"theirs 16x10x16, origin 15 0 0, .*, one of 1")
    server.try_it("a selection", "arena select Builder", "Select: nothing before, done: true")
    try_it("it is set", "arena select Builder", "Select: cuboid minecraft:overworld 0,70,0 15,79,15 before")
    selections(server, builder)
    start, long = server.order("who leaves during the edit", "fill 50%stone,50%dirt high=100 player=Builder")
    builder.leave()
    server.ends("goes on without them", (start, long), "set done, ")


def selections(server, builder):
    """Every kind of selection, read, set and heard of, and what changes nothing."""
    try_it, there = server.try_it, "minecraft:overworld"
    start = len(server.lines)
    try_it("a box", "arena chosen Builder", f"Chosen: cuboid in {there} from 0,70,0 to 15,79,15, cuboid {there} 0,70,0")
    try_it("not in the game", "arena chosen nobody", "SoulEdit refuses, offline: ")
    for kind, area in (
        ("extend", "cuboid"), ("ellipsoid", "without a text"), ("sphere", "without a text"),
        ("cyl", "without a text"), ("poly", f"poly2d {there} 70 78 1,1 9,1 9,9"), ("convex", "without a text"),
    ):  # fmt: skip
        begin, _ = try_it(f"{kind} is set", f"arena choose Builder {kind}", "Choose: done")
        server.expect(f"{kind} is heard", f"arena hears: {kind} in {there} from 1,70,1 to 9,78,9, by arena", begin)
        try_it(f"{kind} is read", "arena chosen Builder", f"Chosen: {kind} in {there} from 1,70,1 to 9,78,9, {area}")
    begin, _ = try_it("half a box", "arena choose Builder cuboid", "Choose: done")
    server.expect("is heard", f"arena hears: cuboid in {there}, not complete, by arena", begin)
    try_it("found blocks", "arena choose Builder fuzzy", r"failed: .*the field selection\.")
    try_it("no such world", "arena choose Builder sphere minecraft:nowhere", "SoulEdit refuses, not-loaded: ")
    try_it("in another world", "arena choose Builder sphere minecraft:the_nether", "arena hears: sphere in minecraft:the_nether")
    begin = len(server.lines)
    builder.do("//pos2 3,71,3")
    server.expect("the other corner by hand", f"arena hears: cuboid in {there} from 3,71,3 to 9,78,9, by nobody else", begin)
    begin = len(server.lines)
    builder.do("//pos2 3,71,3", "//size", "//expand 2 up")
    server.expect("a side by hand", f"arena hears: cuboid in {there} from 3,71,3 to 9,80,9, by nobody else", begin)
    heard = [l for l in server.lines[begin:] if "arena hears: " in l]
    if len(heard) != 1:
        server.failed.append("only what changes")
        report("FAILED", f"{server.pair}: heard of what has not changed:", *heard)
    try_it("nothing", "arena choose Builder nothing", f"arena hears: nothing in {there}, not complete, by arena")
    try_it("nothing is read", "arena chosen Builder", f"Chosen: nothing in {there}")
    if server.has_java:
        java_selects(server, builder)
    try_it("the arena again", "arena select Builder", "arena hears: cuboid .* from 0,70,0 to 15,79,15, by arena")
    if wrong := [l for l in server.lines[start:] if re.search("panick|cannot be told|not told yet", l)]:
        server.failed.append("no trouble with selections")
        report("FAILED", f"{server.pair}:", *wrong)


def java_selects(server, builder):
    try_it = server.try_it
    name = b"OfflinePlayer:Builder"
    whose = uuid.UUID(bytes=hashlib.md5(name).digest(), version=3)
    box = r"\[\[1, 70, 1\], \[9, 78, 9\]\]"
    try_it("Java selects a sphere", f"visit choose {whose} sphere", rf"visit hears: sphere of {whose}, {box}, by (?i:arenavisitor)")
    try_it("Java reads it", f"visit chosen {whose}", rf"visit chosen: \{{bounds={box}, selection=\{{kind=sphere, within={box}\}}, world=")
    begin, _ = try_it("Java sets what it has read", f"visit back {whose}", r"visit back: \{\}")
    builder.do("//contract 1 down", "//sel cuboid", "//pos1 2,70,2")
    by_hand = r"\[\[2, 70, 2\], \[9, 78, 9\]\]"
    server.expect("Java hears a corner by hand", rf"visit hears: cuboid of {whose}, {by_hand}, by null", begin)
    if any("visit hears: sphere" in l for l in server.lines[begin:]):
        server.failed.append("the same again is no change")
        report("FAILED", f"{server.pair}: Java hears of a selection that is as before")
    try_it("Java selects an area", f"visit choose {whose} area", rf"visit hears: cuboid of {whose}, \[\[0, 90, 0\], \[15, 99, 15\]\]")
    try_it("found blocks in Java", f"visit choose {whose} fuzzy", r"visit choose: .*the field selection\.")
    try_it("nobody there", f"visit chosen {uuid.UUID(int=1)}", r"visit chosen: \{refused=offline")
    try_it("Java selects nothing", f"visit choose {whose} nothing", rf"visit hears: nothing of {whose}, null")


def brushes(server, tester):
    """The brushes that Arena adds, in the hand of a player."""
    failed = server.failed
    # On the flat ground, the last layer of which is at -61.
    x, z, ground = 300, 300, -61
    server.ask(f"forceload add {x - 40} {z - 40} {x + 40} {z + 40}", "force loaded|already")
    server.say("op Painter")
    painter = server.join(tester, name="Painter", op=True)
    painter.go(x + 0.5, ground + 1, z + 0.5)
    painter.give("hotbar.0", "stick")
    # The block in front of the feet.
    painter.slowly("slot 0", "look 0 30")
    aim = (x, ground, z + 3)

    def above(high, dx=0):
        return (aim[0] + dx, ground + high, aim[2])

    def tells(what, words, pattern, seconds=10):
        """Does something and waits until the player is told this."""
        start = len(painter.heard)
        painter.do(words)
        for _ in range(int(seconds * 10)):
            told = [" ".join(line) for _, line in painter.heard[start:]]
            if any(re.search(pattern, line) for line in told):
                return report("ok ", f"{server.pair}: {what}")
            time.sleep(0.1)
        failed.append(what)
        return report("FAILED", f"{server.pair}: {what}: nothing like {pattern!r} in {told[-6:]}")

    def leaves(what, *blocks):
        """The blocks come to be, soon."""
        for at, block in blocks:
            until(server, f"{what}: {block} at {at}", at, block)

    def stays(what, *blocks):
        time.sleep(0.5)
        for at, block in blocks:
            if not server.is_block(at, block):
                failed.append(f"{what}: no {block} at {at}")

    tells("the list", "/brush", r"/brush tower <pattern> \[radius=1\] \[height\]")
    tells("binding one", "/brush tower stone", "arena:tower is now the brush")
    painter.slowly("use main")
    leaves("a click", (above(1, 1), "stone"), (above(5, -1), "stone"))
    stays("no more than that", (above(6), "air"), (above(1, 2), "air"))
    painter.slowly("/undo")
    leaves("its undo", (above(1, 1), "air"), (above(5, -1), "air"))
    tells("another size", "/size 2", "radius 2")
    tells("another pattern", "/mat gold_block", "gold_block")
    # A click on the grass is all the mask leaves of the edit, but the tower stands above it.
    server.ask(f"setblock {aim[0] + 2} {ground + 1} {aim[2]} stone", "Changed")
    tells("a mask", "/mask stone", "(?i)mask|only")
    painter.slowly("use main")
    leaves("what the mask leaves", (above(1, 2), "gold_block"))
    stays("the rest", (above(1), "air"), (above(1, 1), "air"))
    painter.slowly("/undo", "/mask")
    leaves("that undo", (above(1, 2), "stone"))
    server.ask(f"setblock {aim[0] + 2} {ground + 1} {aim[2]} air", "Changed")
    tells("wrong arguments", "/brush arena:tower stone 1 99", "The plugin arena says: A tower is 1 to 64")
    tells("an unknown one", "/brush arena:nonsense", "There is no brush arena:nonsense")

    # Its own blocks, and a clipboard of its own.
    painter.slowly("/brush crystal", "use main")
    leaves("own blocks", (above(3), "glass"), (above(0, 3), "glass"), (above(-3), "glass"))
    stays("their shape", (above(2, 2), "air"))
    painter.slowly("/undo")
    leaves("their undo", (above(3), "air"), (aim, "grass_block"))
    server.does("something to paste", "fill stone", "set done")
    server.does("a clipboard for the brush", "copy stamp", "copy done")
    painter.slowly("/brush stamp 5 stamp", "use main")
    leaves("a clipboard", (above(1, 15), "stone"), (above(10), "stone"))
    painter.slowly("/undo")
    leaves("the undo of that", (above(1, 15), "air"), (above(10), "air"))

    # What goes wrong is told, and neither the server nor our brushes wait.
    painter.slowly("/brush trouble 5 error")
    tells("an error", "use main", "The plugin arena says: .*This one never works")
    painter.slowly("/brush trouble 5 nonsense")
    tells("nonsense", "use main", "The plugin arena gives a wrong answer: .*minecraft:nowhere")
    painter.slowly("/brush trouble 5 nothing", "use main")
    painter.slowly("/brush trouble 5 slow", "slot 1")
    painter.give("hotbar.1", "blaze_rod")
    painter.slowly("/brush sphere diamond_block 0", "/targetoffset 3", "slot 0", "use main")
    if not server.arena_wasm and server.pair.startswith("native"):
        tells("one click at a time", "use main", "The plugin arena is busy")
        painter.slowly("slot 1", "use main")
        leaves("ours beside it", (above(3), "diamond_block"))
        stays("the slow one still thinks", (aim, "grass_block"))
    until(server, "the slow one in the end", aim, "gold_block")
    painter.slowly("/undo")
    painter.slowly("/undo")
    until(server, "both are taken back", aim, "grass_block")

    # What they may not change, and how much.
    painter.slowly("slot 0", "/brush tower stone 1 3")
    server.ask(f"probe protect {aim[0]}", f"protected: {aim[0]}")
    painter.slowly("//wea", "use main")
    leaves("beside what is protected", (above(1, -1), "stone"))
    stays("what is protected", (above(1), "air"), (above(1, 1), "air"))
    painter.slowly("/undo", "//wea")
    server.ask("probe protect 1000000", "protected")
    tells("a limit", "//limit 4", "4")
    tells("more than that", "use main", "(?i)limit")
    painter.slowly("/undo", "//limit")
    leaves("nothing of it", (above(1), "air"), (above(3, 1), "air"))

    # What the next click does, before it.
    start = len(painter.heard)
    painter.slowly("/visualize 1")
    *_, false_block = painter.wait_for("block", start)

    def seen():
        start = len(painter.heard)
        painter.do(f"seen {false_block}")
        return int(painter.wait_for("seen", start)[0])

    def sees(what, count):
        for _ in range(50):
            if (now := seen()) == count:
                return report("ok ", f"{server.pair}: {what}")
            time.sleep(0.1)
        failed.append(what)
        return report("FAILED", f"{server.pair}: {what}: {now} false blocks, not {count}")

    painter.slowly("/visualize 2")
    sees("all of the tower is seen", 27)
    painter.slowly("/size 0")
    sees("another size", 3)
    painter.slowly("/visualize 0", "/size 1")
    sees("none", 0)

    # The brush outlives its plugin. A click it is asked about then is done or not, but nothing hangs.
    painter.slowly("slot 1", "/brush trouble 5 slow", "use main", "slot 0")
    server.turn("arena", False)
    time.sleep(0.5)
    gone = "The plugin arena is not there any more"
    tells("without its plugin", "use main", gone if server.pair != "wasm-wasm" else f"{gone}|arena")
    server.turn("arena", True)
    if server.pair.startswith("wasm"):
        server.try_it("it looks again", "souledit reload", "Settings and texts are|config\\.toml")
    for _ in range(20):
        # SoulEdit asks it first what it adds. No second click once the tower stands: it would hit that.
        start = len(painter.heard)
        painter.slowly("use main")
        time.sleep(0.5)
        if not any(line[0] == "bar" for _, line in painter.heard[start:]):
            break
    leaves("the same brush with it", (above(3), "stone"))
    painter.slowly("/undo")
    leaves("and back once more", (above(3), "air"))
    painter.slowly("/undo")
    until(server, "nothing of the slow one is left", aim, "grass_block")
    if server.has_java:
        painter.slowly("/brush arenavisitor:tower", "use main")
        leaves("one in Java of the same name", (above(3), "glass"))
        painter.slowly("/undo")
        leaves("the last undo", (above(3), "air"))
    painter.leave()


def until(server, what, at, block):
    """The block is there soon."""
    for _ in range(50):
        if server.is_block(at, block):
            return report("ok ", f"{server.pair}: {what}")
        time.sleep(0.1)
    server.failed.append(what)


def reloads(server):
    """Either plugin goes while an edit runs."""
    server.order("an edit whose plugin goes", "fill stone high=140")
    server.turn("arena", False)
    until(server, "the edit goes on", (255, 140, 255), "stone")
    server.turn("arena", True)
    if not server.arena_wasm:
        # Soulshale does not say yet that a WASM plugin was switched off.
        server.try_it("its clipboards went with it", "arena list", "List: 0 clipboards")
    server.does("an edit after that", "fill stone", "set done, ")
    long = server.order("an edit whose SoulEdit goes", "fill 50%stone,50%dirt high=319")
    behind = server.order("one that waits for it", "fill glass")
    server.turn("souledit", False)
    server.ends("the running one is stopped", long, "set stopped, ")
    server.ends("the waiting one too", behind, "set stopped, 0 changed")
    server.try_it("without SoulEdit", "arena fill stone", "arena Fill: no SoulEdit: ")
    server.turn("souledit", True)
    server.does("with it again", "fill sponge", f"set done, {ALL} changed")


def operator(server):
    """What the settings say."""
    server.settings(("max-changed-blocks = -1", "max-changed-blocks = 50"), ("log-changes = false", "log-changes = true"))
    start, order = server.order("an edit over the limit", "fill stone limit=99")
    server.ends("the limit of the settings", (start, order), "set limit, 50 changed")
    server.expect("a line in the log", "the plugin arena has called edit.start ", start)
    server.settings(("denied-plugins = []", 'denied-plugins = ["arena"]'))
    server.try_it("a plugin that is shut out", "arena fill stone", "SoulEdit refuses, off: ")
    server.try_it("its patterns are too", "//set #arena:checker[stone][dirt]", "The plugin arena is not there any more")
    server.settings(('denied-plugins = ["arena"]', "denied-plugins = []"), ("max-open-orders = 64", "max-open-orders = 1"),
                    ("max-changed-blocks = 50", "max-changed-blocks = -1"), ("log-changes = true", "log-changes = false"))  # fmt: skip
    long = server.order("the only order", "fill 50%stone,50%dirt high=319")
    server.try_it("one too many", "arena fill stone", "SoulEdit refuses, limit: 1 orders are open")
    server.try_it("ending it", "arena cancel", "Cancel: ")
    server.ends("ended", long, "set cancelled")
    server.settings(("max-open-orders = 1", "max-open-orders = 64"))


def visits(server):
    try_it, expect = server.try_it, server.expect
    try_it("Java asks", "visit check stone,nonsense", r"visit check: \{.*refused=unreadable")
    start, _ = try_it("Java orders", "visit fill sponge", r"visit fill: \{\}")
    expect("Java hears the end", rf"visit the end: \{{.*changed={ALL}, .*end=done", start)
    try_it("Java looks", "visit state", r"visit state: \{.*state=ended")
    start, _ = try_it("Java takes it back", "visit undo", r"visit undo: \{\}")
    expect("the end of that", r"visit the end: \{.*end=done, .*kind=undo", start)
    start, _ = try_it("Java loads", "visit load house", r"visit load: \{\}")
    expect("what the clipboard is", r"visit the end: \{.*clipboard=.*end=done, .*kind=load", start)
    start, _ = try_it("Java pastes", "visit paste", r"visit paste: \{\}")
    expect("the end of the paste", r"visit the end: \{.*end=done, .*kind=paste", start)
    try_it("a field nobody knows", "visit wrong", "visit wrong: .*the field colour")


def main():
    pairs = sys.argv[1:] or PAIRS
    if unknown := set(pairs) - set(PAIRS):
        sys.exit(f"{', '.join(unknown)}?\n{__doc__}")
    server_program()
    if not os.environ.get("SKIP_BUILD"):
        for plugin in (".", "examples/arena"):
            subprocess.run([ROOT / "scripts/package.sh"], check=True, env=os.environ | {"PLUGIN": plugin})
    tester = build_tester()
    visitor = java.plugin(ROOT / "examples/arena/java") if java.is_there() else None
    if not visitor:
        report("without JAVA_HOME there is no plugin in Java")
    failed = {pair: ["it did not come to its end"] for pair in pairs}

    def one(pair):
        try:
            server = Trial(pair, tester, visitor)
            trial(server, tester)
            failed[pair] = server.failed
        except SystemExit as end:
            failed[pair] = [str(end)]

    threads = [threading.Thread(target=one, args=(pair,)) for pair in pairs]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    for pair in pairs:
        report(f"{pair}:", "; ".join(failed[pair]) or "everything works")
    if any(failed.values()):
        sys.exit(1)


if __name__ == "__main__":
    main()
