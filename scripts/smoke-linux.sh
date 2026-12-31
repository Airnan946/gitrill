#!/usr/bin/env bash
# Run from workspace root in a graphical Linux session or under xvfb-run.
set -eu
dir=$(mktemp -d)
export GITRILL_CONFIG_DIR="$dir/preferences"
export HOME="$dir"
install -D -m755 target/debug/gitrill "$dir/bin/gitrill"
git init -q "$dir/中文 project"
"$dir/bin/gitrill" --version
cc -Wall -Wextra scripts/xdnd.c -lX11 -o "$dir/xdnd"
"$dir/bin/gitrill" &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  wait "$pid" || true
  rm -rf "$dir"
}
trap cleanup EXIT
window=$(timeout 15 xdotool search --sync --pid "$pid" --name "GitRill" | head -1)
sleep 1
"$dir/xdnd" "$window" "file://$dir/%E4%B8%AD%E6%96%87%20project"
for n in {1..60}; do
  kill -0 "$pid"
  if grep -qF "中文 project" "$GITRILL_CONFIG_DIR/preferences.json" 2>/dev/null; then
    fc-list :lang=zh family | grep -q CJK
    exit 0
  fi
  sleep 0.5
done
exit 1
