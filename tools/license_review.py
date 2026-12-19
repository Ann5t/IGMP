"""Inventory Cargo dependency declarations and locally available license files.

Review material only. This includes build and test dependencies and does not
discover every native library or attribute licenses for the project itself.
"""
from collections import defaultdict
import argparse
import hashlib
from urllib.request import urlopen
import csv
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-linux-android",
           "x86_64-linux-android", "aarch64-unknown-linux-ohos")
PREFIXES = ("license", "licence", "notice", "copying", "copyright")


def documents(directory):
    for entry in sorted(directory.iterdir()):
        if not entry.name.lower().startswith(PREFIXES) or entry.is_symlink():
            continue
        for item in sorted(entry.rglob("*")) if entry.is_dir() else [entry]:
            if item.is_file() and not item.is_symlink() and item.resolve().is_relative_to(directory):
                yield item


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--fetch-notices", action="store_true",
                        help="Verify pinned upstream notices and add them to the review archive")
    args = parser.parse_args()
    packages = {}
    platforms = defaultdict(list)
    for target, manifest in [*((t, "Cargo.toml") for t in TARGETS),
                             (TARGETS[0], "tools/meter/Cargo.toml")]:
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked",
             "--offline", "--manifest-path", manifest, "--filter-platform", target], cwd=ROOT,
        ))
        for package in metadata["packages"]:
            if package["id"] in metadata["workspace_members"]:
                continue
            if not (package["source"] or "").startswith("registry+"):
                raise ValueError("Review non-registry dependency: " + package["name"])
            key = (package["name"], package["version"])
            packages[key] = package
            if target not in platforms[key]:
                platforms[key].append(target)
    out = ROOT / "out"
    out.mkdir(exist_ok=True)
    sources = json.loads(Path(__file__).with_name("license_sources.json").read_text())
    pins = {name: url for url, pin in sources.items() for name in pin["packages"]}
    with TemporaryDirectory(dir=out) as temp:
        build_report(Path(temp), packages, platforms, sources, pins, args.fetch_notices)
        for name in ("dependency-review.csv", "license-review.zip"):
            (Path(temp) / name).replace(out / name)


def build_report(out, packages, platforms, sources, pins, fetch):
    missing = set()
    fetched = {}
    declarations = []
    with (out / "dependency-review.csv").open("w", encoding="utf-8-sig", newline="") as file, \
            ZipFile(out / "license-review.zip", "w", compression=ZIP_DEFLATED, strict_timestamps=False) as archive:
        rows = csv.writer(file)
        rows.writerow(["crate", "version", "declaration", "targets", "document count", "repository", "upstream source", "source type"])
        for key, package in sorted(packages.items()):
            directory = Path(package["manifest_path"]).resolve().parent
            docs = list(documents(directory))
            name = "-".join(key)
            url = pins.get(name, "")
            kind = sources[url].get("kind", "notice") if url else "local"
            if kind == "declaration":
                declarations.append(name)
            if not package["license"]:
                raise ValueError(f"Missing license declaration for {name}")
            if not docs:
                missing.add(name)
                if fetch and url:
                    if url not in fetched:
                        if not url.startswith("https://raw.githubusercontent.com/"):
                            raise ValueError(url)
                        with urlopen(url, timeout=20) as response:
                            data = response.read(1024 * 1024)
                        if hashlib.sha256(data).hexdigest() != sources[url]["sha256"]:
                            raise ValueError(f"Notice checksum mismatch for {name}")
                        fetched[url] = data
                    archive.writestr(f"{name}/UPSTREAM-{kind.upper()}.txt", fetched[url])
            for doc in docs:
                archive.write(doc, f"{key[0]}-{key[1]}/{doc.relative_to(directory).as_posix()}")
            rows.writerow([*key, package["license"], " ".join(platforms[key]), len(docs),
                           package["repository"], url, kind])
    with ZipFile(out / "license-review.zip") as archive:
        if bad := archive.testzip():
            raise ValueError(f"Corrupt notice: {bad}")
    if missing != set(pins):
        raise ValueError(f"Review changed license coverage: {sorted(missing ^ set(pins))}")
    if declarations:
        print("Upstream has a declaration only. Review before binary distribution:", ", ".join(declarations))
    print(f"{len(packages)} dependency versions; {len(missing)} pinned externally; "
          f"{len(fetched)} distinct upstream documents verified")


if __name__ == "__main__":
    main()
