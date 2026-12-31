#!/bin/sh
# Install this archive into the current user's XDG data directory.
set -eu
cd "$(dirname "$0")"
bin="$HOME/.local/bin"
share=${XDG_DATA_HOME:-"$HOME/.local/share"}
case "$bin" in
  /*) ;;
  *) echo "HOME must be absolute" >&2; exit 1 ;;
esac
case "$bin" in
  *[\"\$\`%\\]*|*'
'*) echo "Unsupported character in desktop entry path" >&2; exit 1 ;;
esac
install -Dm755 bin/gitrill "$bin/gitrill"
for item in share/doc/gitrill/*; do
  install -Dm644 "$item" "$share/doc/gitrill/${item##*/}"
done
printf "user\n%s\n%s\n" "$bin" "$share" >"$share/doc/gitrill/gitrill.install"
icon=icons/hicolor/1024x1024/apps/gitrill.png
install -Dm644 "share/$icon" "$share/$icon"
desktop=applications/cn.airnan.gitrill.desktop
mkdir -p "$share/applications"
while IFS= read -r line; do
  case "$line" in
    Exec=*) printf 'Exec="%s/gitrill" %%f\n' "$bin" ;;
    *) printf '%s\n' "$line" ;;
  esac
done <"share/$desktop" >"$share/$desktop"
printf 'Installed %s/gitrill\n' "$bin"
