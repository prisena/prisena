#!/usr/bin/env bash
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd)
cleanup_output=1

if [[ $# -eq 0 ]]; then
  output_root=$(mktemp -d "${TMPDIR:-/tmp}/prisena-iceberg-observer.XXXXXX")
elif [[ $# -eq 2 && "$1" == "--output-root" ]]; then
  output_root=$(cd -- "$(dirname -- "$2")" && pwd)/$(basename -- "$2")
  expected_output="$repo_root/test-data/iceberg/materialized/observer"
  if [[ "$output_root" != "$expected_output" ]]; then
    echo "persistent observer output must be $expected_output" >&2
    exit 2
  fi
  mkdir -p -- "$output_root"
  if find "$output_root" -mindepth 1 -maxdepth 1 -print -quit | grep -q .; then
    echo "persistent observer output must be empty: $output_root" >&2
    exit 2
  fi
  cleanup_output=0
else
  echo "usage: $0 [--output-root $repo_root/test-data/iceberg/materialized/observer]" >&2
  exit 2
fi

cleanup() {
  if [[ "$cleanup_output" -eq 0 ]]; then
    return
  fi
  case "$output_root" in
    "${TMPDIR:-/tmp}"/prisena-iceberg-observer.*)
      rm -rf -- "$output_root"
      ;;
    *)
      echo "refusing to remove unexpected scratch path: $output_root" >&2
      ;;
  esac
}
trap cleanup EXIT HUP INT TERM

maven_network=()
if [[ "${PRISENA_MAVEN_OFFLINE:-0}" == "1" ]]; then
  maven_network+=(--offline)
fi

mvn "${maven_network[@]}" --no-transfer-progress \
  -f "$script_dir/pom.xml" \
  package \
  dependency:build-classpath \
  -Dmdep.outputFile=target/classpath.txt \
  -DincludeScope=runtime

mvn "${maven_network[@]}" --no-transfer-progress \
  -f "$script_dir/pom.xml" \
  dependency:tree \
  -DoutputFile=target/dependency-tree.txt \
  -DoutputType=text \
  -DappendOutput=false

if ! cmp -s "$script_dir/dependency-tree.lock" "$script_dir/target/dependency-tree.txt"; then
  echo "independent observer dependency graph differs from dependency-tree.lock" >&2
  diff -u "$script_dir/dependency-tree.lock" "$script_dir/target/dependency-tree.txt" || true
  exit 1
fi

classpath=$(sed -n '1p' "$script_dir/target/classpath.txt")
checksum_output="$script_dir/target/dependency-sha256.txt"
: > "$checksum_output"
while IFS= read -r artifact || [[ -n "$artifact" ]]; do
  digest=$(shasum -a 256 "$artifact" | awk '{print $1}')
  printf '%s  %s\n' "$digest" "$(basename -- "$artifact")" >> "$checksum_output"
done < <(tr ':' '\n' < "$script_dir/target/classpath.txt")
if ! cmp -s "$script_dir/dependency-sha256.lock" "$checksum_output"; then
  echo "independent observer artifact digests differ from dependency-sha256.lock" >&2
  diff -u "$script_dir/dependency-sha256.lock" "$checksum_output" || true
  exit 1
fi

java \
  -Dorg.slf4j.simpleLogger.defaultLogLevel=warn \
  -cp "$script_dir/target/classes:$classpath" \
  org.prisena.spike.IcebergJavaObserver \
  "$output_root"

CARGO_TARGET_DIR="$repo_root/target" \
  cargo run \
    --manifest-path "$script_dir/prisena-gate/Cargo.toml" \
    --locked \
    --offline \
    -- \
    "$output_root"
