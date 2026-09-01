#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
checkout="${1:?usage: check-packages.sh PATCHED_HUDI_CHECKOUT}"

cd "$checkout/target/package"
shasum -a 256 -c "$script_dir/PACKAGE_SHA256SUMS"

