#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
arch=${1:-$(uname -m)}
case "$arch" in
  x86_64) deb=amd64 ;;
  aarch64) deb=arm64 ;;
  *) exit 2 ;;
esac
version=$(python3 -B scripts/package.py version)
name=gitrill-$version-linux-$arch
base="$PWD/target/package/$name"
(cd target/package && sha256sum -c "$name".{AppImage,deb,rpm,tar.gz}.sha256)
python3 -B scripts/package.py verify linux "$base.tar.gz"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar xzf "$base.tar.gz" -C "$tmp"
[[ $(dpkg-deb -f "$base.deb" Architecture) = "$deb" ]]
[[ $(rpm -qp --qf '%{ARCH}' "$base.rpm") = "$arch" ]]
dpkg-deb -f "$base.deb" Depends | grep -F "libwayland-client0"
rpm -qpR "$base.rpm" | grep -Fx "libwayland-client.so.0()(64bit)"
dpkg-deb -x "$base.deb" "$tmp/deb"
mkdir "$tmp/rpm"
(cd "$tmp/rpm" && rpm2cpio "$base.rpm" | cpio -idm --quiet)
(cd "$tmp" && "$base.AppImage" --appimage-extract >/dev/null)
cmp scripts/LICENSE-AppImage-runtime "$tmp/squashfs-root/usr/share/doc/gitrill/LICENSE-AppImage-runtime"
for dest in deb rpm squashfs-root; do
  root="$tmp/$dest/usr"
  cmp "$root/bin/gitrill" "$tmp/$name/bin/gitrill"
  for file in "$tmp/$name/share/doc/gitrill/"*; do
    cmp "$file" "$root/share/doc/gitrill/${file##*/}"
  done
  [[ $("$root/bin/gitrill" --version) = "gitrill $version" ]]
  desktop-file-validate "$root/share/applications/cn.airnan.gitrill.desktop"
done
export HOME="$tmp/test user"
export XDG_DATA_HOME="$HOME/.local/share"
for phase in clean upgrade; do
  "$tmp/$name/install.sh"
  [[ $("$HOME/.local/bin/gitrill" --version) = "gitrill $version" ]]
  entry="$XDG_DATA_HOME/applications/cn.airnan.gitrill.desktop"
  desktop-file-validate "$entry"
  grep -Fqx "Exec=\"$HOME/.local/bin/gitrill\" %f" "$entry"
  echo "$arch $phase passed"
done
