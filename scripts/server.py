#!/usr/bin/env python3
"""A real Soulshale server with this plugin, in a new world below target/server.

usage: server.py run [--wasm]                     starts it with its console; `stop` ends it
       server.py test [--wasm | --native]         tries both builds, or one, with players
       server.py measure [--wasm] <command>...    tick time and peak memory after each command

Builds the packages first; SKIP_BUILD=1 uses those in dist/. The server is the newest build of
Soulshale's branch `dev`, or the program SERVER names. LAYER names a folder with the WebAssembly
layer to use instead of the one the server fetches; the WASM build needs 0.1.4. By starting the
server you accept Minecraft's EULA (https://aka.ms/MinecraftEULA). `measure` needs Linux.
"""

import atexit
import ctypes
import functools
import hashlib
import io
import json
import os
import pathlib
import platform
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import threading
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor

import scenarios
from project import ID, ROOT, TARGET, VERSION

# The commit of Soulshale the plugin needs. Until a release has it, the newest build of the branch
# `dev` runs the tests; only the last ten of those are kept, so none can be named here.
NEEDS = "7a8447e8f5bc4f8fd92e5cc7609e2dc8c89b0de4"
GITHUB = "https://api.github.com/repos/hthoene/soulshale"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64", "soulshale-gnu"),
    ("Darwin", "arm64"): ("macos-aarch64", "soulshale"),
    ("Darwin", "x86_64"): ("macos-x86_64", "soulshale"),
}
SETTINGS = """online-mode=false
level-type=minecraft\\:flat
level-seed=1
gamemode=creative
allow-flight=true
spawn-protection=0
difficulty=peaceful
max-tick-time=-1
pause-when-empty-seconds=-1
"""
SOLID = """generator-settings={"biome"\\:"minecraft\\:plains","layers"\\:[\
{"block"\\:"minecraft\\:bedrock","height"\\:1},{"block"\\:"minecraft\\:stone","height"\\:380}]}
"""
# A call of the WASM build into the plugin that takes longer is reported by its layer.
SLOW_CALL_MS = 25
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "soulshale-plugin-tools"
START_SECONDS = 120
# After a huge edit the server has light to compute before it can stop.
STOP_SECONDS = 180
TESTER = ROOT / "scripts/tester"


def fetch(url):
    with urllib.request.urlopen(url) as answer:
        return answer.read()


def ask_github(path):
    """GitHub answers 60 questions per hour and address, more with the token in GITHUB_TOKEN or GH_TOKEN."""
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    try:
        return json.loads(fetch(urllib.request.Request(f"{GITHUB}/{path}", headers=headers)))
    except urllib.error.URLError as error:
        sys.exit(f"GitHub does not say which server builds there are ({error}); name a program with SERVER=<path>")


@functools.cache
def server_program():
    """The server of the variable SERVER, or a build that has NEEDS, downloaded once and checked."""
    if named := os.environ.get("SERVER"):
        return pathlib.Path(named).resolve(strict=True)
    key = (platform.system(), platform.machine())
    if key not in BUILDS:
        sys.exit(f"no server build for {key}; name a program with SERVER=<path>")
    build, inside = BUILDS[key]
    if cached := sorted(CACHE.glob(f"soulshale-{NEEDS[:9]}-dev-*-{build}")):
        return cached[-1]
    releases = ask_github("releases?per_page=30")
    newest = max((r for r in releases if r["tag_name"].startswith("dev-")), key=lambda r: r["tag_name"])
    tag = newest["tag_name"]
    compared = ask_github(f"compare/{NEEDS}...{newest['target_commitish']}?per_page=1")
    if compared["status"] not in ("ahead", "identical"):
        sys.exit(
            f"the newest build of Soulshale, {tag}, does not have {NEEDS[:9]} yet, which {ID} needs. There is a"
            " new one twice a day; until then name a program with SERVER=<path>"
        )
    asset = next(a for a in newest["assets"] if a["name"] == f"soulshale-{build}.tar.xz")
    print(f"downloading {asset['browser_download_url']}", flush=True)
    content = fetch(asset["browser_download_url"])
    if f"sha256:{hashlib.sha256(content).hexdigest()}" != asset["digest"]:
        sys.exit(f"{asset['name']} of {tag}: the download has another SHA-256 than expected")
    with tarfile.open(fileobj=io.BytesIO(content)) as archive:
        member = next(m for m in archive if m.isfile() and pathlib.PurePath(m.name).name == inside)
        program = archive.extractfile(member).read()
    CACHE.mkdir(parents=True, exist_ok=True)
    kept = CACHE / f"soulshale-{NEEDS[:9]}-{tag}-{build}"
    part = kept.with_name(f"part-{os.getpid()}")
    part.write_bytes(program)
    part.chmod(0o755)
    part.replace(kept)
    return kept


def let_debuggers_in():
    """Lets gdb attach to this process, which Linux otherwise allows to its parent only."""
    pr_set_ptracer, anyone = 0x59616D61, ctypes.c_ulong(-1)
    ctypes.CDLL(None).prctl(pr_set_ptracer, anyone, 0, 0, 0)


def build_tester():
    """The player and the probe: the folder they are in."""
    target = TARGET / "tester"
    build = f"cargo build --quiet --locked --manifest-path {TESTER}/Cargo.toml --target-dir {target}"
    subprocess.run(["bash", "-c", f". {ROOT}/scripts/env.sh && {build}"], check=True)
    return target / "debug"


class Server:
    """A running server; its console output is kept in console.log and in `lines`.

    `settings` are values for config.toml, given as `section.key`; a wrong one ends the script. With
    `probe`, `ticks()` knows every tick and `/probe` uses the plugin as another one does. `package` is the plugin to use instead of the one in dist/,
    None for a server without it. A `solid` world is stone up to near its top, so that edits below
    change no light. `also` are more plugins, each with the folder it belongs into; with them the
    server needs a `name` of its own.
    """

    def __init__(
        self, wasm, console=False, settings=None, probe=None, package="", solid=False, also=(), name=None
    ):
        self.wasm = wasm
        self.folder = ROOT / "target/server" / (name or ("wasm" if wasm else "native"))
        # Minecraft's data stays unpacked for the next start, everything else is new.
        for entry in self.folder.glob("*"):
            if entry.name != "cache":
                shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
        plugins = self.folder / "plugins" / "wasm" if wasm else self.folder / "plugins"
        (plugins / ID).mkdir(parents=True)
        if package is not None:
            name = f"{ID}.{'wasm' if wasm else 'soul'}"
            shutil.copy(package or ROOT / "dist" / name, plugins / name)
        if settings:
            # The rest has its defaults.
            lines = [f"{path} = {value}\n" for path, value in settings.items()]
            (plugins / ID / "config.toml").write_text("".join(lines))
        if wasm or any(folder == "plugins/wasm" for folder, _ in also):
            if layer := os.environ.get("LAYER"):
                shutil.copytree(layer, self.folder / "plugins/wasm", dirs_exist_ok=True)
        for folder, source in also:
            place = self.folder / folder / source.name
            shutil.copytree(source, place) if source.is_dir() else shutil.copy(source, place)
        if wasm:
            # Tells of a call that takes longer than the target.
            (plugins / "permissions.toml").write_text(f"[limits.{ID}]\nsoft-deadline = {SLOW_CALL_MS}\n")
        if probe:
            folder = self.folder / "plugins/probe"
            folder.mkdir()
            shutil.copy(TESTER / "plugin.toml", folder)
            shutil.copy(probe / "libprobe.so", folder)
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            self.port = 25565 if console else free.getsockname()[1]
        (self.folder / "eula.txt").write_text("eula=true\n")
        properties = f"server-port={self.port}\n{SETTINGS}{SOLID if solid else ''}"
        (self.folder / "server.properties").write_text(properties)
        self.start(console)

    def start(self, console=False):
        """Starts it, again if it has stopped."""
        self.lines = []
        self.news = threading.Condition()
        self.process = subprocess.Popen(
            [server_program()],
            cwd=self.folder,
            stdin=None if console else subprocess.PIPE,
            stdout=None if console else subprocess.PIPE,
            stderr=None if console else subprocess.STDOUT,
            text=True,
            errors="replace",
            preexec_fn=let_debuggers_in if platform.system() == "Linux" else None,
        )
        atexit.register(self.process.kill)
        if not console:
            threading.Thread(target=self.read, daemon=True).start()
            self.wait_for(r"Done \(", START_SECONDS)
            if wrong := [line for line in self.lines if re.search(r"config\.toml:\d+: ", line)]:
                sys.exit("\n".join(wrong))

    def read(self):
        with open(self.folder / "console.log", "a") as log:
            for line in self.process.stdout:
                line = re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())
                print(line, file=log, flush=True)
                with self.news:
                    self.lines.append(line)
                    self.news.notify_all()
        self.process.wait()
        with self.news:
            self.news.notify_all()

    def wait_for(self, pattern, seconds, start=0):
        """The first line from `start` on that matches."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        with self.news:
            self.news.wait_for(lambda: find() or self.process.poll() is not None, seconds)
            if found := find():
                return found
        code = self.process.poll()
        self.process.kill()
        tail = "\n".join(self.lines[-30:])
        ended = "" if code is None else f"; the server ended with {code}"
        sys.exit(f"no line like {pattern!r} within {seconds} s{ended}:\n{tail}")

    def say(self, command):
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()

    def ask(self, command, pattern, seconds=10):
        start = len(self.lines)
        self.say(command)
        return self.wait_for(pattern, seconds, start)

    def stop(self):
        """Stops it; the seconds that took. If it hangs, what its threads do is kept."""
        start = time.monotonic()
        self.say("stop")
        try:
            code = self.process.wait(STOP_SECONDS)
        except subprocess.TimeoutExpired:
            kept = self.keep_stacks()
            self.process.kill()
            sys.exit(f"the server did not stop within {STOP_SECONDS} s, see {kept}")
        if code:
            sys.exit(f"the server ended with {code}, see {self.folder / 'console.log'}")
        return time.monotonic() - start

    def keep_stacks(self):
        """The stacks of all threads and the console, in a folder that no later start empties."""
        folder = TARGET / "server" / time.strftime("hang-%Y%m%d-%H%M%S")
        folder.mkdir(parents=True)
        shutil.copy(self.folder / "console.log", folder)
        threads = pathlib.Path(f"/proc/{self.process.pid}/task").glob("*")
        states = [f"{t.name} {(t / 'stat').read_text()}" for t in threads]
        (folder / "threads").write_text("".join(states))
        if shutil.which("gdb"):
            gdb = ["gdb", "-p", str(self.process.pid), "-batch", "-ex", "thread apply all bt"]
            for name in ("stacks", "stacks-later"):
                with open(folder / name, "w") as stacks:
                    subprocess.run(gdb, stdout=stacks, stderr=subprocess.STDOUT)
                time.sleep(5)
        return folder

    def join(self, tester, name="Tester", op=True):
        return Player(self, tester, name, op)

    def is_block(self, at, block):
        """Whether the block is there now."""
        x, y, z = at
        answer = self.ask(f"execute if block {x} {y} {z} {block}", r"Test (passed|failed)")
        return "passed" in answer

    def ticks(self, start, end):
        """The ticks that began between two times: start (s), length (ms), and what the world's
        thread used of a processor and waited for one meanwhile (ms)."""
        lines = (self.folder / "plugins/probe/ticks").read_text().splitlines()
        rows = [[int(n) for n in line.split()] for line in lines if line.count(" ") == 5]
        return [
            (us / 1e6, following[2] / 1e6, (following[3] - used) / 1e6, (following[4] - waited) / 1e6)
            for (us, _, _, used, waited, _), following in zip(rows, rows[1:])
            if start <= us / 1e6 <= end
        ]

    def memory_mb(self, field):
        status = pathlib.Path(f"/proc/{self.process.pid}/status").read_text()
        found = re.search(rf"{field}:\s+(\d+)", status)
        assert found, f"the server is gone, it ended with {self.process.wait()}"
        return int(found[1]) // 1024

    def reset_peak(self):
        pathlib.Path(f"/proc/{self.process.pid}/clear_refs").write_text("5")


class Player:
    """A player on a server. `heard` holds what the server sent: time (s) and words."""

    def __init__(self, server, tester, name, op):
        self.server = server
        self.name = name
        self.heard = []
        self.process = subprocess.Popen(
            [tester / "player", str(server.port), name],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )
        threading.Thread(target=self.read, daemon=True).start()
        self.wait_for("at")
        if op:
            server.ask(f"op {name}", "operator")

    def read(self):
        for line in self.process.stdout:
            us, *words = line.split()
            self.heard.append((int(us) / 1e6, words))

    def wait_for(self, kind, start=0, seconds=20):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            for _, words in self.heard[start:]:
                if words[0] == kind:
                    return words[1:]
            time.sleep(0.02)
        sys.exit(f"{self.name} got no {kind!r} within {seconds} s; last: {self.heard[-10:]}")

    def do(self, *lines):
        self.process.stdin.writelines(line + "\n" for line in lines)
        self.process.stdin.flush()

    def slowly(self, *lines):
        """The same as fast as a quick player: the server runs a command after the clicks that
        came in the same tick."""
        for line in lines:
            self.do(line)
            time.sleep(0.11)

    def go(self, x, y, z):
        start = len(self.heard)
        self.server.say(f"tp {self.name} {x} {y} {z}")
        self.wait_for("at", start)

    def give(self, slot, item):
        self.server.ask(f"item replace entity {self.name} {slot} with {item}", "Replaced")

    def bytes(self):
        """How much the server sent so far, compressed."""
        start = len(self.heard)
        self.do("bytes")
        return int(self.wait_for("bytes", start)[0])

    def leave(self):
        self.process.stdin.close()
        self.process.wait(10)


def test(builds):
    """The builds side by side, each on a server of its own."""
    tester = build_tester()
    with ThreadPoolExecutor() as pool:
        for done in [pool.submit(try_build, wasm, tester) for wasm in builds]:
            done.result()


def try_build(wasm, tester):
    build = "WASM" if wasm else "native"
    server = Server(wasm, probe=tester)
    # The parts, not the sentence: the console shows only the arguments of a plugin's text.
    server.ask(f"{ID} version", rf"{re.escape(VERSION)}.*{build}.*Soulshale \S+ for Minecraft \d")
    print(f"ok  {build}: version", flush=True)
    # Grass below a block that a check puts there would turn to dirt now and then.
    server.ask("gamerule random_tick_speed 0", "random_tick_speed")
    for name, check in scenarios.CHECKS:
        try:
            check(server, tester)
        except AssertionError as e:
            sys.exit(f"FAILED  {build}: {name}: {e}, see {server.folder / 'console.log'}")
        print(f"ok  {build}: {name}", flush=True)
    for name, _, why in scenarios.WAITING:
        print(f"--  {build}: {name}: not tried, {why}", flush=True)
    if broken := [l for l in server.lines if re.search(r"ERROR|panicked|crashed", l)]:
        sys.exit("\n".join(broken))
    print(f"ok  {build}: stopped after {server.stop():.1f} s", flush=True)


def measure(wasm, commands):
    server = Server(wasm)
    for command in commands:
        server.reset_peak()
        before = server.memory_mb("VmRSS")
        start = len(server.lines)
        server.say(command)
        # `tick query` covers the last 100 ticks, so they shall all be ticks after the command.
        time.sleep(5.5)
        for line in server.lines[start:]:
            print("   ", line)
        ticks = server.ask("tick query", r"[Pp]ercentiles")
        print(f"{command}: {ticks.split(': ', 1)[1]}")
        print(f"{command}: peak memory {server.memory_mb('VmHWM')} MiB, {before} MiB before", flush=True)
    server.stop()


def main():
    match sys.argv[1:]:
        case ["run" | "test" | "measure" as mode, *rest]:
            wasm = "--wasm" in rest
            commands = [a for a in rest if a not in ("--wasm", "--native")]
        case _:
            sys.exit(__doc__)
    # Once for all that start side by side, and before the build takes its time.
    server_program()
    if not os.environ.get("SKIP_BUILD"):
        both = mode == "test" and len(sys.argv) == 2
        only = [] if both else ["--wasm" if wasm else "--native"]
        subprocess.run([ROOT / "scripts/package.sh", *only], check=True)
    if mode == "run":
        Server(wasm, console=True).process.wait()
    elif mode == "test":
        test([w for w in (False, True) if not rest or w == wasm])
    else:
        measure(wasm, commands)


if __name__ == "__main__":
    main()
