#!/bin/bash
# Local builds are ad hoc signed. Set SIGN_IDENTITY to a Developer ID Application
# certificate. Only an explicit NOTARY_PROFILE requests submission to Apple.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -n ${NOTARY_PROFILE:-} && -z ${SIGN_IDENTITY:-} ]]; then
  echo "Set SIGN_IDENTITY before requesting notarization" >&2; exit 2
fi
arch=${1:-$(uname -m)}
case "$arch" in
  arm64) target=aarch64-apple-darwin ;;
  x86_64) target=x86_64-apple-darwin ;;
  *) echo "Expected arm64 or x86_64" >&2; exit 2 ;;
esac
# Rust panic locations can retain absolute paths even after stripping symbols.
remap=$(python3 -c '
import json, os
paths = [(os.path.expanduser("~"), "~"), (os.getcwd(), "gitrill")]
if os.getenv("CARGO_HOME"):
    paths.append((os.path.abspath(os.environ["CARGO_HOME"]), "cargo"))
print(json.dumps([f"--remap-path-prefix={src}={dst}" for src, dst in paths], ensure_ascii=False))
')
cargo --config "build.rustflags=$remap" build --locked --release -p gitrill-app --bin gitrill --target "$target"
bin="${CARGO_TARGET_DIR:-target}/$target/release/gitrill"
[[ $(lipo -archs "$bin") = "$arch" ]]
if LC_ALL=C grep -aFq -- "$HOME/" "$bin"; then
  echo 'Home directory found in executable. Check custom Rust flags before packaging.' >&2
  exit 1
fi
out=$(python3 -B scripts/package.py path macos "$arch")
mkdir -p "$out"
tmp=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
app="$tmp/disk/GitRill.app"
mkdir -p "$app/Contents/"{MacOS,Resources} "$tmp/AppIcon.iconset"
install -m755 "$bin" "$app/Contents/MacOS/"
version=$(python3 -B scripts/package.py version)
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
<key>NSHumanReadableCopyright</key><string>$("$bin" --copyright)</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
if [[ -n ${SIGN_IDENTITY:-} ]]; then
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
archive=$(python3 -B scripts/package.py path macos "$arch" app.zip)
archive=${archive##*/}
dmg=$(python3 -B scripts/package.py path macos "$arch" installer.dmg)
dmg=${dmg##*/}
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
ln -s /Applications "$tmp/disk/Applications"
hdiutil create -quiet -fs HFS+ -format UDZO -volname GitRill -srcfolder "$tmp/disk" "$tmp/$dmg"
if [[ -n ${SIGN_IDENTITY:-} ]]; then
  codesign --timestamp --sign "$SIGN_IDENTITY" "$tmp/$dmg"
fi
if [[ -n ${NOTARY_PROFILE:-} ]]; then
  xcrun notarytool submit "$tmp/$dmg" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$tmp/$dmg"
  xcrun stapler validate "$tmp/$dmg"
fi
hdiutil verify -quiet "$tmp/$dmg"
(cd "$tmp" && for file in "$archive" "$dmg"; do shasum -a 256 "$file" >"$file.sha256"; done)
mv "$tmp/$archive" "$tmp/$dmg" "$tmp/"*.sha256 "$out/"
if [[ "$arch" = "$(uname -m)" ]]; then
  mkdir -p target/local
  rm -rf target/local/GitRill.app
  mv "$app" target/local/
fi
printf '%s\n' "$out/$archive" "$out/$dmg"
