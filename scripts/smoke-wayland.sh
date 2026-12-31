#!/usr/bin/env bash
# Run the unpacked release with no X server or inherited Wayland socket.
set -euo pipefail
binary=$1
if pgrep -x gitrill > /dev/null; then
  echo "An existing GitRill instance is running" >&2
  exit 1
fi
dir=$(mktemp -d)
app=
compositor=
cleanup() {
  for pid in "$app" "$compositor"; do
    if [[ -n "$pid" ]]; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$dir"
}
trap cleanup EXIT
unset DISPLAY WAYLAND_SOCKET
export HOME="$dir" XDG_RUNTIME_DIR="$dir" WAYLAND_DISPLAY=gitrill-wayland
export XDG_SESSION_TYPE=wayland GITRILL_CONFIG_DIR="$dir/preferences"
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$dir/gitconfig"
mkdir -p "$GITRILL_CONFIG_DIR"
printf '%s\n' '{"auto_update_check":false}' >"$GITRILL_CONFIG_DIR/preferences.json"
weston --backend=headless-backend.so --socket="$WAYLAND_DISPLAY" --idle-time=0 &
compositor=$!
for _ in {1..100}; do
  kill -0 "$compositor"
  [[ -S "$dir/$WAYLAND_DISPLAY" ]] && break
  sleep 0.1
done
[[ -S "$dir/$WAYLAND_DISPLAY" ]]

repo="$dir/中文 project"
git init -q "$repo"
"$binary" "$repo" &
app=$!
for _ in {1..150}; do
  kill -0 "$app"
  if grep -qF "$repo" "$GITRILL_CONFIG_DIR/preferences.json" 2>/dev/null; then
    exit 0
  fi
  sleep 0.1
done
echo "Repository did not open on Wayland" >&2
exit 1
