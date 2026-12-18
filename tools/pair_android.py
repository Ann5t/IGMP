"""Seed a *debug* Android preview with the verified local public file tree.

The APK pins the validation key independently. No private key, original music,
user recordings or test saves go to the device. The catalog is replaced last.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import tarfile

APP = "dev.igmp.preview"
ROOT = Path(__file__).resolve().parents[1]


def references(item):
    if isinstance(item, dict):
        if "sha256" in item:
            if not re.fullmatch("[0-9a-f]{64}", item["sha256"]):
                raise ValueError("malformed public blob reference")
            yield item["sha256"], item["size"]
        for value in item.values():
            yield from references(value)
    elif isinstance(item, list):
        for value in item:
            yield from references(value)


def read(library, digest, size):
    file = library / "blobs" / digest
    if file.is_symlink() or file.stat().st_size != size or size > 64 * 1024 * 1024:
        raise ValueError("bad preview file")
    data = file.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError("preview content mismatch")
    return data


def add(tar, name, data, uid, gid):
    entry = tarfile.TarInfo(name)
    entry.uid = uid
    entry.gid = gid
    entry.size = len(data)
    entry.mode = 0o600
    tar.addfile(entry, io.BytesIO(data))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--port", type=int, default=5037)
    parser.add_argument("--lab", action="store_true", help="Target the isolated, muted test profile")
    parser.add_argument("--catalog", type=Path,
                        default=ROOT.parent / "IGMP-Soundscapes/out/preview")
    args = parser.parse_args()
    library = args.catalog / "library"
    catalog = (library / "catalog.json").read_bytes()
    index = json.loads(json.loads(catalog)["body"])
    files = dict(references(index))
    for digest, size in list(files.items()):
        manifest = json.loads(read(library, digest, size))
        files.update(references(manifest))
    dest = "no_backup/" + ("lab/" if args.lab else "") + "paired/library"
    adb = [args.adb, "-P", str(args.port), "-s", args.serial, "shell", "-T", "run-as", APP]
    uid = int(subprocess.check_output([*adb, "id", "-u"]))
    gid = int(subprocess.check_output([*adb, "id", "-g"]))
    subprocess.run([*adb, "mkdir", "-p", dest + "/blobs"], check=True)
    with subprocess.Popen([*adb, "tar", "-xf", "-", "-C", dest], stdin=subprocess.PIPE) as p:
        with p.stdin, tarfile.open(mode="w|", fileobj=p.stdin, format=tarfile.USTAR_FORMAT) as stream:
            for digest, size in files.items():
                add(stream, "blobs/" + digest, read(library, digest, size), uid, gid)
            add(stream, "catalog.pending", catalog, uid, gid)
        if p.wait():
            raise RuntimeError("could not copy the public previews")
    subprocess.run([*adb, "mv", dest + "/catalog.pending", dest + "/catalog.json"], check=True)
    print("Paired", args.serial, "with", len(files), "public preview files")


if __name__ == "__main__":
    main()
