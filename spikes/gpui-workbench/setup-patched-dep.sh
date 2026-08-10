#!/usr/bin/env bash
# Recreate the patched gpui-component checkout this spike's [patch] points at.
#
# The checkout is not committed: the reviewable artifact is patches/*.patch,
# which is also the shape an upstream PR would take (issue #88). It lives
# beside this workspace rather than inside it, because Cargo would otherwise
# adopt it and break its `workspace.package` inheritance.

set -euo pipefail

spike_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
checkout="${spike_dir}/../gpui-component-patched"
# The rev this spike's Cargo.lock pins for gpui-component.
rev="dfe34172ef454f44475887addd5490adc84d8475"

if [[ -d "$checkout" ]]; then
  echo "Checkout already present at $checkout — remove it to start over." >&2
  exit 0
fi

git clone https://github.com/longbridge/gpui-component "$checkout"
git -C "$checkout" checkout "$rev" -b prisena/card-dock-geometry
for patch in "${spike_dir}"/patches/*.patch; do
  echo "Applying $(basename "$patch")"
  git -C "$checkout" apply "$patch"
done

echo "Patched checkout ready. Build with: cd '$spike_dir' && cargo build"
