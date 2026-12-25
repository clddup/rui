#!/usr/bin/env bash
# Use a private copy of the locked sources. Never patch the registry or SDK.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
mode=${1:-focus}
case "$mode" in
  press|focus) ;;
  *) echo "usage: bash experiments/gpui-press/prepare.sh [press|focus]" >&2; exit 2 ;;
esac
host=$(rustc -vV | awk '/^host:/{print $2}')
gpui=$(cargo metadata --format-version=1 --locked --offline --filter-platform "$host" |
  python3 -c 'import json, pathlib, sys
p, = (p for p in json.load(sys.stdin)["packages"]
      if p["name"] == "gpui" and p["version"] == "0.3.0"
      and (p["source"] or "").startswith("registry+"))
print(pathlib.Path(p["manifest_path"]).parent)')

mkdir -p dist
dir=$(mktemp -d "dist/gpui-$mode.XXXXXXXX")
mkdir "$dir/work"
git archive HEAD | tar -x -C "$dir/work"
cp -R "$gpui" "$dir/gpui"
git apply --directory="$dir/gpui" experiments/gpui-press/press.patch
if [[ "$mode" == focus ]]; then
  git apply --directory="$dir/gpui" experiments/gpui-press/focus.patch
fi
printf '\n[patch.crates-io]\ngpui = { path = "../gpui" }\n' >> "$dir/work/Cargo.toml"
cargo tree --offline --manifest-path "$dir/work/Cargo.toml" -p rui-core-probe --depth 2 >&2
echo "$dir/work"
