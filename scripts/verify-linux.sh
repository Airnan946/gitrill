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
archive=$(python3 -B scripts/package.py path linux "$arch" portable.tar.gz)
base=${archive%.tar.gz}
name=${base##*/}
debfile=$(python3 -B scripts/package.py path linux "$arch" package.deb)
rpmfile=$(python3 -B scripts/package.py path linux "$arch" package.rpm)
(cd "${archive%/*}" && sha256sum -c -- *.sha256)
[[ $(dpkg-deb -f "$debfile" Version) = "$version" ]]
[[ $(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$rpmfile") = "$version-1" ]]
python3 -B scripts/package.py verify linux "$base.tar.gz"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar xzf "$base.tar.gz" -C "$tmp"
printf 'archive\n%s\n' "$version" | cmp - "$tmp/$name/share/doc/gitrill/gitrill.install"
[[ $(dpkg-deb -f "$debfile" Architecture) = "$deb" ]]
[[ $(rpm -qp --qf '%{ARCH}' "$rpmfile") = "$arch" ]]
dpkg-deb -f "$debfile" Depends | grep -F "libwayland-client0"
rpm -qpR "$rpmfile" | grep -Fx "libwayland-client.so.0()(64bit)"
dpkg-deb -x "$debfile" "$tmp/deb"
mkdir "$tmp/rpm"
(cd "$tmp/rpm" && rpm2cpio "$rpmfile" | cpio -idm --quiet)
(cd "$tmp" && "$base.AppImage" --appimage-extract >/dev/null)
cmp scripts/LICENSE-AppImage-runtime "$tmp/squashfs-root/usr/share/doc/gitrill/LICENSE-AppImage-runtime"
for dest in deb rpm squashfs-root; do
  root="$tmp/$dest/usr"
  marker=system
  if [[ $dest == squashfs-root ]]; then marker=appimage; fi
  printf '%s\n' "$marker" | cmp - "$root/share/doc/gitrill/gitrill.install"
  cmp "$root/bin/gitrill" "$tmp/$name/bin/gitrill"
  for file in "$tmp/$name/share/doc/gitrill/"*; do
    [[ ${file##*/} == gitrill.install ]] && continue
    cmp "$file" "$root/share/doc/gitrill/${file##*/}"
  done
  [[ $("$root/bin/gitrill" --version) = "gitrill $version" ]]
  desktop-file-validate "$root/share/applications/cn.airnan.gitrill.desktop"
done
export HOME="$tmp/test user"
export XDG_DATA_HOME="$HOME/custom data"
for phase in clean upgrade; do
  "$tmp/$name/install.sh"
  printf 'user\n%s\n%s\n' "$HOME/.local/bin" "$XDG_DATA_HOME" | cmp - "$XDG_DATA_HOME/doc/gitrill/gitrill.install"
  [[ $("$HOME/.local/bin/gitrill" --version) = "gitrill $version" ]]
  entry="$XDG_DATA_HOME/applications/cn.airnan.gitrill.desktop"
  desktop-file-validate "$entry"
  grep -Fqx "Exec=\"$HOME/.local/bin/gitrill\" %f" "$entry"
  echo "$arch $phase passed"
done
