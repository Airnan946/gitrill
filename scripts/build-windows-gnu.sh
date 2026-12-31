#!/usr/bin/env bash
# Cross-build on Linux with rustup's x86_64-pc-windows-gnu target and MinGW-w64.
set -euo pipefail
cd "$(dirname "$0")/.."
cc=x86_64-w64-mingw32-gcc
gcc=$("$cc" -print-libgcc-file-name)
mingw=$("$cc" -print-file-name=libmingw32.a)
test -f "$gcc" && test -f "$mingw" || { echo "Missing MinGW-w64 libraries" >&2; exit 1; }

# The Debian bookworm GNU linker produced an EXE that crashed during TLS
# initialization on Windows 11 ARM64 before main. Use LLD directly for the EXE.
cargo rustc --locked --release -p gitrill-app --bin gitrill --target x86_64-pc-windows-gnu -- \
  -C link-self-contained=yes -C linker=rust-lld \
  -L "native=$(dirname "$(realpath "$mingw")")" -L "native=$(dirname "$gcc")"
python3 -B scripts/package.py windows target/x86_64-pc-windows-gnu/release/gitrill.exe --installer
