#!/usr/bin/env python3
"""Speed, tick time and memory of the plugin on a real server, against the targets.

usage: bench.py [--wasm] [--repeat <n>] [--package <file>] [<run>...]

Without a run all of them (scripts/scenarios.py), each three times on a new server. Prints a table
with the median and the range, and keeps every value with its conditions in target/bench/. Linux only.
Builds the package first; SKIP_BUILD=1 uses the one in dist/. By starting the server you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import argparse
import json
import os
import pathlib
import platform
import re
import statistics
import subprocess
import time

import scenarios
from project import ID, ROOT, TARGET, run
from scenarios import share
from server import SLOW_CALL_MS, STOP_SECONDS, Server, build_tester, server_program

# So often a second the threads are looked at to see whether work is left.
LOOKS = 10


class Edit:
    """What a server did during an action."""

    def __init__(self, answer, cpu, peak, ticks):
        self.answer, self.cpu, self.peak = answer, cpu, peak
        lengths = sorted(length for _, length, _, _ in ticks) or [0]
        work = [used for _, _, used, _ in ticks] or [0]
        self.tick_mean = statistics.fmean(lengths)
        self.tick_p95 = share(lengths, 0.95)
        self.tick_max = lengths[-1]
        self.work_mean = statistics.fmean(work)
        self.work_max = max(work)


class Measured(Server):
    """A server whose use of the processor and of memory is known."""

    def cpu_seconds(self):
        stat = pathlib.Path(f"/proc/{self.process.pid}/stat").read_text()
        user, system = stat.rsplit(")", 1)[1].split()[11:13]
        return (int(user) + int(system)) / os.sysconf("SC_CLK_TCK")

    def busy(self):
        """Whether a background thread has work, even if the machine gives it no time."""
        for thread in pathlib.Path(f"/proc/{self.process.pid}/task").glob("*"):
            try:
                name, rest = (thread / "stat").read_text().split("(", 1)[1].rsplit(")", 1)
            except (FileNotFoundError, ProcessLookupError):
                continue
            if rest.split()[0] in "RD" and not re.match("World|Server|tick", name):
                return True
        return False

    def settle(self, seconds=300):
        """Waits until nothing is left to do in the background, at most so long; how long it was."""
        start = last = time.monotonic()
        while (now := time.monotonic()) - last < 1.5 and now - start < seconds:
            if self.busy():
                last = now
            time.sleep(1 / LOOKS)
        return last - start

    def measure(self, action, wait=True):
        """What the action costs, with the light computed after it unless told not to `wait`."""
        self.reset_peak()
        memory, cpu = self.memory_mb("VmRSS"), self.cpu_seconds()
        start = time.time()
        answer = action()
        end = time.time()
        if wait:
            self.settle()
        cpu, peak = self.cpu_seconds() - cpu, self.memory_mb("VmHWM") - memory
        return Edit(answer, cpu, peak, self.ticks(start, end))


class Bench:
    def __init__(self, wasm, package):
        self.wasm = wasm
        self.package = package
        self.tester = build_tester()
        self.values = {}
        self.warnings = []
        self.failed = []
        self.last = None

    def server(self, probe=False, settings=None, package="", solid=False):
        package = self.package if package == "" else package
        probe = self.tester if probe else None
        self.last = Measured(
            self.wasm, settings=settings, probe=probe, package=package, solid=solid
        )
        return self.last

    def discard(self):
        """Ends the server without saving its world, which nobody needs any more."""
        if self.last:
            self.last.process.kill()
            self.last.process.wait()

    def stop(self, when):
        """Stops the server and records how long that took. One that hangs counts with the whole
        time it had, and the runs go on."""
        try:
            seconds = self.last.stop()
        except SystemExit as hang:
            print(f"    {hang}", flush=True)
            self.warnings.append(str(hang))
            seconds = STOP_SECONDS
        self.record("stop", when, seconds)

    def record(self, target, what, value):
        self.values.setdefault((target, what), []).append(value)
        print(f"    {target}  {what}: {value:.4g}", flush=True)


def conditions():
    some = re.search(r"avg60=([\d.]+)", pathlib.Path("/proc/pressure/cpu").read_text())
    return {"load": os.getloadavg()[0], "waiting for a processor, % of the time": float(some[1])}


def limit_of(target, what):
    for (name, ending), limit in scenarios.TARGETS.items():
        if name == target and what.endswith(ending):
            return limit
    return None


def table(values):
    print(f"\n{'':10} {'':52} {'median':>9} {'range':>19} {'target':>7}")
    missed = []
    for (target, what), found in sorted(values.items(), key=lambda item: item[0][0]):
        median, limit = statistics.median(found), limit_of(target, what)
        verdict = "" if limit is None else "ok" if median <= limit else "MISSED"
        if verdict == "MISSED":
            missed.append(f"{target} {what}")
        unit = max((e for e in scenarios.UNITS if what.endswith(e)), key=len, default="")
        unit = scenarios.UNITS.get(unit, "")
        spread = f"{min(found):.4g} to {max(found):.4g}"
        most = "" if limit is None else f"{limit}"
        mark = " *" if target in scenarios.PROVISIONAL else ""
        print(f"{target:10} {what:52} {median:9.4g} {spread:>19} {most:>7} {unit:4}{verdict}{mark}")
    print("* provisional: depends on the write path of the server")
    for target, what, package in scenarios.OPEN:
        print(f"open: {target}, {what} (work package {package})")
    print(f"missed: {', '.join(missed) or 'none'}")


def measure(bench, options, around):
    for name in options.runs or scenarios.RUNS:
        for number in range(1, options.repeat + 1):
            before = conditions()
            print(f"{name} {number}/{options.repeat}, load {before['load']:.0f}", flush=True)
            start = time.monotonic()
            try:
                scenarios.RUNS[name](bench)
            except (AssertionError, SystemExit) as failure:
                bench.failed.append(f"{name}: {failure}")
                print(f"    FAILED: {failure}", flush=True)
                bench.discard()
            slow = [l for l in bench.last.lines if re.search(r"ERROR|WARN.*(longer|slow|ms)", l)]
            bench.warnings += slow
            print("\n".join(f"    {line}" for line in slow[:5]), flush=True)
            around.append(
                {
                    "run": name,
                    "seconds": time.monotonic() - start,
                    "before": before,
                    "after": conditions(),
                }
            )


def keep(bench, options, around):
    if not around:
        return
    table(bench.values)
    print("\n".join(f"FAILED {failure}" for failure in bench.failed))
    folder = TARGET / "bench"
    folder.mkdir(parents=True, exist_ok=True)
    file = folder / f"{time.strftime('%Y%m%d-%H%M%S')}-{'wasm' if options.wasm else 'native'}.json"
    kept = {
        "commit": run("git", "describe", "--always", "--dirty").strip(),
        "plugin": ID,
        "server": server_program().name,
        "system": f"{platform.machine()}, {os.cpu_count()} processors",
        "runs": around,
        "slow calls": f"above {SLOW_CALL_MS} ms are reported by the WASM layer",
        "failed": bench.failed,
        "log": bench.warnings,
        "values": [
            {"target": target, "what": what, "values": found}
            for (target, what), found in bench.values.items()
        ],
    }
    file.write_text(json.dumps(kept, indent=1))
    loads = [around[n][when]["load"] for n in range(len(around)) for when in ("before", "after")]
    print(f"load {min(loads):.0f} to {max(loads):.0f}; every value: {file.relative_to(ROOT)}")


def main():
    parser = argparse.ArgumentParser(usage=__doc__.split("\n\n")[1].removeprefix("usage: "))
    parser.add_argument("--wasm", action="store_true")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--package", type=pathlib.Path)
    parser.add_argument("runs", nargs="*", metavar="run")
    options = parser.parse_args()
    if unknown := set(options.runs) - scenarios.RUNS.keys():
        parser.error(f"no run {', '.join(unknown)}; there are {', '.join(scenarios.RUNS)}")
    server_program()
    if not options.package and not os.environ.get("SKIP_BUILD"):
        build = "--wasm" if options.wasm else "--native"
        subprocess.run([ROOT / "scripts/package.sh", build], check=True)

    bench = Bench(options.wasm, options.package or "")
    around = []
    try:
        measure(bench, options, around)
    finally:
        keep(bench, options, around)


if __name__ == "__main__":
    main()
