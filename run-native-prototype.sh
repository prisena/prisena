#!/usr/bin/env bash

set -euo pipefail

repository_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
prototype_dir="$repository_dir/prototypes/native-swiftui"

if ! command -v xcrun >/dev/null 2>&1; then
  echo "Xcode command-line tools are required to run the native prototype." >&2
  exit 1
fi

exec /usr/bin/xcrun swift run \
  --package-path "$prototype_dir" \
  PrisenaNativeDemo \
  "$@"
