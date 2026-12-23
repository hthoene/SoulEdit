#!/usr/bin/env python3
"""A real Soulshale server with this plugin, in a new world below target/server.

usage: server.py run [--wasm]                     starts it with its console; `stop` ends it
       server.py test                             loads both builds and asks each for its version
       server.py measure [--wasm] <command>...    tick time and peak memory after each command

Builds the packages first; SKIP_BUILD=1 uses those in dist/. By starting the server you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA). `measure` needs Linux.
"""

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
import urllib.request

from project import ID, ROOT, VERSION

RELEASE = "0.1.0-beta.37"
GAME = "26.4.1"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64-gnu", "1c89b55b904649b6e1d160b6be7161126d87b208adec51a63cdd19e04cc08d07"),
    ("Linux", "aarch64"): ("linux-aarch64-gnu", "93605025e48b80b645493877165017e8bda3067b419289570ae265ff8ca82e9e"),
    ("Darwin", "arm64"): ("macos-aarch64", "f8fe2aa81c0c3d17a5dfa1fe5e606b31776c77caf7825bc8b212df9f2880ee41"),
    ("Darwin", "x86_64"): ("macos-x86_64", "9d3f91f9381fcc69be8f90be861d65f921322d9ba568ed1acb31fffeb10c02ac"),
}
SETTINGS = """online-mode=false
level-type=minecraft\\:flat
level-seed=1
gamemode=creative
allow-flight=true
spawn-protection=0
spawn-monsters=false
max-tick-time=-1
pause-when-empty-seconds=-1
"""
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "soulshale-plugin-tools"
START_SECONDS = 120
STOP_SECONDS = 60


def server_program():
    """The pinned release, downloaded once and checked."""
    key = (platform.system(), platform.machine())
    if key not in BUILDS:
        sys.exit(f"no server build for {key}")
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


class Server:
    """A running server; its console output is kept in console.log and in `lines`."""

    def __init__(self, wasm, console=False):
        kind = "wasm" if wasm else "native"
        self.folder = ROOT / "target/server" / kind
        # Minecraft's data stays unpacked for the next start, everything else is new.
        for entry in self.folder.glob("*"):
            if entry.name != "cache":
                shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
        plugins = self.folder / "plugins" / "wasm" if wasm else self.folder / "plugins"
        plugins.mkdir(parents=True)
        shutil.copy(ROOT / "dist" / f"{ID}.{'wasm' if wasm else 'soul'}", plugins)
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            port = 25565 if console else free.getsockname()[1]
        (self.folder / "eula.txt").write_text("eula=true\n")
        (self.folder / "server.properties").write_text(f"server-port={port}\n{SETTINGS}")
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
        )
        if not console:
            threading.Thread(target=self.read, daemon=True).start()
            self.wait_for(r"Done \(", START_SECONDS)

    def read(self):
        with open(self.folder / "console.log", "w") as log:
            for line in self.process.stdout:
                line = re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())
                print(line, file=log, flush=True)
                with self.news:
                    self.lines.append(line)
                    self.news.notify_all()

    def wait_for(self, pattern, seconds, start=0):
        """The first line from `start` on that matches."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        with self.news:
            if self.news.wait_for(find, seconds):
                return find()
        self.process.kill()
        tail = "\n".join(self.lines[-30:])
        sys.exit(f"no line like {pattern!r} within {seconds} s:\n{tail}")

    def ask(self, command, pattern, seconds=10):
        start = len(self.lines)
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()
        return self.wait_for(pattern, seconds, start)

    def stop(self):
        self.process.stdin.write("stop\n")
        self.process.stdin.flush()
        try:
            code = self.process.wait(STOP_SECONDS)
        except subprocess.TimeoutExpired:
            self.process.kill()
            sys.exit(f"the server did not stop within {STOP_SECONDS} s")
        if code:
            sys.exit(f"the server ended with {code}, see {self.folder / 'console.log'}")

    def memory_mb(self, field):
        status = pathlib.Path(f"/proc/{self.process.pid}/status").read_text()
        return int(re.search(rf"{field}:\s+(\d+)", status)[1]) // 1024

    def reset_peak(self):
        pathlib.Path(f"/proc/{self.process.pid}/clear_refs").write_text("5")


def test():
    for wasm in (False, True):
        build = "WASM" if wasm else "native"
        server = Server(wasm)
        # The parts, not the sentence: the console shows only the arguments of a plugin's text.
        parts = [VERSION, build, f"Soulshale {RELEASE} for Minecraft {GAME}"]
        answer = ".*".join(re.escape(part) for part in parts)
        print("ok ", server.ask(f"{ID} version", answer))
        server.stop()


def measure(wasm, commands):
    server = Server(wasm)
    for command in commands:
        server.reset_peak()
        before = server.memory_mb("VmRSS")
        start = len(server.lines)
        server.process.stdin.write(command + "\n")
        server.process.stdin.flush()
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
            commands = [a for a in rest if a != "--wasm"]
        case _:
            sys.exit(__doc__)
    if not os.environ.get("SKIP_BUILD"):
        only = [] if mode == "test" else ["--wasm" if wasm else "--native"]
        subprocess.run([ROOT / "scripts/package.sh", *only], check=True)
    if mode == "run":
        Server(wasm, console=True).process.wait()
    elif mode == "test":
        test()
    else:
        measure(wasm, commands)


if __name__ == "__main__":
    main()
