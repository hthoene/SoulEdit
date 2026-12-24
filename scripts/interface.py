#!/usr/bin/env python3
"""The interface for other plugins (docs/api.md) between real plugins on real servers: SoulEdit, and
the example Arena, which uses it, each as native and as WASM build, and a plugin in Java.

usage: interface.py [native-native | wasm-native | native-wasm | wasm-wasm]...

The first word is the build of SoulEdit, the second that of Arena. All of them run side by side if
none is named. Builds the packages first; SKIP_BUILD=1 uses those in dist/. SERVER and LAYER are
those of server.py. OPENBUKKIT names the folder `build/dist` of a built Open Bukkit Layer, without
which there is no Java, and JAVA_HOME a JDK it runs on. By starting the servers you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import hashlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading
import time
import urllib.request
import zipfile

from project import ROOT, TARGET
from server import CACHE, Server, build_tester, server_program

PAIRS = ["native-native", "wasm-native", "native-wasm", "wasm-wasm"]
JAVA_SOURCES = ROOT / "examples/arena/java"
# What the plugin in Java is compiled against, out of the list the layer brings along.
NEEDED = re.compile(r"io\.papermc\.paper:paper-api|net\.kyori:")
JARS = "https://repo.papermc.io/repository/maven-public"
# The blocks of the arena, and of what `high=319` makes of it.
ALL = 16 * 16 * 10
HUGE = 256 * 256 * 250


def report(*words):
    print(*words, flush=True)


def java_libraries(layer):
    """The interfaces the layer has, downloaded once and checked."""
    with zipfile.ZipFile(layer / "plugins/openbukkit/openbukkit.jar") as package:
        listed = package.read("libraries.txt").decode().splitlines()
    CACHE.mkdir(parents=True, exist_ok=True)
    for group, name, version, sha256 in (re.split("[: ]", l)[:4] for l in listed if NEEDED.match(l)):
        file = CACHE / f"{name}-{version}.jar"
        if not file.exists():
            url = f"{JARS}/{group.replace('.', '/')}/{name}/{version}/{file.name}"
            with urllib.request.urlopen(url) as answer:
                content = answer.read()
            if hashlib.sha256(content).hexdigest() != sha256:
                sys.exit(f"{url}: another SHA-256 than expected")
            file.write_bytes(content)
        yield str(file)


def java_plugin(layer):
    """Compiles the plugin in Java, with the library of the layer in its jar."""
    library = next(layer.glob("openbukkit-plugin-apis-*.jar"))
    path = os.pathsep.join([str(library), *java_libraries(layer)])
    out = TARGET / "java"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    javac = pathlib.Path(os.environ["JAVA_HOME"]) / "bin/javac"
    subprocess.run(
        [javac, "--release", "21", "-nowarn", "-proc:none", "-cp", path, "-d", out,
         JAVA_SOURCES / "ArenaVisitor.java"], check=True,
    )  # fmt: skip
    jar = TARGET / "ArenaVisitor.jar"
    with zipfile.ZipFile(jar, "w") as package, zipfile.ZipFile(library) as shared:
        package.write(JAVA_SOURCES / "plugin.yml", "plugin.yml")
        for file in out.rglob("*.class"):
            package.write(file, file.relative_to(out))
        for name in shared.namelist():
            if name.endswith(".class"):
                package.writestr(name, shared.read(name))
    return jar


class Trial(Server):
    """A server with both plugins, and what has gone wrong on it."""

    def __init__(self, pair, tester, visitor):
        self.pair, self.failed = pair, []
        ours, self.arena_wasm = (build == "wasm" for build in pair.split("-"))
        also = [("plugins/wasm", ROOT / "dist/arena.wasm") if self.arena_wasm else ("plugins", ROOT / "dist/arena.soul")]
        self.has_java = bool(visitor) and pair == "native-native"
        if self.has_java:
            also += [("plugins", pathlib.Path(os.environ["OPENBUKKIT"]) / "plugins/openbukkit"), ("plugins", visitor)]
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
        return self.expect(what, f"the end of {name}: {end}", start, seconds)

    def does(self, what, command, end):
        self.ends(what, self.order(what, command), end)

    def turn(self, plugin, on):
        start = len(self.lines)
        self.say(f"soulshale plugins {'enable' if on else 'disable'} {plugin}")
        word = "(turned )?on|enabled" if on else "(turned )?off|disabled"
        self.expect(f"{plugin} is {'on' if on else 'off'}", rf"(?i){plugin}.* (is )?({word})", start)
        return start

    def settings(self, *changes):
        """Changes settings of SoulEdit and has it read them."""
        file = next((self.folder / "plugins").rglob("souledit/config.toml"))
        before, api = file.read_text().split("\n[api]\n")
        for old, new in changes:
            if old not in api:
                sys.exit(f"{file} has no line {old}")
            api = api.replace(old, new, 1)
        file.write_text(f"{before}\n[api]\n{api}")
        self.try_it("settings are read again", "souledit reload", "(?i)up to date|settings|read")


def trial(server, tester):
    try_it, order, ends, does = server.try_it, server.order, server.ends, server.does
    try_it("a pattern", "arena check 50%stone,dirt", "arena Check: it can be read")
    try_it("no pattern", "arena check stone,nonsense", "SoulEdit refuses, unreadable: the pattern cannot be read")
    if server.arena_wasm:
        try_it("without the grant", "arena fill stone", "arena Fill: .*(?i:denied|grant)")
        try_it("the grant", "wasm grant arena plugins.call.souledit", "arena may call every function of souledit")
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
    reloads(server)
    operator(server)
    if server.has_java:
        java(server)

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
    problems = [l for l in server.lines if re.search(r"panick|crashed|ERROR", l) and "WrongPhase" not in l]
    if problems:
        server.failed.append("no crash")
        report("FAILED", f"{server.pair}:", *problems)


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
    server.say("op Builder")
    heard = len(builder.heard)
    does("their limit", "fill sand player=Builder limit=7 tell=true", "set limit, 7 changed")
    builder.wait_for("chat", heard)
    builder.do("//undo")
    server.ask("execute if entity Builder", "Test")
    until(server, "the undo of the player", (0, 70, 0), "stone")
    server.try_it("a selection", "arena select Builder", "Select: nothing before, done: true")
    try_it("it is set", "arena select Builder", "Select: cuboid minecraft:overworld 0,70,0 15,79,15 before")
    start, long = server.order("who leaves during the edit", "fill 50%stone,50%dirt high=100 player=Builder")
    builder.leave()
    server.ends("goes on without them", (start, long), "set done, ")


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
    server.settings(('denied-plugins = ["arena"]', "denied-plugins = []"), ("max-open-orders = 64", "max-open-orders = 1"),
                    ("max-changed-blocks = 50", "max-changed-blocks = -1"), ("log-changes = true", "log-changes = false"))  # fmt: skip
    long = server.order("the only order", "fill 50%stone,50%dirt high=319")
    server.try_it("one too many", "arena fill stone", "SoulEdit refuses, limit: 1 orders are open")
    server.try_it("ending it", "arena cancel", "Cancel: ")
    server.ends("ended", long, "set cancelled")
    server.settings(("max-open-orders = 1", "max-open-orders = 64"))


def java(server):
    try_it, expect = server.try_it, server.expect
    try_it("Java asks", "visit check stone,nonsense", r"visit check: \{.*refused=unreadable")
    start, _ = try_it("Java orders", "visit fill sponge", r"visit fill: \{\}")
    expect("Java hears the end", rf"visit the end: \{{.*changed={ALL}, .*end=done", start)
    try_it("Java looks", "visit state", r"visit state: \{.*state=ended")
    start, _ = try_it("Java takes it back", "visit undo", r"visit undo: \{\}")
    expect("the end of that", r"visit the end: \{.*end=done, .*kind=undo", start)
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
    layer = os.environ.get("OPENBUKKIT")
    visitor = java_plugin(pathlib.Path(layer)) if layer else None
    if not visitor:
        report("without OPENBUKKIT there is no plugin in Java")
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
