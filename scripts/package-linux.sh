#!/usr/bin/env bash
# Native build by default. A supplied binary must be runnable (including via emulation).
set -euo pipefail
# The Debian control directory and shared data must be readable on installation.
umask 022
cd "$(dirname "$0")/.."
if [[ $# = 0 ]]; then
  cargo build --locked --release -p gitrill-app --bin gitrill
fi
bin=${1:-${CARGO_TARGET_DIR:-target}/release/gitrill}
version=$(python3 -B scripts/package.py version)
[[ $("$bin" --version) = "gitrill $version" ]]
case "$(LC_ALL=C readelf -h "$bin" | awk '/Machine:/{print $NF}')" in
  X86-64) arch=x86_64; deb=amd64; digest=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  AArch64) arch=aarch64; deb=arm64; digest=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "Unsupported Linux binary" >&2; exit 2 ;;
esac
out=$(python3 -B scripts/package.py path linux "$arch")
[[ $("$bin" --copyright) = "Copyright © 2026 GitRill contributors" ]]
mkdir -p "$out"
tmp=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
archive=$(python3 -B scripts/package.py path linux "$arch" portable.tar.gz)
name=${archive##*/}
name=${name%.tar.gz}
tree="$tmp/$name"
install -Dm755 "$bin" "$tree/bin/gitrill"
install -Dm644 logo.png "$tree/share/icons/hicolor/1024x1024/apps/gitrill.png"
python3 -B scripts/package.py stage "$tree/share/doc/gitrill"
printf "archive\n%s\n" "$version" >"$tree/share/doc/gitrill/gitrill.install"
desktop=cn.airnan.gitrill.desktop
mkdir -p "$tree/share/applications"
cat >"$tree/share/applications/$desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=GitRill
Exec=gitrill %f
Icon=gitrill
Terminal=false
Categories=Development;RevisionControl;
DESKTOP
desktop-file-validate "$tree/share/applications/$desktop"
install -m755 scripts/install-linux.sh "$tree/install.sh"
tar --owner=0 --group=0 -czf "$tmp/$name.tar.gz" -C "$tmp" "$name"
python3 -B scripts/package.py verify linux "$tmp/$name.tar.gz"
# Share an identical /usr tree across native packages and the AppImage.
mkdir -p "$tmp/deb/DEBIAN" "$tmp/deb/usr"
cp -a "$tree/bin" "$tree/share" "$tmp/deb/usr/"
printf "system\n" >"$tmp/deb/usr/share/doc/gitrill/gitrill.install"
glibc=$(readelf --version-info "$bin" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
cat >"$tmp/deb/DEBIAN/control" <<CONTROL
Package: gitrill
Version: $version
Architecture: $deb
Maintainer: GitRill contributors <Airnan946@users.noreply.github.com>
Section: devel
Priority: optional
Depends: git (>= 2.25.1), libc6 (>= ${glibc#GLIBC_}), libgcc-s1, libfontconfig1, libwayland-client0, libxkbcommon-x11-0, libx11-xcb1, libxcursor1, libxi6, libxrandr2
Description: Desktop Git client for history, staging and branch management
CONTROL
dpkg-deb --root-owner-group --build "$tmp/deb" "$tmp/$name.deb"
rpmbuild -bb --target "$arch" --define "_topdir $tmp/rpm" \
  --define "app_version $version" --define "payload $tmp/deb/usr" \
  --define '_build_id_links none' --define '__strip /bin/true' scripts/gitrill.spec
mv "$tmp/rpm/RPMS/$arch/"*.rpm "$tmp/$name.rpm"

# Pin the Type 2 runtime and verify it before embedding or executing it.
runtime=${APPIMAGE_RUNTIME:-"$tmp/runtime"}
if [[ -z ${APPIMAGE_RUNTIME:-} ]]; then
  curl -fsSL --retry 3 "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" -o "$runtime"
fi
printf '%s  %s\n' "$digest" "$runtime" | sha256sum -c -
app="$tmp/AppDir"
mkdir "$app"
cp -a "$tmp/deb/usr" "$app/"
printf "appimage\n" >"$app/usr/share/doc/gitrill/gitrill.install"
cp "$tree/share/applications/$desktop" "$app/"
cp logo.png "$app/gitrill.png"
cp scripts/LICENSE-AppImage-runtime "$app/usr/share/doc/gitrill/"
ln -s gitrill.png "$app/.DirIcon"
ln -s usr/bin/gitrill "$app/AppRun"
mksquashfs "$app" "$tmp/payload" -all-root -noappend -no-progress -comp zstd
cat "$runtime" "$tmp/payload" >"$tmp/$name.AppImage"
chmod 755 "$tmp/$name.AppImage"
[[ $("$tmp/$name.AppImage" --appimage-extract-and-run --version) = "gitrill $version" ]]
for kind in portable.AppImage package.deb package.rpm portable.tar.gz; do
  dest=$(python3 -B scripts/package.py path linux "$arch" "$kind")
  mv "$tmp/$name.${kind#*.}" "$dest"
  (cd "$out" && sha256sum "${dest##*/}" >"$dest.sha256")
done
