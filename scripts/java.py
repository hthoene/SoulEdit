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

# The Open Bukkit Layer that Soulshale 0.1.0-beta.41 installs, and the library by which such a plugin
# calls others and hears them.
LAYER = "0.1.56"
LAYERS = {
    ("Linux", "x86_64"): ("x86_64-unknown-linux-gnu", "3c9f16d8ea4aba90d425393f0fc2dbdc2a24e9652259e427633c195714f0f906"),
    ("Linux", "aarch64"): ("aarch64-unknown-linux-gnu", "3172ab695e004d910e160b9ef802484690beced2776739f9c1fc7156bbad88ab"),
    ("Darwin", "arm64"): ("aarch64-apple-darwin", "cc927dd219b791341af3ce1021fbfa666ef6beb154dd8af1550158763259a9aa"),
    ("Darwin", "x86_64"): ("x86_64-apple-darwin", "48a5e0e4bf85c3d9e239728a82641ec638761476c6304985e939d3169365549d"),
}
LIBRARY = "db4404038a75a8803b6af201176959b70255e32adfc9e416f21948b4bc84921f"
LAYER_URL = f"https://github.com/hthoene/open-bukkit-layer/releases/download/v{LAYER}"
# What such a plugin is compiled against, out of the list the layer brings along.
NEEDED = re.compile(r"io\.papermc\.paper:paper-api|net\.kyori:")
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
