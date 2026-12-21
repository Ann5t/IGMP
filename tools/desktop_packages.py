"""Package the verified tree created by preview.py, without a compiler or a profile at runtime."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile

from runtime_notices import check as check_notices

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parent


def version():
    raw = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf8"))
    value = raw["workspace"]["package"]["version"].removesuffix("-dev").removesuffix("-preview.1")
    if not re.fullmatch(r"\d+\.\d+\.\d+", value):
        raise ValueError("Expected a numeric preview version")
    return value


def payload(stage, windows, soundscapes=None):
    """Only use a fresh, explicitly staged app, never the preview signing directory."""
    top = {"LICENSE", "README.md", "THIRD-PARTY.zip", "library/catalog.json"}
    top |= {"IGMP.exe"} if windows else {"igmp", "igmp.png"}
    paths = []
    for p in sorted(stage.rglob("*")):
        name = p.relative_to(stage).as_posix()
        if p.is_symlink() or (hasattr(p, "is_junction") and p.is_junction()) or not p.resolve().is_relative_to(stage):
            raise ValueError("Link in staging directory")
        if p.is_dir() and name in ("library", "library/blobs"):
            continue
        if not p.is_file() or (name not in top and not re.fullmatch(r"library/blobs/[0-9a-f]{64}", name)):
            raise ValueError(f"Unexpected package file: {name}")
        if name.startswith("library/blobs/"):
            with p.open("rb") as src:
                if hashlib.file_digest(src, "sha256").hexdigest() != p.name:
                    raise ValueError("Soundscape payload changed after verification")
        paths.append(p)
    if not top <= {p.relative_to(stage).as_posix() for p in paths} or len(paths) <= len(top):
        raise ValueError("Incomplete listening preview")
    check_notices(stage / "THIRD-PARTY.zip", "windows" if windows else "linux", soundscapes)
    return paths


def retired_blobs(stage):
    """Unmodified app files retired from the 0.1.21–23 Windows distributions."""
    previous = (TOOLS / "windows-legacy-blobs.txt").read_text(encoding="ascii").splitlines()
    if not all(re.fullmatch(r"[a-f0-9]{64}", name) for name in previous):
        raise ValueError("Invalid legacy file digest")
    return sorted(set(previous) - {p.name for p in (stage / "library/blobs").iterdir()})


def windows_installer(stage, out, number, *, test=False):
    compiler = shutil.which("ISCC.exe")
    if not compiler:
        for name in ("LOCALAPPDATA", "ProgramFiles(x86)", "ProgramFiles"):
            if os.environ.get(name):
                directory = Path(os.environ[name])
                if name == "LOCALAPPDATA":
                    directory /= "Programs"
                file = directory / "Inno Setup 6/ISCC.exe"
                if file.is_file():
                    compiler = str(file)
                    break
    if not compiler:
        raise RuntimeError("Install Inno Setup 6 or add ISCC.exe to PATH")
    with tempfile.TemporaryDirectory(dir=out) as temp:
        retired = Path(temp) / "retired.txt"
        retired.write_text("".join(f"{h}\n" for h in retired_blobs(stage)), encoding="ascii")
        subprocess.run([compiler, "/Q", f"/O{out}", f"/DStage={stage}", f"/DRetired={retired}",
                        f"/DProductVersion={number}", *(["/DTestInstall=1"] if test else []),
                        str(TOOLS / "windows-preview.iss")], check=True)


def debian(stage, out, number, files):
    import platform
    if platform.machine() != "x86_64":
        raise ValueError("The preview package is currently for x86-64 Linux")
    info = subprocess.check_output(["readelf", "--version-info", str(stage / "igmp")], text=True)
    required = max(tuple(map(int, x.split("."))) for x in re.findall(r"\bGLIBC_([0-9.]+)", info))
    libc = ".".join(map(str, required))
    directory = out / "debian"
    app = directory / "usr/lib/igmp"
    doc = directory / "usr/share/doc/igmp"
    launcher = directory / "usr/share/applications/igmp.desktop"
    icon = directory / "usr/share/icons/hicolor/256x256/apps/igmp.png"
    for d in [app, doc, launcher.parent, icon.parent, directory / "usr/bin", directory / "DEBIAN"]:
        d.mkdir(parents=True, exist_ok=True)
    for path in files:
        relative = path.relative_to(stage)
        if relative.name == "igmp.png":
            dest = icon
        elif relative.name in ("LICENSE", "README.md", "THIRD-PARTY.zip"):
            dest = doc / ("copyright" if relative.name == "LICENSE" else relative.name)
        else:
            dest = app / relative
        dest.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(path, dest)
        dest.chmod(0o755 if dest == app / "igmp" else 0o644)
    (directory / "usr/bin/igmp").symlink_to("../lib/igmp/igmp")
    launcher.write_text(
        "[Desktop Entry]\nType=Application\nName=IGMP\nGenericName=Soundscape player\n"
        "GenericName[zh_CN]=声景播放器\nComment=Listen to evolving soundscapes\n"
        "Comment[zh_CN]=播放随环境变化的音乐和声音\nExec=/usr/bin/igmp\n"
        "Icon=igmp\nTerminal=false\nCategories=AudioVideo;Audio;Player;\n",
        encoding="utf8")
    (directory / "DEBIAN/control").write_text(
        f"Package: igmp\nVersion: {number}~preview1\nArchitecture: amd64\n"
        "Section: sound\nPriority: optional\n"
        "Maintainer: IGMP contributors <62377256+Ann5t@users.noreply.github.com>\n"
        f"Depends: libc6 (>= {libc}), libgcc-s1, libasound2t64 | libasound2, "
        "libfontconfig1, libxkbcommon0, libx11-6, libxcursor1\n"
        "Recommends: fonts-noto-cjk, libxkbcommon-x11-0, libwayland-client0\n"
        "Homepage: https://github.com/Ann5t/IGMP\n"
        "Description: IGMP soundscape player (listening preview)\n"
        " Plays locally simulated soundscapes with two included previews.\n",
        encoding="utf8")
    for d in (directory, *directory.rglob("*")):
        if d.is_dir():
            d.chmod(0o755)
    target = out / f"IGMP-{number}-Linux-amd64.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "-z2", "--build",
                    directory, target], check=True)
    subprocess.run(["dpkg-deb", "--info", target], check=True)


def package(stage, soundscapes=None):
    windows = os.name == "nt"
    if not windows and sys.platform != "linux":
        raise ValueError("Use --portable alone on this platform")
    stage = stage.resolve(strict=True)
    files = payload(stage, windows, soundscapes)
    number = version()
    stem = f"IGMP-{number}-" + ("Windows-x64" if windows else "Linux-x86_64")
    with tempfile.TemporaryDirectory(dir=stage.parent) as tmp:
        out = Path(tmp)
        if windows:
            with ZipFile(out / (stem + ".zip"), "w", ZIP_DEFLATED) as archive:
                for path in files:
                    archive.write(path, Path(stem) / path.relative_to(stage))
            windows_installer(stage, out, number)
        else:
            def normalize(header):
                header.uid = header.gid = 0
                header.uname = header.gname = "root"
                return header
            with tarfile.open(out / (stem + ".tar.gz"), "w:gz") as archive:
                for path in files:
                    archive.add(path, Path(stem) / path.relative_to(stage), filter=normalize)
            debian(stage, out, number, files)
        for file in sorted(out.iterdir()):
            if file.name == "debian" and not windows:
                continue
            if not file.is_file() or not file.name.startswith(f"IGMP-{number}-"):
                raise ValueError("Unexpected packaging output")
            file.replace(stage.parent / file.name)
            print(f"Built {file.name}")
