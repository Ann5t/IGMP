"""Check the candidate file set without modifying Git or uploading anything."""
import argparse
import hashlib
from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess
from urllib.parse import unquote, urlsplit
from zipfile import ZipFile, ZIP_DEFLATED, ZipInfo
from s10_data import scenarios

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = set("java json lock md png ps1 py rs sh slint toml tsv ttf txt xml yml".split())
SIGNALS = re.compile(
    r"(?i)(?:[a-z]:[/\\]users[/\\]|file:[/]+|thread:/{2}|"
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----|gh[pousr]_[a-z0-9]{30,}|"
    r"github_pat_[a-z0-9_]{50,}|AKIA[A-Z0-9]{16}|RGAPI-[a-z0-9-]{24,})"
)


def check(name, data, names):
    path = PurePosixPath(name)
    ext = path.suffix.lstrip(".").lower()
    if path.is_absolute() or ".." in path.parts or "\\" in name:
        raise ValueError("unsafe path")
    if path.name.casefold() == "riot.txt":
        raise ValueError("temporary domain verification file")
    if path.parts[0] in {"开发交接", "out", "lab", "target", ".gstack", "igmp-site"} or {
        "private", "diagnostics", "objects"
    }.intersection(path.parts):
        raise ValueError("private directory")
    if name not in {".gitignore", ".gitattributes", "LICENSE", "NOTICE"} and ext not in ALLOWED:
        raise ValueError("unreviewed extension")
    if ext in {"png", "ttf"}:
        magic = b"\x89PNG\r\n\x1a\n" if ext == "png" else b"\x00\x01\x00\x00"
        if not data.startswith(magic):
            raise ValueError("unexpected binary header")
        return
    text = data.decode("utf-8-sig")
    if "\x00" in text or SIGNALS.search(text):
        raise ValueError("possible private content")
    if ext == "md":
        for target in re.findall(r"\]\(([^)\s]+)\)", text):
            url = urlsplit(target)
            if url.scheme or not url.path:
                continue
            link = posixpath.normpath(posixpath.join(str(path.parent), unquote(url.path)))
            if link not in names:
                raise ValueError(f"missing relative link {link}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--zip", action="store_true", help="write a local candidate archive")
    args = parser.parse_args()
    raw = subprocess.check_output(
        ["git", "ls-files", "-co", "--exclude-standard", "-z"], cwd=ROOT
    )
    names = set(raw.decode("utf8").split("\0")) - {""}
    if "LICENSE" not in names:
        raise SystemExit("Missing root LICENSE")
    errors, files = [], {}
    for name in sorted(names):
        f = ROOT / name
        try:
            if not f.resolve().is_relative_to(ROOT) or f.is_symlink() or not f.is_file():
                raise ValueError("missing file or link")
            data = f.read_bytes()
            check(name, data, names)
            files[name] = data
        except (ValueError, OSError) as error:
            errors.append(f"{name}: {error}")
    for filename, expected in scenarios().items():
        path = "crates/core/src/remix/" + filename
        if files.get(path, b"").replace(b"\r\n", b"\n") != expected.encode("ascii"):
            errors.append(f"{path}: expected reproducible synthetic scenarios")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"checked {len(files)} files")
    if args.zip:
        output = ROOT / "out/IGMP-source-candidate.zip"
        output.parent.mkdir(exist_ok=True)
        with ZipFile(output, "w") as archive:
            for name, data in files.items():
                info = ZipInfo("IGMP/" + name)
                info.external_attr = (0o100755 if name.endswith(".sh") else 0o100644) << 16
                archive.writestr(info, data, compress_type=ZIP_DEFLATED)
        print(hashlib.sha256(output.read_bytes()).hexdigest(), output.name)


if __name__ == "__main__":
    main()
