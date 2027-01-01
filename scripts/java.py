"""Plugins in Java for the trials on real servers: the Open Bukkit Layer that runs them, and a jar of
such an example. The same in all repositories, SoulKit has the original.

A JDK of version 25 or newer has to be there, which JAVA_HOME names.
"""

import hashlib
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

from project import TARGET

# The Open Bukkit Layer that Soulshale 0.1.0-beta.44 installs, and the library by which such a plugin
# calls others and hears them.
LAYER = "0.1.60"
LAYERS = {
    ("Linux", "x86_64"): ("x86_64-unknown-linux-gnu", "71a0b1e234fabe8708cacbd8540d98cc0256027ec2523472cc43d72b053c5431"),
    ("Linux", "aarch64"): ("aarch64-unknown-linux-gnu", "74ffb4987323c197ec981f05454aba5756c543ce037314d4da20dad667ef5af2"),
    ("Darwin", "arm64"): ("aarch64-apple-darwin", "5387a2a27b0b7ed4fce6b41bd2094af402c78351b91c8a773a8da8910bf7d02f"),
    ("Darwin", "x86_64"): ("x86_64-apple-darwin", "cba39fa8e7adddc59a7575b5832f052213fef7a5a6bbd7ce848fab1569495b47"),
}
LIBRARY = "ecd55e2fdad4ada3798bf6d0a1045243ef3ddae151092fdfea4e5eed44e8501b"
LAYER_URL = f"https://github.com/hthoene/open-bukkit-layer/releases/download/v{LAYER}"
# What such a plugin is compiled against, out of the list the layer brings along.
NEEDED = re.compile(r"io\.papermc\.paper:paper-api|net\.kyori:|net\.md-5:")
JARS = "https://repo.papermc.io/repository/maven-public"
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "soulshale-plugin-tools"


def is_there():
    """Whether plugins in Java can be tried."""
    return bool(os.environ.get("JAVA_HOME"))


def fetch(url, name, sha256):
    """A file, downloaded once and checked."""
    file = CACHE / name
    if not file.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(url) as answer:
            content = answer.read()
        if hashlib.sha256(content).hexdigest() != sha256:
            sys.exit(f"{url}: another SHA-256 than expected")
        part = file.with_name(f"{name}.{os.getpid()}")
        part.write_bytes(content)
        part.replace(file)
    return file


def layer():
    """The folder with the layer, which belongs into `plugins`."""
    key = (platform.system(), platform.machine())
    if key not in LAYERS:
        sys.exit(f"no Open Bukkit Layer for {key}")
    system, sha256 = LAYERS[key]
    name = f"openbukkit-{LAYER}-{system}.tar.gz"
    folder = TARGET / f"openbukkit-{LAYER}"
    if not folder.exists():
        with tarfile.open(fetch(f"{LAYER_URL}/{name}", name, sha256)) as archive:
            archive.extractall(folder, filter="data")
    return folder / "openbukkit"


def plugin(sources):
    """Compiles the plugin in this folder, with the library in its jar."""
    name = f"openbukkit-plugin-apis-{LAYER}.jar"
    library = fetch(f"{LAYER_URL}/{name}", name, LIBRARY)
    path = [library]
    with zipfile.ZipFile(layer() / "openbukkit.jar") as package:
        listed = package.read("libraries.txt").decode().splitlines()
    for group, name, version, sha256 in (re.split("[: ]", l)[:4] for l in listed if NEEDED.match(l)):
        file = f"{name}-{version}.jar"
        path.append(fetch(f"{JARS}/{group.replace('.', '/')}/{name}/{version}/{file}", file, sha256))
    files = sorted(sources.glob("*.java"))
    out = TARGET / "java"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    subprocess.run(
        [pathlib.Path(os.environ["JAVA_HOME"]) / "bin/javac", "--release", "21", "-nowarn", "-proc:none",
         "-cp", os.pathsep.join(map(str, path)), "-d", out, *files], check=True,
    )  # fmt: skip
    jar = TARGET / f"{files[0].stem}.jar"
    with zipfile.ZipFile(jar, "w") as package, zipfile.ZipFile(library) as shared:
        package.write(sources / "plugin.yml", "plugin.yml")
        for file in out.rglob("*.class"):
            package.write(file, file.relative_to(out))
        for name in shared.namelist():
            if name.endswith(".class"):
                package.writestr(name, shared.read(name))
    return jar
