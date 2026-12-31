#!/bin/bash
# Check both images without launching a second GUI instance.
set -euo pipefail
cd "$(dirname "$0")/.."
arch=${1:-$(uname -m)}
version=$(python3 -B scripts/package.py version)
base="gitrill-$version-macOS-$arch"
(cd target/package && shasum -a 256 -c "$base.zip.sha256" "$base.dmg.sha256")
tmp=$(mktemp -d)
trap 'if [[ -e "$tmp/disk/GitRill.app" ]]; then hdiutil detach "$tmp/disk" || exit 1; fi; rm -rf "$tmp"' EXIT
ditto -x -k "target/package/$base.zip" "$tmp/unpacked"
mkdir "$tmp/disk"
hdiutil attach -readonly -nobrowse -mountpoint "$tmp/disk" "target/package/$base.dmg"
[[ $(readlink "$tmp/disk/Applications") = /Applications ]]
app="$tmp/disk/GitRill.app"
codesign --verify --strict --deep "$app"
diff -qr "$tmp/unpacked/GitRill.app" "$app"
[[ $(lipo -archs "$app/Contents/MacOS/gitrill") = "$arch" ]]
[[ $("$app/Contents/MacOS/gitrill" --version) = "gitrill $version" ]]
hdiutil detach "$tmp/disk"
