"""Build a local two-repository desktop preview.

The catalog directory must already have been prepared from reviewed sources.
The default development build points at that checkout. With --portable only
the verification key is pinned in the executable. A separately verified
snapshot travels next to it, with no dependency on the checkout or caches.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]


def valid_updates_url(base):
    try:
        url = urlsplit(base)
        return (base.startswith("https://") and not base.endswith("/") and bool(url.hostname)
                and url.port != 0 and not url.netloc.endswith(":")
                and url.username is None and base.isascii()
                and not any(c in "#?\\%" or c.isspace() or not c.isprintable() for c in base)
                and not {".", ".."}.intersection(url.path.split("/")))
    except ValueError:
        return False


def windows_icon(executable):
    """Embed a 256px PNG in our unsigned Windows executable before packaging."""
    import ctypes as c
    from ctypes import wintypes as w
    import struct

    kernel = c.WinDLL("kernel32", use_last_error=True)
    begin = kernel.BeginUpdateResourceW
    begin.argtypes = (w.LPCWSTR, w.BOOL)
    begin.restype = w.HANDLE
    update = kernel.UpdateResourceW
    update.argtypes = (w.HANDLE, w.LPCVOID, w.LPCVOID, w.WORD, w.LPCVOID, w.DWORD)
    update.restype = w.BOOL
    end = kernel.EndUpdateResourceW
    end.argtypes = (w.HANDLE, w.BOOL)
    end.restype = w.BOOL
    image = (ROOT / "crates/client/art/igmp.png").read_bytes()
    if struct.unpack_from(">II", image, 16) != (256, 256):
        raise ValueError("Expected a 256 x 256 launcher icon")
    # GRPICONDIR, followed by a single GRPICONDIRENTRY pointing to icon 1.
    group = struct.pack("<HHHBBBBHHIH", 0, 1, 1, 0, 0, 0, 0, 1, 32, len(image), 1)
    handle = begin(str(executable), False)
    if not handle:
        raise c.WinError(c.get_last_error())
    try:
        for kind, data in [(3, image), (14, group)]:  # RT_ICON, RT_GROUP_ICON
            if not update(handle, kind, 1, 0, data, len(data)):
                raise c.WinError(c.get_last_error())
    except BaseException:
        end(handle, True)
        raise
    if not end(handle, False):
        raise c.WinError(c.get_last_error())


def portable(catalog, executable, destination, env, notices=None):
    """Only stage signed, supported dependencies. Never copy a whole checkout."""
    if destination.exists():
        raise FileExistsError(f"Choose a new output directory: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent, prefix=".preview-") as temp:
        stage = Path(temp) / "app"
        stage.mkdir()
        subprocess.run([
            "cargo", "run", "--release", "--locked", "-p", "igmp-player",
            "--example", "bundle", "--", str(catalog), str(stage / "library")
        ], cwd=ROOT, env=env, check=True)
        name = "IGMP.exe" if os.name == "nt" else "igmp"
        shutil.copy2(executable, stage / name)
        if os.name == "nt":
            windows_icon(stage / name)
        else:
            shutil.copyfile(ROOT / "crates/client/art/igmp.png", stage / "igmp.png")
        shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
        shutil.copyfile(ROOT / "docs/内部试听.md", stage / "README.md")
        if notices:
            shutil.copyfile(notices, stage / "THIRD-PARTY.zip")
        stage.rename(destination)
    print(f"Portable listening preview: {destination / name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--soundscapes", type=Path, default=ROOT.parent / "IGMP-Soundscapes",
                        help="Soundscape checkout for the default catalog and dependency notices")
    parser.add_argument("--catalog", type=Path, help="Override the checkout's out/preview catalog")
    parser.add_argument("--objects", type=Path, action="append", default=[],
                        help="Optional read-only roots for existing object caches")
    parser.add_argument("--portable", type=Path, metavar="NEW_DIRECTORY",
                        help="Stage a relocatable copy with a verified catalog")
    parser.add_argument("--updates-url", metavar="HTTPS_BASE",
                        help="Also check a signed channel with the same key as the included library")
    parser.add_argument("--notices", type=Path, help="Target notices from runtime_notices.py")
    parser.add_argument("--packages", action="store_true",
                        help="Also build a local installer and archive for this platform")
    args = parser.parse_args()
    if args.packages and not (args.portable and args.notices):
        parser.error("--packages requires --portable and --notices")
    if args.notices and not (args.portable and args.notices.is_file()):
        parser.error("--notices requires --portable and an existing archive")
    if args.portable and args.objects:
        parser.error("Pass --objects to the relocated executable at run time")
    if args.updates_url is not None and (not args.portable or not valid_updates_url(args.updates_url)):
        parser.error("--updates-url requires --portable and a plain HTTPS base without a trailing slash")
    if args.notices:
        from runtime_notices import check
        check(args.notices, "windows" if os.name == "nt" else "linux", args.soundscapes)
    library = (args.catalog or args.soundscapes / "out/preview").resolve(strict=True)
    key = (library / "public.hex").read_text(encoding="ascii").strip()
    if not re.fullmatch("[0-9a-f]{64}", key) or not (library / "library/catalog.json").is_file():
        parser.error("invalid local catalog")
    paths = [str(root.resolve(strict=True)) for root in args.objects]
    env = {k: v for k, v in os.environ.items() if not k.startswith("IGMP_")}
    if args.portable:
        env["IGMP_PORTABLE_KEY"] = key
        if args.updates_url:
            env["IGMP_BUNDLE_UPDATES_URL"] = args.updates_url
    else:
        env.update(IGMP_PREVIEW_LIBRARY=str(library), IGMP_PREVIEW_KEY=key,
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
    binary = target / "release" / ("igmp" + ext)
    if args.portable:
        stage = args.portable.absolute()
        portable(library, binary, stage, env, args.notices)
        if args.packages:
            from desktop_packages import package
            package(stage, args.soundscapes)
        return
    shutil.copy2(binary, dest)
    print(f"Private listening preview: {dest}")


if __name__ == "__main__":
    main()
