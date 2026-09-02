#!/usr/bin/env bash
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repository_root=$(CDPATH= cd -- "$script_dir/.." && pwd)
selection=${1:-all}

materialize_hudi() {
  local fixture_root="$script_dir/hudi"
  local output_root="$fixture_root/materialized"
  local archives=("$fixture_root"/*.zip.fixture)

  if [[ ! -f "${archives[0]}" ]]; then
    echo "no Hudi fixture archives found under $fixture_root" >&2
    return 1
  fi
  case "$output_root" in
    "$repository_root"/test-data/hudi/materialized) ;;
    *)
      echo "refusing unexpected Hudi output path: $output_root" >&2
      return 1
      ;;
  esac
  rm -rf -- "$output_root"
  mkdir -p -- "$output_root"
  for archive in "${archives[@]}"; do
    local fixture_name
    fixture_name=$(basename -- "$archive" .zip.fixture)
    unzip -qo "$archive" "$fixture_name/*" -d "$output_root"
  done
  echo "materialized Hudi tables under $output_root"
}

materialize_iceberg() {
  local output_root="$script_dir/iceberg/materialized"
  local native_output="$output_root/native-v2"
  local observer_output="$output_root/observer"

  case "$output_root" in
    "$repository_root"/test-data/iceberg/materialized) ;;
    *)
      echo "refusing unexpected Iceberg output path: $output_root" >&2
      return 1
      ;;
  esac
  rm -rf -- "$output_root"
  mkdir -p -- "$output_root"
  if ! cargo run --quiet \
    --manifest-path "$repository_root/Cargo.toml" \
    -p prisena-iceberg \
    --example generate_silo_fixture \
    --locked \
    -- \
    "$native_output" \
    "file://$native_output"; then
    rm -rf -- "$output_root"
    return 1
  fi
  mkdir -p -- "$observer_output"
  if ! "$repository_root/spikes/iceberg-independent-observer/run-gate.sh" \
    --output-root "$observer_output"; then
    rm -rf -- "$output_root"
    return 1
  fi
  echo "materialized Iceberg native-v2 and independent observer tables under $output_root"
}

case "$selection" in
  all)
    materialize_hudi
    materialize_iceberg
    ;;
  hudi)
    materialize_hudi
    ;;
  iceberg)
    materialize_iceberg
    ;;
  delta)
    echo "Delta tables are already materialized under $script_dir/delta"
    ;;
  *)
    echo "usage: $0 [all|delta|hudi|iceberg]" >&2
    exit 2
    ;;
esac
