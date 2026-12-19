"""Collect the exact player and soundscape sources and locked Cargo source packages.

Run after source review on clean, trusted checkouts. Never include out/, sdk/,
the signed library, SDK installation directories, cached game audio or keys.
"""
import argparse
import hashlib
from io import BytesIO
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

from runtime_notices import ROOT, TARGETS, dependencies


def git(repo, *args):
    return subprocess.check_output(["git", *args], cwd=repo)


def revision(repo):
    if git(repo, "status", "--porcelain", "--untracked-files=normal").strip():
        raise ValueError("Review and commit each source checkout before packaging")
    return git(repo, "rev-parse", "HEAD").decode().strip()


def locked_archives(repo, required, cache):
    packages = tomllib.loads((repo / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    remaining = set(required)
    for package in packages:
        key = f"{package['name']}-{package['version']}"
        if key not in remaining:
            continue
        if (not re.fullmatch(r"[\w.+-]+", key, re.ASCII)
                or package.get("source") != "registry+https://github.com/rust-lang/crates.io-index"):
            raise ValueError(f"Check the upstream source for {key}")
        file = cache / f"{key}.crate"
        if file.is_symlink() or not file.is_file():
            raise ValueError(f"Missing original Cargo archive for {key}")
        data = file.read_bytes()
        if hashlib.sha256(data).hexdigest() != package["checksum"]:
            raise ValueError(f"Cargo archive differs from lock file: {key}")
        remaining.remove(key)
        yield file.name, data
    if remaining:
        raise ValueError(f"Unknown dependencies: {sorted(remaining)}")


def package(soundscapes, cache, output):
    roots = {"IGMP": ROOT, "IGMP-Soundscapes": soundscapes}
    commits = {name: revision(root) for name, root in roots.items()}
    required = set().union(*(dependencies(key, soundscapes) for key in TARGETS))
    if not required or output.exists():
        raise ValueError("Supply non-empty dependency lists and a new output file")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as folder:
        archive = Path(folder) / "sources.zip"
        with ZipFile(archive, "w", ZIP_DEFLATED) as out:
            for name, repo in roots.items():
                clean = git(repo, "archive", "--format=zip", commits[name])
                with ZipFile(BytesIO(clean)) as src:
                    for entry in src.infolist():
                        if entry.is_dir():
                            continue
                        if (entry.external_attr >> 16) & 0o170000 == 0o120000:
                            raise ValueError("Unexpected symbolic link in source")
                        data = src.read(entry)
                        entry.filename = name + "/" + entry.filename
                        out.writestr(entry, data)
            for name, data in locked_archives(ROOT, required, cache):
                out.writestr("cargo/" + name, data, compress_type=ZIP_STORED)
            out.writestr("SOURCE.txt", "\n".join([
                *(f"{name} {commit}" for name, commit in commits.items()),
                "",
                "Keep the two project directories side by side. Start in IGMP/.",
                "Build: IGMP/DEVELOPMENT.md and IGMP/README.md",
                "License: IGMP/LICENSE and IGMP-Soundscapes/LICENSE",
                "Native component sources and notices: IGMP/platforms/mobile/NATIVE-NOTICES.txt",
                "cargo/ contains original .crate source archives (tar.gz) for the normal",
                "dependencies of the distributed targets and the soundscape packages.",
                "They are checked against IGMP/Cargo.lock. Each retains its upstream license.",
                "Cargo can fetch the same dependencies and build tools from the lock files.",
                "A new build creates its own library key. Supply your own Android signing key.",
                "Game sound recordings and private signing material are not included.", ""]))
        with ZipFile(archive) as check:
            if check.testzip() or len(check.namelist()) != len(set(check.namelist())):
                raise ValueError("Invalid source archive")
        for name, root in roots.items():
            if revision(root) != commits[name]:
                raise ValueError("Source checkout changed during the build")
        archive.rename(output)
    print(commits, len(required), "Cargo source archives")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--soundscapes", type=Path, required=True)
    parser.add_argument("--cache", type=Path, required=True, help="Cargo registry/cache/index.crates.io-… directory")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    package(args.soundscapes.resolve(strict=True), args.cache.resolve(strict=True), args.output.absolute())
