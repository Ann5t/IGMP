#!/bin/sh
# Local, unsigned desktop bundles. Never copy the user profile into a package.
set -eu
cd "$(dirname "$0")/.."
mkdir -p out
case "$(uname -s)" in
Linux)
  # Use the same signed snapshot and checks as the Windows installer.
  exec python3 -B tools/preview.py --packages "$@"
  ;;
Darwin)
  cargo build --locked --release -p igmp
  bundle="out/IGMP.app/Contents"
  mkdir -p "$bundle/MacOS"
  install -m 755 target/release/igmp "$bundle/MacOS/igmp"
  version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
  cat > "$bundle/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>igmp</string>
<key>CFBundleIdentifier</key><string>dev.igmp.desktop</string>
<key>CFBundleName</key><string>IGMP</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
  plutil -lint "$bundle/Info.plist"
  codesign --force --sign - out/IGMP.app
  codesign --verify out/IGMP.app
  ;;
*) echo "Desktop target not supported by this script" >&2; exit 1;;
esac
