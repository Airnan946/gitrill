#!/bin/bash
# Check both images without launching a second GUI instance.
set -euo pipefail
cd "$(dirname "$0")/.."
arch=${1:-$(uname -m)}
version=$(python3 -B scripts/package.py version)
archive=$(python3 -B scripts/package.py path macos "$arch" app.zip)
dmg=$(python3 -B scripts/package.py path macos "$arch" installer.dmg)
(cd "${archive%/*}" && shasum -a 256 -c "${archive##*/}.sha256" "${dmg##*/}.sha256")
tmp=$(mktemp -d)
trap 'if [[ -e "$tmp/disk/GitRill.app" ]]; then hdiutil detach "$tmp/disk" || exit 1; fi; rm -rf "$tmp"' EXIT
ditto -x -k "$archive" "$tmp/unpacked"
mkdir "$tmp/disk"
hdiutil attach -readonly -nobrowse -mountpoint "$tmp/disk" "$dmg"
[[ $(readlink "$tmp/disk/Applications") = /Applications ]]
app="$tmp/disk/GitRill.app"
codesign --verify --strict --deep "$app"
diff -qr "$tmp/unpacked/GitRill.app" "$app"
[[ $(lipo -archs "$app/Contents/MacOS/gitrill") = "$arch" ]]
[[ $("$app/Contents/MacOS/gitrill" --version) = "gitrill $version" ]]
[[ $(plutil -extract NSHumanReadableCopyright raw "$app/Contents/Info.plist") = "Copyright © 2026 GitRill contributors" ]]
hdiutil detach "$tmp/disk"
