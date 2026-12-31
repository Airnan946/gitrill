#!/bin/bash
# Local builds are ad hoc signed. Set SIGN_IDENTITY to a Developer ID Application
# certificate. Only an explicit NOTARY_PROFILE requests submission to Apple.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -n ${NOTARY_PROFILE:-} && -z ${SIGN_IDENTITY:-} ]]; then
  echo "Set SIGN_IDENTITY before requesting notarization" >&2; exit 2
fi
# Rust panic locations can retain absolute paths even after stripping symbols.
remap=$(python3 -c '
import json, os
paths = [(os.path.expanduser("~"), "~"), (os.getcwd(), "gitrill")]
if os.getenv("CARGO_HOME"):
    paths.append((os.path.abspath(os.environ["CARGO_HOME"]), "cargo"))
print(json.dumps([f"--remap-path-prefix={src}={dst}" for src, dst in paths], ensure_ascii=False))
')
cargo --config "build.rustflags=$remap" build --locked --release -p gitrill-app --bin gitrill
if LC_ALL=C grep -aFq -- "$HOME/" target/release/gitrill; then
  echo 'Home directory found in executable. Check custom Rust flags before packaging.' >&2
  exit 1
fi
out="$PWD/target/package"
mkdir -p "$out"
tmp=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
app="$tmp/GitRill.app"
mkdir -p "$app/Contents/"{MacOS,Resources} "$tmp/AppIcon.iconset"
install -m755 target/release/gitrill "$app/Contents/MacOS/"
version=$("$app/Contents/MacOS/gitrill" --version | awk '{print $2}')
swift scripts/icon.swift "$tmp/AppIcon.iconset"
iconutil -c icns "$tmp/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
python3 -B scripts/package.py stage "$app/Contents/Resources"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>GitRill</string>
<key>CFBundleDisplayName</key><string>GitRill</string>
<key>CFBundleIdentifier</key><string>cn.airnan.gitrill</string>
<key>CFBundleExecutable</key><string>gitrill</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
if [[ -n ${SIGN_IDENTITY:-} ]]; then
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
archive="gitrill-$version-macOS-$(uname -m).zip"
if [[ -n ${NOTARY_PROFILE:-} ]]; then
  ditto -c -k --keepParent "$app" "$tmp/upload.zip"
  python3 -B scripts/package.py verify macos "$tmp/upload.zip"
  xcrun notarytool submit "$tmp/upload.zip" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  spctl --assess --type execute --verbose "$app"
fi
codesign --verify --deep --strict --verbose "$app"
ditto -c -k --keepParent "$app" "$tmp/$archive"
python3 -B scripts/package.py verify macos "$tmp/$archive"
rm -rf "$out/GitRill.app"
mv "$app" "$tmp/$archive" "$out/"
(cd "$out" && shasum -a 256 "$archive" >"$archive.sha256")
echo "$out/$archive"
