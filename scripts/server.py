#!/usr/bin/env python3
"""A real Soulshale server with this plugin, in a new world below target/server.

usage: server.py run [--wasm]                     starts it with its console; `stop` ends it
       server.py test [--wasm | --native]         tries both builds, or one, with players
       server.py measure [--wasm] <command>...    tick time and peak memory after each command

Builds the packages first; SKIP_BUILD=1 uses those in dist/. The server is the first
release of Soulshale the plugin works with, or the program SERVER names. LAYER names a folder with
the WebAssembly layer to use instead of the one the server fetches; the WASM build needs 0.1.4. By
starting the server you accept Minecraft's EULA (https://aka.ms/MinecraftEULA). `measure` needs Linux.
"""

import atexit
import ctypes
import hashlib
import os
import pathlib
import platform
import re
import shutil
import socket
import subprocess
import sys
import threading
import time
import traceback
import urllib.request
from concurrent.futures import ThreadPoolExecutor

import scenarios
from project import ID, ROOT, TARGET, VERSION

RELEASE = "0.1.0-beta.39"
GAME = "26.4.1"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64-gnu", "707b0efe4b9279966cfadf1fce92de9132593a3b30dc22ce1ed2e01c07f987d4"),
    ("Linux", "aarch64"): ("linux-aarch64-gnu", "21b9d6bf865629d586b512fb4ef2f5088d69dea4534636105a64588a8a8efd02"),
    ("Darwin", "arm64"): ("macos-aarch64", "ce3de8419a689b6ddeb1e8a738ed69d31c1e0242f2c96eb3e211d862efe16a52"),
    ("Darwin", "x86_64"): ("macos-x86_64", "ff57383f2ddebff1b2331afbdd420784cc4b03f5a9c05d28a0b80f1cc5d271b7"),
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


def server_program():
    """The server of the variable SERVER, or the pinned release, downloaded once and checked."""
    if named := os.environ.get("SERVER"):
        return pathlib.Path(named).resolve(strict=True)
    key = (platform.system(), platform.machine())
    if key not in BUILDS:
        sys.exit(f"no server build for {key}; name a program with SERVER=<path>")
    build, sha256 = BUILDS[key]
    name = f"soulshale-{RELEASE}-mc{GAME}-{build}"
    program = CACHE / name
    if not program.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        url = f"https://github.com/hthoene/soulshale/releases/download/v{RELEASE}%2Bmc{GAME}/{name}"
        print(f"downloading {url}", flush=True)
        with urllib.request.urlopen(url) as answer:
            content = answer.read()
        if hashlib.sha256(content).hexdigest() != sha256:
            sys.exit(f"{name}: the download has another SHA-256 than expected")
        part = program.with_suffix(f".{os.getpid()}")
        part.write_bytes(content)
        part.chmod(0o755)
        part.replace(program)
    return program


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
            place.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(source, place) if source.is_dir() else shutil.copy(source, place)
        if wasm:
            # Tells of a call that takes longer than the target, and lets old files be upgraded.
            limits = f"[limits.{ID}]\nsoft-deadline = {SLOW_CALL_MS}\n"
            (plugins / "permissions.toml").write_text(f'{limits}[grants]\n{ID} = ["data.upgrade"]\n')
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

    def tick(self):
        """The number of the tick that began last. Without the probe as if none were late."""
        path = self.folder / "plugins/probe/ticks"
        if not path.exists():
            return int(time.monotonic() * 20)
        with open(path, "rb") as ticks:
            ticks.seek(max(0, ticks.seek(0, 2) - 400))
            # The last line may be half written.
            lines = ticks.read().rpartition(b"\n")[0].splitlines()
        return int(lines[-1].split()[1]) if lines else 0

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
        """The same as fast as a quick player. The server runs a command after the clicks that came
        in the same tick, and of two clicks in a row of ticks only the first counts. So there are
        always some ticks between them, also while the server lags."""
        for line in lines:
            until = self.server.tick() + 3
            self.do(line)
            time.sleep(0.11)
            deadline = time.monotonic() + 10
            while self.server.tick() < until and time.monotonic() < deadline:
                time.sleep(0.01)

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
            lines = [str(at.lineno) for at in traceback.extract_tb(e.__traceback__)[1:]]
            where = f"lines {', '.join(lines)} of scenarios.py, see {server.folder / 'console.log'}"
            sys.exit(f"FAILED  {build}: {name}: {e}, {where}")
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
