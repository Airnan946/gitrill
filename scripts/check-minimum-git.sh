#!/usr/bin/env bash
# Build a disposable Git from the pinned upstream release, without installing it.
set -euo pipefail
dir=$(mktemp -d "${TMPDIR:-/tmp}/gitrill-minimum.XXXXXX")
trap 'rm -rf "$dir"' EXIT
(
  cd "$dir"
  archive=git-2.25.1.tar.xz
  curl -q --fail --show-error --silent --location --retry 3 --max-time 180 \
    "https://www.kernel.org/pub/software/scm/git/$archive" --output "$archive"
  # https://www.kernel.org/pub/software/scm/git/sha256sums.asc
  printf '%s  %s\n' 222796cc6e3bf2f9fd765f8f097daa3c3999bb7865ac88a8c974d98182e29f26 "$archive" \
    | shasum -a 256 -c -
  tar xf "$archive"
  make -s -C git-2.25.1 -j2 CFLAGS='-O1 -fcommon' NO_GETTEXT=1 NO_TCLTK=1 \
    NO_PERL=1 NO_CURL=1 NO_OPENSSL=1 all
)

# Fixtures use the runner's Git. All commands under test go through Git::discover.
git --version
export GITRILL_GIT_PATH="$dir/git-2.25.1/bin-wrappers/git"
"$GITRILL_GIT_PATH" --version
[[ $("$GITRILL_GIT_PATH" --version) = 'git version 2.25.1' ]]

# This Git predates GIT_CONFIG_GLOBAL and GIT_CONFIG_COUNT. Isolate HOME too.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export HOME="$dir/home" XDG_CONFIG_HOME="$dir/home/.config"
export GIT_CONFIG_GLOBAL="$HOME/.gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0
export GITRILL_CONFIG_DIR="$dir/preferences"
# An empty fixture must not resolve to an enclosing checkout.
export TMPDIR="$dir/fixtures" GIT_CEILING_DIRECTORIES="$dir/fixtures"
mkdir -p "$HOME" "$TMPDIR"
"$GITRILL_GIT_PATH" config --global user.name 'Test User'
"$GITRILL_GIT_PATH" config --global user.email test@example.com

# SSH commit signing is covered by the regular desktop matrix on modern Git.
cargo test --locked -p gitrill-git -- --skip creates_signed_commit_with_ssh_signing_key
cargo test --locked -p gitrill-app --lib real_git_editors_inherit_askpass_and_can_cancel
