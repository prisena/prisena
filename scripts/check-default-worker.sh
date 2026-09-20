#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

features_json="$(
  cargo metadata --locked --no-deps --format-version 1 \
    | jq -c '.packages[] | select(.name == "prisena-default-worker") | .features'
)"
if ! jq -e '
  ([keys[]] | sort) == ([
    "all-formats",
    "default",
    "format-avro",
    "format-csv",
    "format-delta",
    "format-hudi",
    "format-iceberg",
    "format-orc",
    "format-paimon",
    "format-parquet",
    "generate-avro",
    "generate-csv",
    "generate-delta",
    "generate-iceberg",
    "generate-paimon",
    "generate-parquet",
    "query",
    "lifecycle-test-adapter"
  ] | sort)
  and (.default == ["lifecycle-test-adapter"])
  and ((.["all-formats"] | sort) == ([
    "format-avro",
    "format-csv",
    "format-delta",
    "format-hudi",
    "format-iceberg",
    "format-orc",
    "format-paimon",
    "format-parquet"
  ] | sort))
' <<<"$features_json" >/dev/null; then
  printf '%s\n' "default Worker feature surface does not match supported selections" >&2
  exit 1
fi

leaf_closure() {
  cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$1" --edges normal --prefix none \
    | awk '/^prisena-(parquet|orc|avro|csv|paimon|iceberg|delta|hudi) / { print $1 }' \
    | sort -u \
    | paste -sd, -
}

assert_closure() {
  local feature="$1"
  local expected="$2"
  local actual
  actual="$(leaf_closure "$feature")"
  if [[ "$actual" != "$expected" ]]; then
    printf '%s\n' "$feature resolved '$actual'; expected '$expected'" >&2
    exit 1
  fi
}

assert_closure format-parquet "prisena-parquet"
assert_closure format-orc "prisena-orc"
assert_closure format-avro "prisena-avro"
assert_closure format-csv "prisena-csv"
assert_closure format-paimon "prisena-avro,prisena-orc,prisena-paimon,prisena-parquet"
assert_closure format-iceberg "prisena-avro,prisena-iceberg,prisena-orc,prisena-parquet"
assert_closure format-delta "prisena-delta,prisena-parquet"
assert_closure format-hudi "prisena-hudi,prisena-parquet"
assert_closure all-formats "prisena-avro,prisena-csv,prisena-delta,prisena-hudi,prisena-iceberg,prisena-orc,prisena-paimon,prisena-parquet"

# An Inspection-only selection must not pull a TPC-H writer into the Worker.
if cargo tree --locked -p prisena-default-worker --no-default-features \
  --features all-formats --edges normal --prefix none \
  | grep -Eq '^prisena-generator '; then
  printf '%s\n' "Inspection-only Worker unexpectedly reaches a generator" >&2
  exit 1
fi

worker_tree="$(
  cargo tree --locked -p prisena-default-worker --no-default-features \
    --features all-formats --edges normal,build --prefix none
)"
forbidden='^(prisena-core|prisena-format-plugin-host|tauri)( |$)'
if grep -Eq "$forbidden" <<<"$worker_tree"; then
  printf '%s\n' "default Worker graph reaches a host, shell, or external adapter owner:" >&2
  grep -E "$forbidden" <<<"$worker_tree" >&2
  exit 1
fi

for feature in \
  format-parquet \
  format-orc \
  format-avro \
  format-csv \
  format-paimon \
  format-iceberg \
  format-delta \
  format-hudi
do
  cargo check --locked -p prisena-default-worker --lib \
    --no-default-features --features "$feature"
done

cargo check --locked -p prisena-default-worker --lib --bin prisena-default-worker \
  --no-default-features --features all-formats
cargo check --locked -p prisena-default-worker --lib --bin prisena-default-worker \
  --no-default-features --features all-formats,query,generate-parquet,generate-avro,generate-csv,generate-paimon,generate-iceberg,generate-delta
cargo fmt --all -- --check
cargo test --locked -p prisena-format-plugin-contract
cargo test --locked -p prisena-format-worker-runtime
cargo test --locked -p prisena-default-worker
cargo test --locked -p prisena-avro
cargo test --locked -p prisena-csv
cargo test --locked -p prisena-delta
cargo test --locked -p prisena-hudi
cargo test --locked -p prisena-iceberg
cargo test --locked -p prisena-orc
cargo test --locked -p prisena-paimon
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features parquet-writer
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features avro-writer
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features csv-writer
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features paimon-writer
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features iceberg-writer
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features delta-writer
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-parquet
cargo test --locked -p prisena-default-worker --test parquet_worker \
  --no-default-features --features format-parquet,query,generate-parquet
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-orc
cargo test --locked -p prisena-default-worker --test orc_worker \
  --no-default-features --features format-orc,query
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-avro
cargo test --locked -p prisena-default-worker --test avro_worker \
  --no-default-features --features format-avro,query,generate-avro
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-csv
cargo test --locked -p prisena-default-worker --test csv_worker \
  --no-default-features --features format-csv,query,generate-csv
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-paimon
cargo test --locked -p prisena-default-worker --test paimon_worker \
  --no-default-features --features format-paimon,query,generate-paimon
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-iceberg
cargo test --locked -p prisena-default-worker --test iceberg_worker \
  --no-default-features --features format-iceberg,query,generate-iceberg
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-delta
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-delta,generate-delta
cargo test --locked -p prisena-default-worker --test delta_worker \
  --no-default-features --features format-delta,query,generate-delta
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features format-hudi
cargo test --locked -p prisena-default-worker --test hudi_worker \
  --no-default-features --features format-hudi,query
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features all-formats
cargo test --locked -p prisena-default-worker --test csv_worker \
  --no-default-features --features format-parquet,format-csv,query,generate-csv,generate-parquet
cargo test --locked -p prisena-default-worker --test avro_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,query,generate-avro,generate-parquet
cargo test --locked -p prisena-default-worker --test orc_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,query,generate-parquet,generate-avro
cargo test --locked -p prisena-default-worker --test paimon_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,query,generate-paimon
cargo test --locked -p prisena-default-worker --test iceberg_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,query,generate-iceberg
cargo test --locked -p prisena-default-worker --test paimon_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,query,generate-paimon
cargo test --locked -p prisena-default-worker --test delta_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,query,generate-delta
cargo test --locked -p prisena-default-worker --test iceberg_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,query,generate-iceberg
cargo test --locked -p prisena-default-worker --test paimon_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,query,generate-paimon
cargo test --locked -p prisena-default-worker --test hudi_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query
cargo test --locked -p prisena-default-worker --test delta_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-delta
cargo test --locked -p prisena-default-worker --test iceberg_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-iceberg
cargo test --locked -p prisena-default-worker --test paimon_worker \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-paimon
cargo check --locked -p prisena-default-worker --test silo_workers \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-paimon,generate-iceberg,generate-delta
cargo clippy --locked -p prisena-format-worker-runtime --all-targets -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features parquet-writer -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features avro-writer -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features csv-writer -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features paimon-writer -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features iceberg-writer -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features delta-writer -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-orc -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-avro -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-csv -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-paimon -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-iceberg -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-delta -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-hudi -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets \
  --no-default-features --features all-formats -- -D warnings

printf '%s\n' "default Worker feature closures, isolated libraries, catalog fixtures, and graph are valid"
