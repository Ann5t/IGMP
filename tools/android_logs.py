"""Copy journals from one explicitly selected Android debug device."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile


def export(adb, dest, *, lab=False, legacy=False):
    if lab and legacy:
        raise ValueError("The lab profile belongs to the preview app")
    package = "dev.igmp.preview"
    if legacy:
        package = "dev.igmp"
    elif not lab:
        # Preserve the original -Serial workflow on devices with just the old app.
        packages = subprocess.run([*adb, "shell", "pm", "list", "packages", "dev.igmp"],
                                  check=True, stdout=subprocess.PIPE).stdout.splitlines()
        if b"package:dev.igmp.preview" not in packages and b"package:dev.igmp" in packages:
            package = "dev.igmp"
    root = "no_backup/lab/diagnostics" if lab else "no_backup/diagnostics"
    device = [*adb, "shell", "-T", "run-as", package]
    files = subprocess.run([*device, "ls", root], check=True, stdout=subprocess.PIPE).stdout
    dest.mkdir(parents=True, exist_ok=True)
    saved = []
    for raw in files.splitlines():
        if not re.fullmatch(rb"[0-9]+-[0-9]+(?:-[0-9]+)?\.jsonl", raw):
            continue
        name = raw.decode("ascii")
        # Never parse and re-encode the journal, even after an abrupt exit.
        with tempfile.TemporaryDirectory(dir=dest) as stage:
            temporary = Path(stage) / name
            with temporary.open("wb") as output:
                subprocess.run([*device, "cat", f"{root}/{name}"], check=True, stdout=output)
            temporary.replace(dest / name)
            saved.append(dest / name)
    return saved


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--port", type=int, default=5037)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--to", type=Path, default=Path("lab/android-logs"))
    profile = parser.add_mutually_exclusive_group()
    profile.add_argument("--lab", action="store_true")
    profile.add_argument("--legacy", action="store_true")
    args = parser.parse_args()
    adb = [args.adb, "-P", str(args.port), "-s", args.serial]
    for file in export(adb, args.to, lab=args.lab, legacy=args.legacy):
        print(file.name, file.stat().st_size)


if __name__ == "__main__":
    main()
