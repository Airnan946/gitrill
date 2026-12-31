#!/usr/bin/env bash
# Exercise the Ubuntu-built RPM on the matching Fedora architecture.
set -euo pipefail
packages=$(cd "$1" && pwd -P)
cd "$(dirname "$0")/.."
version=$2
case "$(uname -m)" in
  x86_64) arch=x64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) exit 2 ;;
esac
file="gitrill-v$version-linux-$arch-package.rpm"
# Fedora 44 multi-architecture image. Only the RPM set and smoke test are shared.
image=registry.fedoraproject.org/fedora:44@sha256:e1afb06c0420343a45578049df3082360d0b1ca5e31f320d4bef3a4697f76aca
docker run --rm -i \
  --mount "type=bind,src=$packages,dst=/packages,readonly" \
  --mount "type=bind,src=$PWD/scripts/smoke-wayland.sh,dst=/smoke.sh,readonly" \
  "$image" bash -seu -o pipefail -- "$file" "$version" <<'FEDORA'
cd /packages
file=$1
version=$2
sha256sum --check "$file.sha256"
test "$(rpm -qp --qf '%{NAME} %{VERSION} %{ARCH}' "$file")" = "gitrill $version $(uname -m)"
if rpm -q gitrill >/dev/null; then exit 1; fi
# Fedora's container sets tsflags=nodocs. Include the shipped notices and
# installation marker just as on the full desktop.
dnf -y --setopt=tsflags= --repo=fedora,updates --setopt=install_weak_deps=False install \
  desktop-file-utils procps-ng weston google-noto-sans-cjk-vf-fonts "/packages/$file"
rpm -V gitrill
test "$(rpm -q --qf '%{VERSION}-%{RELEASE}' gitrill)" = "$version-1"
test "$(/usr/bin/gitrill --version)" = "gitrill $version"
test "$(cat /usr/share/doc/gitrill/gitrill.install)" = system
test -s /usr/share/doc/gitrill/Notices.txt
desktop-file-validate /usr/share/applications/cn.airnan.gitrill.desktop
bash /smoke.sh /usr/bin/gitrill
dnf -y --setopt=tsflags= --disablerepo='*' reinstall "/packages/$file"
rpm -V gitrill
test -s /usr/share/doc/gitrill/Notices.txt
dnf -y --disablerepo='*' remove --no-autoremove gitrill
if rpm -q gitrill >/dev/null; then exit 1; fi
test ! -e /usr/bin/gitrill
test ! -e /usr/share/applications/cn.airnan.gitrill.desktop
test ! -e /usr/share/doc/gitrill/gitrill.install
FEDORA
