"""Install the pinned Linux-hosted MinGW compiler and Windows x64 libraries."""

import argparse
import fcntl
import hashlib
import os
import platform
import shutil
import subprocess
import tarfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen


LOCK = Path(__file__).with_suffix(".lock")
TEST_LOCK = LOCK.with_name("linux-tests.lock")
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
DESTINATION = Path(os.environ.get("PERFORMOUS_WINDOWS_DEPS_DIR") or
                   CACHE / "performous" / "windows-x64-deps").resolve()


def download(package, cache):
    digest, url, *_ = package
    archive = cache / url.rsplit("/", 1)[1]
    with urlopen(url, timeout=60) as response, archive.open("wb") as target:
        shutil.copyfileobj(response, target)
    with archive.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != digest:
            raise RuntimeError(f"Checksum mismatch: {url}")
    return archive


def target_library(member, destination):
    parts = Path(member.name).parts
    if len(parts) < 3 or parts[0] != "mingw64":
        return None
    if parts[1] in {"include", "lib", "etc"} or (
        parts[1] == "bin" and Path(member.name).suffix.lower() == ".dll"
    ):
        return tarfile.data_filter(member, destination)
    if parts[1:3] == ("share", "cmake"):
        return tarfile.data_filter(member, destination)
    return None


def catalog(with_tests):
    packages = LOCK.read_bytes()
    if with_tests:
        packages += b"\n" + TEST_LOCK.read_bytes()
    return packages


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--with-tests", action="store_true",
                        help="include G++ and GoogleTest for the native comparison suite")
    args = parser.parse_args()
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise SystemExit("The Windows cross-build requires an x86-64 Linux host.")

    DESTINATION.parent.mkdir(parents=True, exist_ok=True)
    selected = catalog(args.with_tests)
    fingerprint = hashlib.sha256(selected).hexdigest()
    marker = DESTINATION / ".lock-sha256"
    with DESTINATION.with_suffix(".lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if marker.is_file():
            installed = marker.read_text()
            if installed == fingerprint:
                return
            # A comparison SDK can also build the game. Keep it installed.
            if not args.with_tests and installed == hashlib.sha256(catalog(True)).hexdigest():
                return

        packages = [
            line.split() for line in selected.decode().splitlines()
            if line and not line.startswith("#")
        ]
        with TemporaryDirectory(dir=DESTINATION.parent, prefix="windows-x64-deps-") as directory:
            staging = Path(directory)
            root = staging / "root"
            root.mkdir()
            with ThreadPoolExecutor(max_workers=8) as pool:
                archives = pool.map(lambda package: download(package, staging), packages)
                for package, archive in zip(packages, archives, strict=True):
                    if archive.suffix == ".deb":
                        subprocess.run(["dpkg-deb", "-x", archive, root], check=True)
                    elif len(package) == 3:
                        with tarfile.open(archive, "r:gz") as stream:
                            source_dir = stream.getmembers()[0].name
                            stream.extractall(staging, filter="data")
                        (root / "source").mkdir(exist_ok=True)
                        (staging / source_dir).rename(root / "source" / package[2])
                    else:
                        with tarfile.open(archive, "r|zst") as stream:
                            stream.extractall(root, filter=target_library)
                    archive.unlink()

            host_tools = root / "host-tools"
            host_tools.mkdir()
            for tool in ("msgfmt", "msgmerge"):
                wrapper = host_tools / tool
                wrapper.write_text(
                    "#!/bin/sh\n"
                    'root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)\n'
                    'export LD_LIBRARY_PATH="$root/usr/lib/x86_64-linux-gnu'
                    '${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\n'
                    f'exec "$root/usr/bin/{tool}" "$@"\n'
                )
                wrapper.chmod(0o755)

            (root / marker.name).write_text(fingerprint)
            if DESTINATION.exists():
                shutil.rmtree(DESTINATION)
            root.rename(DESTINATION)


if __name__ == "__main__":
    main()
