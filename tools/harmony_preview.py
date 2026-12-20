"""Assemble a local ARM64 HarmonyOS debug project. Signing stays in DevEco."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from zipfile import ZipFile

from runtime_notices import DEFAULT_SOUNDSCAPES, ROOT, check

SOURCE = ROOT / "platforms/harmony/project"
TRIPLE = "aarch64-unknown-linux-ohos"
ABI = "arm64-v8a"
LIB = f"libs/{ABI}/libigmp_harmony.so"
RAW = "resources/rawfile/"
# Deliberately omit IDE state, signing material and all developer assets.
TEMPLATE = (
    "oh-package.json5", "hvigorfile.ts", "hvigor/hvigor-config.json5",
    "AppScope/app.json5", "AppScope/resources/base/element/string.json",
    "AppScope/resources/base/media/app_icon.svg",
    "entry/oh-package.json5", "entry/oh-package-lock.json5", "entry/hvigorfile.ts",
    "entry/build-profile.json5", "entry/src/main/module.json5",
    "entry/src/main/cpp/types/libigmp_harmony/Index.d.ts",
    "entry/src/main/cpp/types/libigmp_harmony/oh-package.json5",
    "entry/src/main/ets/entryability/EntryAbility.ets",
    "entry/src/main/ets/entryability/Imports.ets", "entry/src/main/ets/entryability/Session.ets",
    "entry/src/main/ets/pages/Index.ets", "entry/src/main/resources/base/element/color.json",
    "entry/src/main/resources/base/profile/main_pages.json",
)


def inventory(library):
    """Read only the just-verified bundle, never a whole companion checkout."""
    catalog = library / "catalog.json"
    entries = {"library/catalog.json": sha256(catalog.read_bytes()).hexdigest()}
    for blob in (library / "blobs").iterdir():
        if (not re.fullmatch("[a-f0-9]{64}", blob.name) or blob.is_symlink()
                or not blob.is_file() or sha256(blob.read_bytes()).hexdigest() != blob.name):
            raise ValueError("Unexpected or damaged bundle object")
        entries["library/blobs/" + blob.name] = blob.name
    return entries


def verify(hap, library, notices, binary, soundscapes=None):
    check(notices, "harmony", soundscapes)
    files = inventory(library)
    files["LICENSE"] = sha256((ROOT / "LICENSE").read_bytes()).hexdigest()
    files["THIRD-PARTY.zip"] = sha256(notices.read_bytes()).hexdigest()
    expected = {"module.json", "resources.index", LIB, "resources/base/media/app_icon.svg",
                "resources/base/profile/main_pages.json", "ets/modules.abc", "pack.info",
                *(RAW + name for name in files)}
    optional = {"ets/sourceMaps.map", "pkgSdkInfo.json"}
    with ZipFile(hap) as bundle:
        names = set(bundle.namelist())
        if (len(names) != len(bundle.infolist()) or expected - names or names - expected - optional
                or not bundle.getinfo("ets/modules.abc").file_size):
            raise ValueError("Unexpected HAP contents")
        header = json.loads(bundle.read("module.json"))
        app, module = header["app"], header["module"]
        identity = json.loads((SOURCE / "AppScope/app.json5").read_bytes())["app"]
        if (any(app[k] != identity[k] for k in ("bundleName", "versionCode", "versionName"))
                or not app["debug"] or app["compileSdkType"] != "HarmonyOS"
                or app["minAPIVersion"] != 60000020
                or {p["name"] for p in module["requestPermissions"]} != {
                    "ohos.permission.INTERNET", "ohos.permission.KEEP_BACKGROUND_RUNNING"}
                or module["abilities"][0]["backgroundModes"] != ["audioPlayback"]):
            raise ValueError("Unexpected application, SDK or permissions")
        so = bundle.read(LIB)
        if (so != binary.read_bytes() or so[:6] != b"\x7fELF\x02\x01" or so[18:20] != b"\xb7\x00"
                or b"libohaudio.so\0" not in so or b"napi_module_register\0" not in so
                or b"libaaudio.so\0" in so or b"JNI_OnLoad\0" in so):
            raise ValueError("Expected the native ARM64 OHAudio library")
        for path, digest in files.items():
            if sha256(bundle.read(RAW + path)).hexdigest() != digest:
                raise ValueError(f"Unexpected packaged resource {path}")
        if bundle.testzip():
            raise ValueError("Corrupt package")
    print(f"Verified {len(files)-3} library objects, permissions and ARM64 OHAudio binary")


def build(project, catalog, notices, studio, toolchain, soundscapes=None):
    if project.exists():
        raise FileExistsError("Choose a new project directory to preserve your signing configuration")
    check(notices, "harmony", soundscapes)
    pin = (catalog / "public.hex").read_text(encoding="ascii").strip()
    if not re.fullmatch("[a-f0-9]{64}", pin):
        raise ValueError("Expected a local preview public key")
    native = studio / "sdk/default/openharmony/native"
    llvm = native / "llvm/bin"
    tools = studio / "tools"
    clang = str(llvm / "clang.exe")
    if not Path(clang).is_file():
        raise FileNotFoundError("Check --studio and the HarmonyOS native SDK")
    cargo = ["cargo", *([f"+{toolchain}"] if toolchain else [])]
    env = {k: v for k, v in os.environ.items() if not k.startswith("IGMP_")}
    env.update(JAVA_HOME=str(studio / "jbr"), DEVECO_SDK_HOME=str(studio / "sdk"),
               PATH=os.pathsep.join(map(str, (tools / "node", tools / "ohpm/bin",
                                             tools / "hvigor/bin", studio / "jbr/bin", env["PATH"]))))
    sysroot = (native / "sysroot").as_posix()
    target = ROOT / "target/ohos"
    cross = dict(env, IGMP_OHOS_KEY=pin, CARGO_TARGET_DIR=str(target),
                 CC_SHELL_ESCAPED_FLAGS="1", CC_aarch64_unknown_linux_ohos=clang,
                 AR_aarch64_unknown_linux_ohos=str(llvm / "llvm-ar.exe"),
                 CFLAGS_aarch64_unknown_linux_ohos=f'--target=aarch64-linux-ohos --sysroot="{sysroot}"',
                 CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER=clang,
                 CARGO_ENCODED_RUSTFLAGS="\x1f".join((
                     "-C", "link-arg=--target=aarch64-linux-ohos", "-C", f"link-arg=--sysroot={sysroot}",
                     f"--remap-path-prefix={Path.home()}=/build")))
    project.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=project.parent, prefix=".igmp-") as temp:
        stage = Path(temp) / "project"
        raw = stage / "entry/src/main/resources/rawfile"
        raw.mkdir(parents=True)
        subprocess.run([*cargo, "run", "--release", "--locked", "-p", "igmp-player",
                        "--example", "bundle", "--", catalog, raw / "library"],
                       cwd=ROOT, env=env, check=True)
        subprocess.run([*cargo, "build", "--target", TRIPLE, "--release", "--locked", "--lib",
                        "-p", "igmp-harmony"], cwd=ROOT, env=cross, check=True)
        for name in TEMPLATE:
            dest = stage / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(SOURCE / name, dest)
        shutil.copyfile(SOURCE / "build-profile.template.json5", stage / "build-profile.json5")
        shutil.copyfile(ROOT / "LICENSE", raw / "LICENSE")
        shutil.copyfile(notices, raw / "THIRD-PARTY.zip")
        binary = stage / "entry" / LIB
        binary.parent.mkdir(parents=True)
        subprocess.run([llvm / "llvm-strip.exe", "-o", binary,
                        target / TRIPLE / "release" / binary.name], check=True)
        stage.rename(project)
    # Always build at its final path because hvigor records absolute paths.
    subprocess.run([tools / "ohpm/bin/ohpm.bat", "install"], cwd=project, env=env, check=True)
    subprocess.run([tools / "hvigor/bin/hvigorw.bat", "--mode", "module", "-p", "product=default",
                    "-p", "module=entry@default", "-p", "buildMode=debug", "assembleHap",
                    "--no-daemon"], cwd=project, env=env, check=True)
    hap = project / "entry/build/default/outputs/default/entry-default-unsigned.hap"
    verify(hap, project / "entry/src/main/resources/rawfile/library", notices, project / "entry" / LIB,
           soundscapes)
    print(f"Unsigned debug HAP: {hap}\nOpen {project} in DevEco to sign for your device.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", required=True, type=Path)
    parser.add_argument("--soundscapes", type=Path, default=DEFAULT_SOUNDSCAPES,
                        help="Soundscape checkout for the default catalog and dependency notices")
    parser.add_argument("--catalog", type=Path, help="Override the checkout's out/preview catalog")
    parser.add_argument("--notices", required=True, type=Path)
    parser.add_argument("--studio", type=Path, default=Path("C:/Program Files/Huawei/DevEco Studio"))
    parser.add_argument("--toolchain", help="Optional Rust toolchain with the OHOS target installed")
    args = parser.parse_args()
    catalog = args.catalog or args.soundscapes / "out/preview"
    build(args.project.absolute(), catalog.resolve(), args.notices.resolve(),
          args.studio.resolve(), args.toolchain, args.soundscapes)


if __name__ == "__main__":
    main()
