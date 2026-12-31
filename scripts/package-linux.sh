#!/usr/bin/env bash
# Run in the workspace root. Pass an existing binary to package a previously built artifact.
set -euo pipefail
if [[ $# = 0 ]]; then
  cargo build --workspace --locked --release
fi
bin=${1:-target/release/gitrill}
version=$("$bin" --version | awk '{print $2}')
out=target/package
mkdir -p "$out"
tmp=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
name=gitrill-$version-linux-$(uname -m)
tree="$tmp/$name"
install -Dm755 "$bin" "$tree/bin/gitrill"
strip "$tree/bin/gitrill"
mkdir -p "$tree/share/applications" "$tree/share/doc/gitrill"
python3 -B scripts/package.py stage "$tree/share/doc/gitrill"
cat >"$tree/share/applications/cn.airnan.gitrill.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=GitRill
Exec=gitrill %f
Icon=git
Terminal=false
Categories=Development;RevisionControl;
DESKTOP
"$tree/bin/gitrill" --version
tar czf "$tmp/$name.tar.gz" -C "$tmp" "$name"
python3 -B scripts/package.py verify linux "$tmp/$name.tar.gz"
mv "$tmp/$name.tar.gz" "$out/"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
