"""Servers side by side for what is to be tried: as many as the machine has room for, and what each of
them would make anew at its first start is made once. Each has its folder for itself, and none is left
when the program ends.

The variable SERVERS says how many at most; with SERVERS=1 it is one after the other.
"""

import atexit
import contextlib
import fcntl
import hashlib
import json
import os
import pathlib
import random
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time

AT_MOST = int(os.environ.get("SERVERS") or min(16, os.cpu_count() or 2))
# So many always run, as long as there is work, however busy the machine is.
LEAST = min(2, AT_MOST)
# Others work on the same machine. A further server starts only while so much memory stays free, and
# while no more than so many threads wait for each processor. A server mostly waits itself.
FREE_GB = 6
LOAD = 4
# What a server takes in the end, which is not to be seen for so long after its start.
SERVER_GB = 0.5
YOUNG_SECONDS = 20
# What takes less in all is not worth one more server.
WORTH_SECONDS = 10
# For what has not been tried here before.
UNKNOWN_SECONDS = 5
# Compiled plugins that no server has used for so long are deleted.
KEPT_SECONDS = 86400
# The file whose bytes stand for the ports, and the ports this program holds.
PORTS, HELD = threading.Lock(), []
# The servers that end with this program.
STARTED = []


def has_room(young):
    """Whether the machine has room for one server more, with so many that have just started."""
    if hasattr(os, "getloadavg") and os.getloadavg()[0] > LOAD * os.cpu_count():
        return False
    memory = pathlib.Path("/proc/meminfo")
    if not memory.exists():
        return True
    free = next(int(l.split()[1]) for l in memory.read_text().splitlines() if l.startswith("MemAvailable:"))
    return free / 2**20 > FREE_GB + SERVER_GB * (young + 1)


def claimed(folder):
    """The lock of a server's folder. The server inherits it, so that it lasts as long as the server
    does, even if this program is killed. The server's own lock lies in the folder that is cleared."""
    folder.parent.mkdir(parents=True, exist_ok=True)
    lock = open(folder.with_name(f"{folder.name}.lock"), "a+")
    end = time.monotonic() + 5
    while True:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return lock
        except BlockingIOError:
            # One that was just killed takes a moment.
            if time.monotonic() > end:
                lock.seek(0)
                sys.exit(f"process {lock.read()} is a server that still runs in {folder}: end it first")
        time.sleep(0.05)


def launched(folder, command, console, **options):
    """The server that `command` starts in its folder. It ends with this program, unless it has the
    `console`: then its own signals end it, and it saves."""
    pipes = {} if console else {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE, "stderr": subprocess.STDOUT}
    with claimed(folder) as lock:
        process = subprocess.Popen(
            command, cwd=folder, text=True, errors="replace", pass_fds=[lock.fileno()], **pipes, **options
        )
        lock.truncate(0)
        lock.write(str(process.pid))
    if not console:
        STARTED.append(process)
    return process


@atexit.register
def end_servers():
    """Left behind, one would go on saving into the folder of the next one, whose own save fails."""
    for process in STARTED:
        process.kill()
    for process in STARTED:
        process.wait(5)


def end_by_signal(number, _):
    end_servers()
    # At once: the other threads would go on with their trials first.
    os._exit(128 + number)


signal.signal(signal.SIGTERM, end_by_signal)


def free_port(folder):
    """A port that nobody uses, below those the system gives to connections, such as the players'. A
    server takes it only seconds later. Until this program ends, nobody else who asks here with the
    same `folder` gets it, in whichever program."""
    while True:
        port = random.randrange(20000, 32000)
        with PORTS:
            if not HELD:
                # Closed, the file would give back all ports.
                HELD.append(open(folder / "ports.lock", "w"))
            if port in HELD:
                continue
            try:
                fcntl.lockf(HELD[0], fcntl.LOCK_EX | fcntl.LOCK_NB, 1, port)
            except OSError:
                continue
            HELD.append(port)
        with socket.socket() as probe:
            if probe.connect_ex(("127.0.0.1", port)):
                return port


def unpacked_once(folder, cache, game):
    """Lets the server in `folder` share Minecraft's data in `cache` with all others. The first one
    downloads and unpacks it, and one that starts meanwhile waits for it."""
    shared = cache / f"vanilla-{game}"
    shared.mkdir(parents=True, exist_ok=True)
    own = folder / "cache/vanilla"
    if not own.is_symlink():
        shutil.rmtree(own, ignore_errors=True)
        own.parent.mkdir(parents=True, exist_ok=True)
        own.symlink_to(shared)


@contextlib.contextmanager
def compiled_once(plugins, store):
    """Around the start of a server whose WASM plugins are in the folder `plugins`. The layer compiles
    them for seconds on all processors, so the first server does and the others wait for its result in
    the folder `store`."""
    kinds = ("*.cwasm", "*.sha256")
    wanted = [hashlib.sha256(package.read_bytes()).hexdigest() for package in plugins.glob("*.wasm")]
    if not wanted:
        yield
        return
    # The layer uses only folders that nobody else can write.
    own = plugins / ".cache"
    for folder in (store, own):
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    with open(store / "lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for file in [file for kind in kinds for file in store.glob(kind)]:
            if file.name.startswith(tuple(wanted)):
                os.utime(file)
                if not (own / file.name).exists():
                    os.link(file, own / file.name)
            elif time.time() - file.stat().st_mtime > KEPT_SECONDS:
                file.unlink()
        if all(any(store.glob(f"{one}-*.sha256")) for one in wanted):
            fcntl.flock(lock, fcntl.LOCK_UN)
        yield
        for file in [file for kind in kinds for file in own.glob(kind)]:
            with contextlib.suppress(FileExistsError):
                os.link(file, store / file.name)


class Work:
    """What is to be tried on the servers of one kind: by its name, what it is."""

    def __init__(self, kind, tasks, before):
        self.kind = kind
        # The numbers of its servers that run, from 1 on.
        self.servers = set()
        self.has_started = False
        # What went wrong or how long it took, by name. What failed the last time comes first, then
        # what is new, then the longest, so that nothing long is left for the end.
        self.took = {name: before[name] for name in tasks if name in before}
        order = {"failed": 0, None: 1}
        self.open = sorted(tasks.items(), key=lambda t: (order.get(self.took.get(t[0]), 2), -self.seconds(t[0])))

    def seconds(self, name):
        known = self.took.get(name)
        return known if isinstance(known, float) else UNKNOWN_SECONDS

    def left(self):
        return sum(self.seconds(name) for name, _ in self.open)

    def is_worth_one_more(self):
        return bool(self.open) and (not self.servers or self.left() > WORTH_SECONDS * len(self.servers))


def share_out(kinds, serve, kept):
    """Tries everything and answers what failed: kind, name and error.

    `kinds` has for each kind of server what to try there, by name. `serve(kind, number, tasks)` starts
    such a server and tries what the iterator `tasks` gives it, names and values, until there is no
    more; of two that run at the same time each has another number. If it raises, the last one has
    failed, and the rest goes to another server. How long everything took is kept in the file `kept`
    for the next time.
    """
    before = json.loads(kept.read_text()) if kept.exists() else {}
    works = [Work(kind, tasks, before.get(str(kind), {})) for kind, tasks in kinds.items()]
    news, started, failed = threading.Condition(), [], []

    def admitted():
        """The kind, the number and the first task of the next server, once there is room for it; None
        if no more is needed."""
        with news:
            while worth := [work for work in works if work.is_worth_one_more()]:
                running = sum(len(work.servers) for work in works)
                young = sum(time.monotonic() - at < YOUNG_SECONDS for at in started)
                if running < LEAST or running < AT_MOST and has_room(young):
                    work = max(worth, key=lambda work: work.left() / (len(work.servers) + 1))
                    number = next(n for n in range(1, AT_MOST + 1) if n not in work.servers)
                    work.servers.add(number)
                    started.append(time.monotonic())
                    return work, number, work.open.pop(0)
                news.wait(1)

    def work_on():
        while found := admitted():
            work, number, task = found
            last, done = None, []

            def tasks():
                nonlocal task, last
                while task:
                    last, start = task[0], time.monotonic()
                    work.has_started = True
                    yield task
                    work.took[last] = round(time.monotonic() - start, 1)
                    done.append(last)
                    with news:
                        task = work.open.pop(0) if work.open else None

            try:
                serve(work.kind, number, tasks())
            except (SystemExit, Exception) as error:
                name = last or task[0]
                work.took[name] = "failed"
                failed.append((work.kind, name, error))
                print(f"FAILED  {work.kind}: {name}; before it on this server: {'; '.join(done) or 'nothing'}", flush=True)
                if last is None and not work.has_started:
                    # Not even the first server started: nor will the next one.
                    with news:
                        failed.extend((work.kind, name, "not tried") for name, _ in work.open)
                        work.open.clear()
            with news:
                work.servers.remove(number)
                news.notify_all()

    threads = [threading.Thread(target=work_on, daemon=True) for _ in range(AT_MOST)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    kept.parent.mkdir(parents=True, exist_ok=True)
    known = {str(work.kind): before.get(str(work.kind), {}) | work.took for work in works}
    kept.write_text(json.dumps(before | known, indent=1))
    return failed
