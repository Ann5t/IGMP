"""Build a local two-repository desktop preview.

The catalog directory must already have been prepared from reviewed sources.
Only a path and the verification key are compiled into this local build.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path,
                        default=ROOT.parent / "IGMP-Soundscapes/out/preview")
    parser.add_argument("--objects", type=Path, action="append", default=[],
                        help="Optional read-only roots for existing object caches")
    args = parser.parse_args()
    library = args.catalog.resolve(strict=True)
    key = (library / "public.hex").read_text(encoding="ascii").strip()
    if not re.fullmatch("[0-9a-f]{64}", key) or not (library / "library/catalog.json").is_file():
        parser.error("invalid local catalog")
    paths = [str(root.resolve(strict=True)) for root in args.objects]
    env = dict(os.environ, IGMP_PREVIEW_LIBRARY=str(library), IGMP_PREVIEW_KEY=key,
               IGMP_PREVIEW_OBJECTS=os.pathsep.join(paths))
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "igmp", "--bin", "igmp"],
                   env=env, cwd=ROOT, check=True)
    ext = ".exe" if os.name == "nt" else ""
    dest = ROOT / "out" / ("IGMP-preview" + ext)
    dest.parent.mkdir(exist_ok=True)
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked", "--offline"],
        env=env, cwd=ROOT,
    )
    target = Path(json.loads(metadata)["target_directory"])
    shutil.copy2(target / "release" / ("igmp" + ext), dest)
    print(f"Private listening preview: {dest}")


if __name__ == "__main__":
    main()
