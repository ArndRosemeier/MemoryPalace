#!/usr/bin/env bash
# Shoot the fixed views (PALACE_VIEW) for before/after comparisons.
# usage: tools/shoot_views.sh <media folder> <cache folder> <out folder> [views...]
# Set PALACE_BLANK=1 for shots that leave the machine (no one's photos in them).
set -euo pipefail
media=$1; cache=$2; out=$3; shift 3
views=${*:-hall gallery closeup edit}
engine=${ENGINE_DIR:-$(dirname "$0")/../../Engine}
mkdir -p "$out"
for v in $views; do
  PALACE_VIEW=$v PALACE_MEDIA=$media PALACE_CACHE=$cache \
    python3 "$engine/tools/verify.py" memory_palace --manifest-path "$(dirname "$0")/../Cargo.toml" --frames ${FRAMES:-150} > "$out/$v.log" 2>&1 || { echo "$v failed:"; tail -3 "$out/$v.log"; }
  cp "$(dirname "$0")/../target/verify/memory_palace/screenshot.png" "$out/$v.png"
  echo "$v -> $out/$v.png"
done
