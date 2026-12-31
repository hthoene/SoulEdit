#!/usr/bin/env python3
"""A real Soulshale server with this plugin, in a new world below target/server.

usage: server.py run [--wasm]                     starts it with its console; `stop` ends it
       server.py test [--wasm | --native]         tries both builds, or one, with players
       server.py measure [--wasm] <command>...    tick time and peak memory after each command

Builds the packages first; SKIP_BUILD=1 uses those in dist/. `test` runs up to 16 servers side by side,
fewer on a busy machine and SERVERS=<n> at most; SERVERS=1 is one after the other. The server is the first
release of Soulshale the plugin works with, or the program SERVER names. LAYER names a folder with
the WebAssembly layer to use instead of the one the server fetches; the WASM build needs one newer than 0.1.8. By
starting the server you accept Minecraft's EULA (https://aka.ms/MinecraftEULA). `measure` needs Linux.
"""

import ctypes
import hashlib
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import threading
import time
import traceback
import urllib.request

import scenarios
from project import ID, ROOT, TARGET, VERSION, WASM_WAITS
from side_by_side import claimed, compiled_once, free_port, launched, share_out, unpacked_once

RELEASE = "0.1.0-beta.44"
GAME = "26.4.1"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64-gnu", "a8e07952304140003bd933cfa669ed7bba7b4014f05689c7a1f699df0cb111b3"),
    ("Linux", "aarch64"): ("linux-aarch64-gnu", "f100b0f44065e625f8ad5a722abd6c1702678dd372eae4872c8d47970a299cd2"),
    ("Darwin", "arm64"): ("macos-aarch64", "bbcc8959cbcad26cfc9ce5078b5d829b848e6e759322a004647a21dea25dd5c7"),
    ("Darwin", "x86_64"): ("macos-x86_64", "f62e7510da4ab96a2a273767af102a8a14d63e98c4cd962f1f0152df84f02cc2"),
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
        self.players = []
        self.folder = ROOT / "target/server" / (name or ("wasm" if wasm else "native"))
        claimed(self.folder).close()
        # Everything is new but Minecraft's data, which is unpacked once for all servers.
        shutil.rmtree(self.folder, ignore_errors=True)
        unpacked_once(self.folder, CACHE, GAME)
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
            # Tells of a call that takes longer than the target, and lets old files be upgraded, the
            # generator be used and the backups of the server be read. Beside another plugin nothing is
            # granted: a WASM plugin may not call one that has more rights.
            limits = f"[limits.{ID}]\nsoft-deadline = {SLOW_CALL_MS}\n"
            grants = "" if also else f'[grants]\n{ID} = ["data.upgrade", "worldgen.areas", "backups.read", "trim.delete", "trim.manage"]\n'
            (plugins / "permissions.toml").write_text(limits + grants)
        if probe:
            folder = self.folder / "plugins/probe"
            folder.mkdir()
            shutil.copy(TESTER / "plugin.toml", folder)
            shutil.copy(probe / "libprobe.so", folder)
        self.port = 25565 if console else free_port(CACHE)
        (self.folder / "eula.txt").write_text("eula=true\n")
        properties = f"server-port={self.port}\n{SETTINGS}{SOLID if solid else ''}"
        (self.folder / "server.properties").write_text(properties)
        self.start(console)

    def start(self, console=False):
        """Starts it, again if it has stopped."""
        with compiled_once(self.folder / "plugins/wasm", TARGET / "server/compiled"):
            self.launch(console)

    def launch(self, console):
        self.lines = []
        self.news = threading.Condition()
        debuggable = let_debuggers_in if platform.system() == "Linux" else None
        self.process = launched(self.folder, [server_program()], console, preexec_fn=debuggable)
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

    def ask_loaded(self, command, pattern, seconds=60):
        """The same right after the plugin was switched on: no command works until the session of the
        console is read."""
        loading, until = "session is still being loaded", time.monotonic() + seconds
        while loading in (answer := self.ask(command, f"{pattern}|{loading}")):
            if time.monotonic() > until:
                sys.exit(f"the session of the console is not loaded within {seconds} s")
            time.sleep(0.1)
        return answer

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
        """A player who can use commands. In the WASM build their session takes some ticks to load, and
        the first command of a test is often faster."""
        player = Player(self, tester, name, op or self.wasm)
        self.players.append(player)
        if self.wasm:
            until = time.monotonic() + 20
            # Seldom, or the server throws the player out for spam.
            time.sleep(0.6)
            while not self.is_loaded(player):
                time.sleep(1)
                if time.monotonic() > until:
                    sys.exit(f"the session of {name} is not loaded within 20 s")
            if not op:
                self.ask(f"deop {name}", "operator")
        return player

    def is_loaded(self, player):
        """Whether the player's session is loaded: a command that changes nothing gets another answer."""
        start = len(player.heard)
        player.do("//size")
        until = time.monotonic() + 10
        while time.monotonic() < until:
            for _, words in player.heard[start:]:
                if words[:2] == ["chat", "SoulEdit"]:
                    return "still being loaded" not in " ".join(words)
            time.sleep(0.02)
        return False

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
        """The ticks that began between two times: start (s), length (ms), how long the world's
        thread worked in it, and how long it or the server's thread waited for a processor (ms)."""
        lines = (self.folder / "plugins/probe/ticks").read_text().splitlines()
        rows = [[int(n) for n in line.split()] for line in lines if line.count(" ") == 6]
        return [
            (us / 1e6, length / 1e6, used / 1e6, max(waited, server_waited) / 1e6)
            for us, _, length, used, waited, _, server_waited in rows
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
    """Every check with every build, shared out among servers side by side."""
    tester = build_tester()
    kinds = {"WASM" if wasm else "native": dict(scenarios.CHECKS) for wasm in builds}

    def serve(build, number, checks):
        try_checks(build, number, checks, tester)

    failed = share_out(kinds, serve, TARGET / "server/took.json")
    for build in kinds:
        for name, _, why in scenarios.WAITING:
            print(f"--  {build}: {name}: not tried, {why}", flush=True)
    if failed:
        sys.exit("\n".join(f"FAILED  {build}: {name}: {error}" for build, name, error in failed))


def try_checks(build, number, checks, tester):
    """Tries what `checks` gives on one server, up to the first that fails."""
    wasm = build == "WASM"
    server = Server(wasm, probe=tester, name=f"{build.lower()}-{number}")
    name = "start"
    try:
        # The parts, not the sentence: the console shows only the arguments of a plugin's text.
        version = rf"{re.escape(VERSION)}.*{build}.*Soulshale \S+ for Minecraft \d"
        server.ask_loaded(f"{ID} version", version)
        # Grass below a block that a check puts there would turn to dirt now and then.
        server.ask("gamerule random_tick_speed 0", "random_tick_speed")
        for name, check in checks:
            check(server, tester)
            broken(server)
            print(f"ok  {build}: {name}", flush=True)
        name = "stop"
        if wasm:
            # What the last check has left to do. Layer 0.1.4 reports an error if it is ended meanwhile.
            time.sleep(1)
        seconds = server.stop()
        broken(server)
        print(f"ok  {build}: version, and stopped after {seconds:.1f} s", flush=True)
    except (SystemExit, Exception) as error:
        server.process.kill()
        server.process.wait()
        # The next server empties the folder.
        words = re.sub(r"[^a-z0-9]+", "-", f"{build} {name}".lower()).strip("-")
        kept = TARGET / "server" / f"failed-{words[:50]}.log"
        shutil.copy(server.folder / "console.log", kept)
        with open(kept, "a") as log:
            for player in server.players[-3:]:
                heard = "\n".join(f"{at:.2f} {' '.join(words)[:300]}" for at, words in player.heard[-40:])
                print(f"\nWhat {player.name} heard last:\n{heard}", file=log)
        lines = [str(at.lineno) for at in traceback.extract_tb(error.__traceback__) if at.filename == scenarios.__file__]
        where = f"lines {', '.join(lines)} of scenarios.py" if lines else f"at its {name}" if name in ("start", "stop") else "after it"
        raise SystemExit(f"{error or type(error).__name__}, {where}, see {kept}") from error


def broken(server):
    """Fails if the console has an error."""
    if errors := [line for line in server.lines if re.search(r"ERROR|panicked|crashed", line)]:
        sys.exit("\n".join(errors))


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
        test([w for w in (False, True) if (w == wasm if rest else not (w and WASM_WAITS))])
    else:
        measure(wasm, commands)


if __name__ == "__main__":
    main()
