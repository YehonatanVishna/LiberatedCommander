#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Linux dev script: build Rust GDExtension and copy into godot/bin/.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
export PATH="$HOME/.cargo/bin:$PATH"

release=0
run_headless=0
for arg in "$@"; do
  case "$arg" in
    --release) release=1 ;;
    --run-headless) run_headless=1 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

profile="debug"
cargo_args=(build -p lc-gdext)
if [ "$release" -eq 1 ]; then
  profile="release"
  cargo_args+=(--release)
fi

cargo "${cargo_args[@]}"
mkdir -p godot/bin
cp -f "target/$profile/liblc_gdext.so" "godot/bin/liblc_gdext.so"
echo "Copied liblc_gdext.so -> godot/bin/liblc_gdext.so"

if [ "$run_headless" -eq 1 ]; then
  godot_bin="${GODOT_EXE:-godot}"
  # `--import` already quits after import; do not combine with `--quit`.
  "$godot_bin" --headless --path godot --import
  out="$("$godot_bin" --headless --path godot --quit-after 120 2>&1)"
  echo "$out"
  echo "$out" | grep -q "LiberatedCommander sim core ready"
fi
