"""Select notices for each packaged target from a reviewed Cargo inventory.

This runs on the build machine. It never fetches media or executes pack code.
Build and test tools are outside this report. Native libraries and the rights
to distribute individual soundscapes still require their own review.
"""
import argparse
import csv
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import tempfile
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOUNDSCAPES = ROOT.parent / "IGMP-Soundscapes"
TARGETS = {
    "windows": ("x86_64-pc-windows-msvc",),
    "linux": ("x86_64-unknown-linux-gnu",),
    "android": ("aarch64-linux-android", "x86_64-linux-android"),
    "harmony": ("aarch64-unknown-linux-ohos",),
}


def dependencies(platform, soundscapes):
    binary = {"android": "igmp-mobile", "harmony": "igmp-harmony"}.get(platform, "igmp")
    packages = set()
    for target in TARGETS[platform]:
        tree = subprocess.check_output([
            "cargo", "tree", "--locked", "--offline", "-p", binary, "--target", target,
            "--edges", "normal", "--prefix", "none", "--format", "{p}",
        ], cwd=ROOT, encoding="utf8")
        for line in tree.splitlines():
            name, version, *_ = line.split()
            if name == "igmp" or name.startswith("igmp-"):
                continue
            if not version.startswith("v"):
                raise ValueError(f"Unrecognized dependency {name}")
            packages.add(f"{name}-{version[1:]}")
    # Include the small superset for all reviewed soundscapes. No guest build
    # scripts are run here, even if the other checkout has changed.
    if soundscapes is not None:
        lock = tomllib.loads((soundscapes / "Cargo.lock").read_text(encoding="utf8"))
        for entry in lock["package"]:
            if "source" in entry:
                packages.add(f"{entry['name']}-{entry['version']}")
    return packages


def collect(required, review, output, platform):
    with (review / "dependency-review.csv").open(encoding="utf-8-sig", newline="") as f:
        records = {f"{r['crate']}-{r['version']}": r for r in csv.DictReader(f)}
    sources = json.loads((ROOT / "tools/license_sources.json").read_bytes())
    pins = {name: (url, pin) for url, pin in sources.items() for name in pin["packages"]}
    missing = required - records.keys()
    if missing or not required:
        raise ValueError(f"Refresh the dependency review before packaging: {sorted(missing)}")
    summary = [
        "IGMP · Cargo dependency notices",
        f"Target: {platform}",
        "License expressions are the upstream declarations. IGMP uses Slint under GPL-3.0-only.",
        "Includes normal Cargo dependencies for this build and reviewed soundscape crates.",
        "The game audio is not included. Its use is governed separately.",
        "https://github.com/Ann5t/IGMP",
        "https://github.com/Ann5t/IGMP-Soundscapes",
        "",
    ]
    with ZipFile(review / "license-review.zip") as docs, ZipFile(
            output, "w", compression=ZIP_DEFLATED, strict_timestamps=False) as package:
        seen = set()
        for entry in docs.namelist():
            name, _, rel = entry.partition("/")
            if name not in required:
                continue
            if not rel or "\\" in entry or ".." in PurePosixPath(entry).parts or ":" in entry:
                raise ValueError("Invalid path in review")
            data = docs.read(entry)
            if name in pins:
                url, pin = pins[name]
                if pin.get("kind") == "declaration":
                    raise ValueError(f"{name} needs a full notice")
                if records[name]["upstream source"] != url or hashlib.sha256(data).hexdigest() != pin["sha256"]:
                    raise ValueError(f"Notice verification failed for {name}")
            elif not rel.lower().startswith(("license", "licence", "copying", "copyright", "notice")):
                raise ValueError(f"Unexpected document in {name}")
            seen.add(name)
            package.writestr(entry, data)
        if missing := required - seen:
            raise ValueError(f"Missing notices. Run license_review.py --fetch-notices: {sorted(missing)}")
        for name in sorted(required):
            row = records[name]
            summary.append(f"{name}    {row['declaration']}    {row['repository']}")
        package.writestr("INDEX.txt", "\n".join(summary) + "\n")
    print(f"{len(required)} dependency versions with documents in {output.name}")


def check(path, platform, soundscapes=None):
    """Match a safe, self-consistent archive to both checkouts' locked dependencies."""
    with ZipFile(path) as docs:
        names = docs.namelist()
        if (len(names) < 2 or len(set(names)) != len(names) or "INDEX.txt" not in names
                or sum(entry.file_size for entry in docs.infolist()) > 32 * 1024 * 1024):
            raise ValueError("Incomplete or invalid dependency notices")
        lines = docs.read("INDEX.txt").decode("utf8").splitlines()
        if lines[:2] != ["IGMP · Cargo dependency notices", f"Target: {platform}"]:
            raise ValueError(f"Expected {platform} notices from runtime_notices.py")
        listed = {line.partition("    ")[0] for line in lines if "    " in line}
        found = set()
        for entry in docs.infolist():
            name = entry.filename
            if name == "INDEX.txt":
                continue
            if (not re.fullmatch(r"[\w.+-]+/(?:upstream-notice|licen[cs]e|copying|notice|copyright)"
                                 r"[\w.+/-]*", name, re.I)
                    or ".." in PurePosixPath(name).parts or entry.is_dir()
                    or (entry.external_attr >> 16) & 0o170000 == 0o120000):
                raise ValueError(f"Unexpected file in dependency notices: {name}")
            found.add(name.partition("/")[0])
        if found != listed or docs.testzip():
            raise ValueError("Dependency documents do not match the index")
    required = dependencies(platform, soundscapes or DEFAULT_SOUNDSCAPES)
    if found != required:
        raise ValueError(f"Regenerate {platform} notices for the current dependencies. "
                         f"Missing: {sorted(required - found)}. Extra: {sorted(found - required)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=TARGETS)
    parser.add_argument("--soundscapes", type=Path,
                        help="Soundscape checkout (defaults to ../IGMP-Soundscapes for --check)")
    parser.add_argument("--check", type=Path, help="Verify an existing archive without rebuilding")
    parser.add_argument("--review", type=Path, default=ROOT / "out")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.check:
        if args.output:
            parser.error("Cannot combine --check and --output")
        check(args.check, args.platform, args.soundscapes)
        return
    if not args.output or not args.soundscapes:
        parser.error("Generation requires --soundscapes and --output")
    required = dependencies(args.platform, args.soundscapes)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        path = Path(tmp) / args.output.name
        collect(required, args.review, path, args.platform)
        check(path, args.platform, args.soundscapes)
        path.replace(args.output)


if __name__ == "__main__":
    main()
