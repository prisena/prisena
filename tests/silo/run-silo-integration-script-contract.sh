#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIRECTORY=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
REPOSITORY_ROOT=$(CDPATH= cd -- "$SCRIPT_DIRECTORY/../.." && pwd -P)
INTEGRATION_SCRIPT="$REPOSITORY_ROOT/scripts/ci/run-silo-integration.sh"

assert_contains() {
  local expected=$1
  if ! grep -F -- "$expected" "$INTEGRATION_SCRIPT" >/dev/null; then
    echo "Silo integration script is missing required lifecycle contract: $expected" >&2
    exit 1
  fi
}

assert_absent() {
  local forbidden=$1
  if grep -F -- "$forbidden" "$INTEGRATION_SCRIPT" >/dev/null; then
    echo "Silo integration script retains forbidden lifecycle contract: $forbidden" >&2
    exit 1
  fi
}

assert_before() {
  local first=$1
  local second=$2
  local first_match second_match first_line second_line
  first_match=$(grep -n -m 1 -F -- "$first" "$INTEGRATION_SCRIPT")
  second_match=$(grep -n -m 1 -F -- "$second" "$INTEGRATION_SCRIPT")
  first_line=${first_match%%:*}
  second_line=${second_match%%:*}
  if [[ -z "$first_line" || -z "$second_line" || $first_line -ge $second_line ]]; then
    echo "Silo integration script orders lifecycle steps incorrectly: $first before $second" >&2
    exit 1
  fi
}

# Silo runs as root in its reviewed image. Its data must therefore stay in a
# Docker-owned volume instead of a host bind mount that the runner cannot
# remove. The volume has the same per-run ownership label as the container, and
# cleanup must verify that label before removing either resource.
assert_absent '--mount "type=bind,source=$DATA_ROOT,target=/data"'
assert_contains 'DATA_VOLUME="prisena-silo-data-$RUN_ID"'
assert_contains 'docker volume create --label "$RUN_LABEL" "$DATA_VOLUME"'
assert_contains 'docker volume inspect "$DATA_VOLUME" --format'
assert_contains 'docker volume rm "$DATA_VOLUME"'
assert_contains 'docker volume ls --filter "label=$RUN_LABEL"'
assert_contains '--mount "type=volume,source=$DATA_VOLUME,target=/data"'

# Every table-format fixture is controller-owned: Iceberg is generated below
# the exact run root with the final S3 URI, Delta is the admitted V1+DV asset,
# Hudi is the admitted v6 COW asset unpacked below the run root, and all three
# are uploaded only through the pinned container client. Their locations enter
# the ignored black-box test only as environment variables.
assert_contains 'PAIMON_FIXTURES=(append_only pk_mor pk_dv showcase_pk_dv schema_evo orc_append partitioned_buckets)'
assert_contains 'docker cp "$PAIMON_FIXTURE_ROOT/$fixture/."'
assert_contains '"/tmp/paimon-$fixture" "local/$BUCKET/$PREFIX/$PAIMON_TABLE_PREFIX/$fixture"'
assert_contains 'PRISENA_SILO_PAIMON_PREFIX="$PAIMON_TABLE_PREFIX"'
assert_contains 'ICEBERG_FIXTURE_DIRECTORY="$RUN_ROOT/iceberg-table-v2"'
assert_contains 'HUDI_FIXTURE_DIRECTORY="$RUN_ROOT/hudi-fixture"'
assert_contains 'cargo run --quiet -p prisena-iceberg --example generate_silo_fixture --locked --'
assert_contains 'DELTA_FIXTURE_DIRECTORY="$REPOSITORY_ROOT/test-data/delta/table-with-dv-small"'
assert_contains 'HUDI_FIXTURE_ARCHIVE="$REPOSITORY_ROOT/test-data/hudi/v6_nonpartitioned.zip.fixture"'
assert_contains 'docker cp "$ICEBERG_FIXTURE_DIRECTORY/."'
assert_contains 'docker cp "$DELTA_FIXTURE_DIRECTORY/."'
assert_contains 'docker cp "$HUDI_FIXTURE_DIRECTORY/v6_nonpartitioned/."'
assert_contains 'PRISENA_SILO_ICEBERG_METADATA="$ICEBERG_METADATA_RELATIVE"'
assert_contains 'PRISENA_SILO_DELTA_TABLE="$DELTA_TABLE_RELATIVE"'
assert_contains 'PRISENA_SILO_HUDI_TABLE="$HUDI_TABLE_RELATIVE"'
assert_contains 'DEFAULT_WORKER_SILO_FEATURES="format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-paimon,generate-iceberg,generate-delta"'
assert_contains 'export CARGO_INCREMENTAL=0'
assert_contains 'export CARGO_PROFILE_TEST_DEBUG=0'
assert_contains 'cargo test -p prisena-default-worker --test silo_workers --locked'
assert_contains '--no-default-features --features "$DEFAULT_WORKER_SILO_FEATURES"'
assert_contains 'run_default_worker_silo_test paimon_worker::silo_default_worker_paimon_round_trip'
assert_contains 'run_default_worker_silo_test paimon_worker::silo_default_worker_paimon_endpoint_unavailable_is_typed'
assert_contains 'run_default_worker_silo_test iceberg_worker::silo_default_worker_iceberg_round_trip'
assert_contains 'run_default_worker_silo_test iceberg_worker::silo_default_worker_iceberg_endpoint_unavailable_is_typed'
assert_contains 'run_default_worker_silo_test delta_worker::silo_default_worker_delta_round_trip'
assert_contains 'run_default_worker_silo_test delta_worker::silo_default_worker_delta_endpoint_unavailable_is_typed'
assert_contains 'run_default_worker_silo_test hudi_worker::silo_default_worker_hudi_round_trip'
assert_contains 'run_default_worker_silo_test hudi_worker::silo_default_worker_hudi_endpoint_unavailable_is_typed'
assert_absent '--no-default-features --features format-paimon'
assert_absent '--no-default-features --features format-iceberg'
assert_absent '--no-default-features --features format-delta'
assert_absent '--no-default-features --features format-hudi'
assert_absent 'run_default_worker_iceberg_silo_test'
assert_before 'trap cleanup EXIT INT TERM' \
  'cargo run --quiet -p prisena-iceberg --example generate_silo_fixture --locked --'

# The opt-in controller remains the only owner of the external service. It
# must not turn fixture generation into a runtime or packaging action.
assert_absent 'bun run tauri'
assert_absent 'cargo run -p prisena'

echo "Silo integration script lifecycle contract passed"
