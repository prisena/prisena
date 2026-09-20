#!/usr/bin/env bash
set -euo pipefail

# Silo is an external, opt-in CI/development service. Nothing in this script
# is a runtime dependency or a Tauri resource.

SCRIPT_DIRECTORY=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
REPOSITORY_ROOT=$(CDPATH= cd -- "$SCRIPT_DIRECTORY/../.." && pwd -P)
PIN_FILE="$REPOSITORY_ROOT/tests/silo/pin.toml"
FIXTURE_FILE="$REPOSITORY_ROOT/test-data/prisena-demo.parquet"
PAIMON_FIXTURE_ROOT="$REPOSITORY_ROOT/test-data/paimon"
PAIMON_FIXTURES=(append_only pk_mor pk_dv showcase_pk_dv schema_evo orc_append partitioned_buckets)
DELTA_FIXTURE_DIRECTORY="$REPOSITORY_ROOT/test-data/delta/table-with-dv-small"
HUDI_FIXTURE_ARCHIVE="$REPOSITORY_ROOT/test-data/hudi/v6_nonpartitioned.zip.fixture"
DEFAULT_WORKER_SILO_FEATURES="format-parquet,format-csv,format-avro,format-orc,format-paimon,format-iceberg,format-delta,format-hudi,query,generate-paimon,generate-iceberg,generate-delta"

# The gate needs test behavior, not debug symbols or incremental compilation.
# Both settings materially reduce the bounded runner's linked-output footprint.
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_TEST_DEBUG=0

require_command() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "required command is unavailable: $1" >&2
    exit 1
  fi
}

retry_command() {
  local attempt=1
  while ! "$@"; do
    if (( attempt >= 3 )); then
      return 1
    fi
    echo "transient command failure; retrying attempt $((attempt + 1)) of 3" >&2
    sleep "$attempt"
    attempt=$((attempt + 1))
  done
}

bounded_command() {
  local timeout_seconds=$1
  shift
  perl -e '
    my $seconds = shift @ARGV;
    my $pid = fork();
    die "fork failed\n" unless defined $pid;
    if ($pid == 0) { exec @ARGV; die "exec failed\n"; }
    $SIG{ALRM} = sub {
      kill "TERM", $pid;
      waitpid($pid, 0);
      exit 124;
    };
    alarm $seconds;
    waitpid($pid, 0);
    alarm 0;
    exit($? == -1 ? 1 : $? >> 8);
  ' "$timeout_seconds" "$@"
}

pin_value() {
  local key=$1
  awk -F ' = ' -v key="$key" '$1 == key { value=$2; gsub(/^"|"$/, "", value); print value; exit }' "$PIN_FILE"
}

require_pin() {
  local key=$1
  local value
  value=$(pin_value "$key")
  if [[ -z "$value" ]]; then
    echo "missing required Silo pin: $key" >&2
    exit 1
  fi
  printf '%s' "$value"
}

for command in awk cargo curl docker gh jq openssl perl unzip; do
  require_command "$command"
done

if [[ ! -f "$FIXTURE_FILE" ]]; then
  echo "checked-in Parquet fixture is missing" >&2
  exit 1
fi
for fixture in "${PAIMON_FIXTURES[@]}"; do
  if [[ ! -f "$PAIMON_FIXTURE_ROOT/$fixture/schema/schema-0" ]]; then
    echo "checked-in Paimon query fixture is missing: $fixture" >&2
    exit 1
  fi
done
if [[ ! -f "$DELTA_FIXTURE_DIRECTORY/_delta_log/00000000000000000001.json" ]] ||
  [[ ! -f "$DELTA_FIXTURE_DIRECTORY/deletion_vector_61d16c75-6994-46b7-a15b-8b538852e50e.bin" ]]; then
  echo "checked-in Delta V1 deletion-vector fixture is missing" >&2
  exit 1
fi
if [[ ! -f "$HUDI_FIXTURE_ARCHIVE" ]]; then
  echo "checked-in Hudi v6 COW fixture is missing" >&2
  exit 1
fi

RELEASE_TAG=$(require_pin release_tag)
SOURCE_COMMIT=$(require_pin source_commit)
IMAGE_REPOSITORY=$(require_pin image_repository)
IMAGE_INDEX_DIGEST=$(require_pin image_index_digest)
AMD64_DIGEST=$(require_pin linux_amd64_digest)
ARM64_DIGEST=$(require_pin linux_arm64_digest)
IMAGE_REFERENCE="$IMAGE_REPOSITORY@$IMAGE_INDEX_DIGEST"
NORMALIZED_IMAGE_REPOSITORY=${IMAGE_REPOSITORY#docker.io/}
NORMALIZED_IMAGE_REFERENCE="$NORMALIZED_IMAGE_REPOSITORY@$IMAGE_INDEX_DIGEST"

RUN_ID=$(openssl rand -hex 8)
CONTAINER_NAME="prisena-silo-$RUN_ID"
DATA_VOLUME="prisena-silo-data-$RUN_ID"
RUN_LABEL="app.prisena.silo-run=$RUN_ID"
RUN_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/prisena-silo.XXXXXXXX")
ROOT_ACCESS_KEY="prisena-root-$RUN_ID"
ROOT_SECRET_KEY=$(openssl rand -hex 24)
APP_ACCESS_KEY="prisena-read-$RUN_ID"
APP_SECRET_KEY=$(openssl rand -hex 24)
POLICY_NAME="prisena-read-$RUN_ID"
BUCKET="prisena-e2e-$RUN_ID"
PREFIX="parquet"
OBJECT_NAME="prisena-demo.parquet"
PAIMON_TABLE_PREFIX="paimon"
ICEBERG_TABLE_RELATIVE="iceberg/table-v2"
ICEBERG_METADATA_RELATIVE="$ICEBERG_TABLE_RELATIVE/metadata/00001.metadata.json"
DELTA_TABLE_RELATIVE="delta/table-with-dv-small"
HUDI_TABLE_RELATIVE="hudi/v6_nonpartitioned"
ICEBERG_FIXTURE_DIRECTORY="$RUN_ROOT/iceberg-table-v2"
HUDI_FIXTURE_DIRECTORY="$RUN_ROOT/hudi-fixture"
CONTAINER_CREATED=false
VOLUME_CREATED=false

if [[ "${GITHUB_ACTIONS:-false}" == "true" ]]; then
  printf '::add-mask::%s\n' "$ROOT_ACCESS_KEY"
  printf '::add-mask::%s\n' "$ROOT_SECRET_KEY"
  printf '::add-mask::%s\n' "$APP_ACCESS_KEY"
  printf '::add-mask::%s\n' "$APP_SECRET_KEY"
fi

redacted_diagnostics() {
  if [[ "$CONTAINER_CREATED" != true ]]; then
    return
  fi
  docker logs --tail 80 "$CONTAINER_NAME" 2>&1 \
    | sed \
      -e "s/$ROOT_ACCESS_KEY/[REDACTED_ROOT_ACCESS]/g" \
      -e "s/$ROOT_SECRET_KEY/[REDACTED_ROOT_SECRET]/g" \
      -e "s/$APP_ACCESS_KEY/[REDACTED_APP_ACCESS]/g" \
      -e "s/$APP_SECRET_KEY/[REDACTED_APP_SECRET]/g" >&2 || true
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  if [[ $status -ne 0 ]]; then
    echo "Silo integration failed; bounded service diagnostics follow" >&2
    redacted_diagnostics
  fi
  if [[ "$CONTAINER_CREATED" == true ]] && docker container inspect "$CONTAINER_NAME" >/dev/null 2>&1; then
    local actual_label
    actual_label=$(docker container inspect "$CONTAINER_NAME" --format '{{index .Config.Labels "app.prisena.silo-run"}}')
    if [[ "$actual_label" != "$RUN_ID" ]]; then
      echo "refusing to remove a container whose ownership label does not match" >&2
      status=1
    else
      docker rm -f "$CONTAINER_NAME" >/dev/null
    fi
  fi
  if docker ps -a --filter "label=$RUN_LABEL" --format '{{.ID}}' | grep -q .; then
    echo "a labeled Silo integration container remains after cleanup" >&2
    status=1
  fi
  if [[ "$VOLUME_CREATED" == true ]] && docker volume inspect "$DATA_VOLUME" >/dev/null 2>&1; then
    local actual_volume_label
    actual_volume_label=$(docker volume inspect "$DATA_VOLUME" --format '{{index .Labels "app.prisena.silo-run"}}')
    if [[ "$actual_volume_label" != "$RUN_ID" ]]; then
      echo "refusing to remove a volume whose ownership label does not match" >&2
      status=1
    elif ! docker volume rm "$DATA_VOLUME" >/dev/null; then
      echo "failed to remove the labeled Silo integration volume" >&2
      status=1
    fi
  fi
  if docker volume ls --filter "label=$RUN_LABEL" --format '{{.Name}}' | grep -q .; then
    echo "a labeled Silo integration volume remains after cleanup" >&2
    status=1
  fi
  case "$(basename -- "$RUN_ROOT")" in
    prisena-silo.*) rm -rf -- "$RUN_ROOT" ;;
    *)
      echo "refusing to remove unexpected temporary path: $RUN_ROOT" >&2
      status=1
      ;;
  esac
  exit "$status"
}
trap cleanup EXIT INT TERM

echo "Verifying Silo supply-chain pin $RELEASE_TAG"
retry_command bounded_command 60 gh attestation verify \
  "oci://index.docker.io/pgsty/silo@$IMAGE_INDEX_DIGEST" \
  --repo pgsty/silo >/dev/null

retry_command bounded_command 120 docker pull "$IMAGE_REFERENCE" >/dev/null
if ! docker image inspect "$IMAGE_REFERENCE" --format '{{range .RepoDigests}}{{println .}}{{end}}' \
  | grep -Fx "$NORMALIZED_IMAGE_REFERENCE" >/dev/null; then
  echo "pulled image does not retain the expected index digest" >&2
  exit 1
fi

MANIFEST=$(retry_command bounded_command 60 docker manifest inspect "$IMAGE_REFERENCE")
RESOLVED_ARCHITECTURE=$(docker image inspect "$IMAGE_REFERENCE" --format '{{.Architecture}}')
case "$RESOLVED_ARCHITECTURE" in
  amd64) EXPECTED_CHILD_DIGEST=$AMD64_DIGEST ;;
  arm64) EXPECTED_CHILD_DIGEST=$ARM64_DIGEST ;;
  *)
    echo "unsupported Silo integration architecture: $RESOLVED_ARCHITECTURE" >&2
    exit 1
    ;;
esac
ACTUAL_CHILD_DIGEST=$(jq -r --arg architecture "$RESOLVED_ARCHITECTURE" \
  '[.manifests[] | select(.platform.os == "linux" and .platform.architecture == $architecture) | .digest] | if length == 1 then .[0] else "" end' \
  <<<"$MANIFEST")
if [[ "$ACTUAL_CHILD_DIGEST" != "$EXPECTED_CHILD_DIGEST" ]]; then
  echo "Silo runtime child manifest does not match the reviewed platform pin" >&2
  exit 1
fi

retry_command bounded_command 120 docker pull "$IMAGE_REPOSITORY@$EXPECTED_CHILD_DIGEST" >/dev/null
NORMALIZED_CHILD_REFERENCE="$NORMALIZED_IMAGE_REPOSITORY@$EXPECTED_CHILD_DIGEST"
if ! docker image inspect "$IMAGE_REPOSITORY@$EXPECTED_CHILD_DIGEST" \
  --format '{{range .RepoDigests}}{{println .}}{{end}}' \
  | grep -Fx "$NORMALIZED_CHILD_REFERENCE" >/dev/null; then
  echo "the reviewed runtime child digest is not present locally" >&2
  exit 1
fi
CHILD_ARCHITECTURE=$(docker image inspect "$IMAGE_REPOSITORY@$EXPECTED_CHILD_DIGEST" --format '{{.Architecture}}')
if [[ "$CHILD_ARCHITECTURE" != "$RESOLVED_ARCHITECTURE" ]]; then
  echo "the reviewed runtime child architecture does not match Docker resolution" >&2
  exit 1
fi

assert_image_label() {
  local label=$1
  local expected=$2
  local actual
  actual=$(docker image inspect "$IMAGE_REFERENCE" --format "{{index .Config.Labels \"$label\"}}")
  if [[ "$actual" != "$expected" ]]; then
    echo "unexpected Silo image label: $label" >&2
    exit 1
  fi
}

assert_image_label org.opencontainers.image.title Silo
assert_image_label org.opencontainers.image.version "$RELEASE_TAG"
assert_image_label org.opencontainers.image.revision "$SOURCE_COMMIT"
assert_image_label org.opencontainers.image.source https://github.com/pgsty/silo
assert_image_label org.opencontainers.image.licenses AGPL-3.0-or-later

# Fixture material is generated or unpacked under this run's exact temporary
# root only after the external image has passed every supply-chain check. It is
# uploaded through the pinned client and erased by the same ownership-checked
# cleanup as every other controller-owned artifact.
(CDPATH= cd -- "$REPOSITORY_ROOT" &&
  cargo run --quiet -p prisena-iceberg --example generate_silo_fixture --locked -- \
    "$ICEBERG_FIXTURE_DIRECTORY" "s3://$BUCKET/$PREFIX/$ICEBERG_TABLE_RELATIVE")
mkdir -p "$HUDI_FIXTURE_DIRECTORY"
unzip -q "$HUDI_FIXTURE_ARCHIVE" 'v6_nonpartitioned/*' -d "$HUDI_FIXTURE_DIRECTORY"
if [[ ! -f "$ICEBERG_FIXTURE_DIRECTORY/metadata/00001.metadata.json" ]] ||
  [[ ! -f "$ICEBERG_FIXTURE_DIRECTORY/data/rows.parquet" ]]; then
  echo "generated Iceberg v2 fixture is incomplete" >&2
  exit 1
fi
if [[ ! -f "$HUDI_FIXTURE_DIRECTORY/v6_nonpartitioned/.hoodie/hoodie.properties" ]]; then
  echo "unpacked Hudi v6 COW fixture is incomplete" >&2
  exit 1
fi

docker volume create --label "$RUN_LABEL" "$DATA_VOLUME" >/dev/null
VOLUME_CREATED=true
ACTUAL_VOLUME_LABEL=$(docker volume inspect "$DATA_VOLUME" --format '{{index .Labels "app.prisena.silo-run"}}')
if [[ "$ACTUAL_VOLUME_LABEL" != "$RUN_ID" ]]; then
  echo "the Silo integration volume does not carry the expected ownership label" >&2
  exit 1
fi

docker run --detach \
  --name "$CONTAINER_NAME" \
  --label "$RUN_LABEL" \
  --platform "linux/$RESOLVED_ARCHITECTURE" \
  --publish 127.0.0.1::9000 \
  --env "MINIO_ROOT_USER=$ROOT_ACCESS_KEY" \
  --env "MINIO_ROOT_PASSWORD=$ROOT_SECRET_KEY" \
  --mount "type=volume,source=$DATA_VOLUME,target=/data" \
  "$IMAGE_REFERENCE" \
  server /data --console-address :9001 >/dev/null
CONTAINER_CREATED=true

refresh_endpoint() {
  local host_port
  host_port=$(docker port "$CONTAINER_NAME" 9000/tcp | awk -F: 'NR == 1 { print $NF }')
  if [[ ! "$host_port" =~ ^[0-9]+$ ]]; then
    echo "Docker did not publish one loopback Silo port" >&2
    return 1
  fi
  ENDPOINT="http://127.0.0.1:$host_port"
}

refresh_endpoint

wait_until_ready() {
  local deadline=$((SECONDS + 60))
  until docker exec "$CONTAINER_NAME" curl -fsS http://127.0.0.1:9000/minio/health/live >/dev/null 2>&1; do
    if (( SECONDS >= deadline )); then
      echo "Silo did not become ready within 60 seconds" >&2
      return 1
    fi
    if [[ "$(docker container inspect "$CONTAINER_NAME" --format '{{.State.Running}}')" != true ]]; then
      echo "Silo exited before readiness" >&2
      return 1
    fi
    sleep 1
  done
}

wait_until_ready

docker exec "$CONTAINER_NAME" mcli alias set \
  local http://127.0.0.1:9000 "$ROOT_ACCESS_KEY" "$ROOT_SECRET_KEY" >/dev/null
docker exec "$CONTAINER_NAME" mcli mb "local/$BUCKET" >/dev/null
docker cp "$FIXTURE_FILE" "$CONTAINER_NAME:/tmp/$OBJECT_NAME" >/dev/null
docker exec "$CONTAINER_NAME" mcli cp \
  "/tmp/$OBJECT_NAME" "local/$BUCKET/$PREFIX/$OBJECT_NAME" >/dev/null
for fixture in "${PAIMON_FIXTURES[@]}"; do
  docker cp "$PAIMON_FIXTURE_ROOT/$fixture/." "$CONTAINER_NAME:/tmp/paimon-$fixture" >/dev/null
  docker exec "$CONTAINER_NAME" mcli mirror --overwrite \
    "/tmp/paimon-$fixture" "local/$BUCKET/$PREFIX/$PAIMON_TABLE_PREFIX/$fixture" >/dev/null
done
docker cp "$ICEBERG_FIXTURE_DIRECTORY/." "$CONTAINER_NAME:/tmp/iceberg-table" >/dev/null
docker exec "$CONTAINER_NAME" mcli mirror --overwrite \
  /tmp/iceberg-table "local/$BUCKET/$PREFIX/$ICEBERG_TABLE_RELATIVE" >/dev/null
docker cp "$DELTA_FIXTURE_DIRECTORY/." "$CONTAINER_NAME:/tmp/delta-table" >/dev/null
docker exec "$CONTAINER_NAME" mcli mirror --overwrite \
  /tmp/delta-table "local/$BUCKET/$PREFIX/$DELTA_TABLE_RELATIVE" >/dev/null
docker cp "$HUDI_FIXTURE_DIRECTORY/v6_nonpartitioned/." \
  "$CONTAINER_NAME:/tmp/hudi-table" >/dev/null
docker exec "$CONTAINER_NAME" mcli mirror --overwrite \
  /tmp/hudi-table "local/$BUCKET/$PREFIX/$HUDI_TABLE_RELATIVE" >/dev/null
docker exec "$CONTAINER_NAME" mcli anonymous set download \
  "local/$BUCKET/$PREFIX" >/dev/null

jq -n --arg bucket "$BUCKET" --arg prefix "$PREFIX" '{
  Version: "2012-10-17",
  Statement: [
    {
      Effect: "Allow",
      Action: ["s3:ListAllMyBuckets"],
      Resource: ["*"]
    },
    {
      Effect: "Allow",
      Action: ["s3:GetBucketLocation", "s3:ListBucket"],
      Resource: [("arn:aws:s3:::" + $bucket)]
    },
    {
      Effect: "Allow",
      Action: ["s3:GetObject"],
      Resource: [("arn:aws:s3:::" + $bucket + "/" + $prefix + "/*")]
    }
  ]
}' >"$RUN_ROOT/read-policy.json"
docker cp "$RUN_ROOT/read-policy.json" "$CONTAINER_NAME:/tmp/read-policy.json" >/dev/null
docker exec "$CONTAINER_NAME" mcli admin policy create \
  local "$POLICY_NAME" /tmp/read-policy.json >/dev/null
docker exec "$CONTAINER_NAME" mcli admin user add \
  local "$APP_ACCESS_KEY" "$APP_SECRET_KEY" >/dev/null
docker exec "$CONTAINER_NAME" mcli admin policy attach \
  local "$POLICY_NAME" --user "$APP_ACCESS_KEY" >/dev/null

run_silo_discovery_test() {
  local test_name=$1
  env -u AWS_SESSION_TOKEN \
    AWS_ACCESS_KEY_ID="$APP_ACCESS_KEY" \
    AWS_SECRET_ACCESS_KEY="$APP_SECRET_KEY" \
    PRISENA_SILO_ENDPOINT="$ENDPOINT" \
    PRISENA_SILO_BUCKET="$BUCKET" \
    PRISENA_SILO_PREFIX="$PREFIX" \
    PRISENA_SILO_OBJECT="$OBJECT_NAME" \
    PRISENA_SILO_PAIMON_PREFIX="$PAIMON_TABLE_PREFIX" \
    PRISENA_SILO_ICEBERG_METADATA="$ICEBERG_METADATA_RELATIVE" \
    PRISENA_SILO_DELTA_TABLE="$DELTA_TABLE_RELATIVE" \
    PRISENA_SILO_HUDI_TABLE="$HUDI_TABLE_RELATIVE" \
    cargo test -p prisena-core --test silo_remote_discovery --locked \
      "$test_name" -- --ignored --exact --nocapture
}

run_default_worker_silo_test() {
  local test_name=$1
  env -u AWS_SESSION_TOKEN \
    AWS_ACCESS_KEY_ID="$APP_ACCESS_KEY" \
    AWS_SECRET_ACCESS_KEY="$APP_SECRET_KEY" \
    PRISENA_SILO_ENDPOINT="$ENDPOINT" \
    PRISENA_SILO_BUCKET="$BUCKET" \
    PRISENA_SILO_PREFIX="$PREFIX" \
    PRISENA_SILO_PAIMON_PREFIX="$PAIMON_TABLE_PREFIX" \
    PRISENA_SILO_ICEBERG_METADATA="$ICEBERG_METADATA_RELATIVE" \
    PRISENA_SILO_DELTA_TABLE="$DELTA_TABLE_RELATIVE" \
    PRISENA_SILO_HUDI_TABLE="$HUDI_TABLE_RELATIVE" \
    cargo test -p prisena-default-worker --test silo_workers --locked \
      --no-default-features --features "$DEFAULT_WORKER_SILO_FEATURES" \
      "$test_name" -- --ignored --exact --nocapture
}

# The host's own remote surface is engine-free discovery (ADR-0140): signed
# Bucket Discovery, the Mounted Root check, contained listing and marker-probe
# recognition. Every object read runs in the default Worker, so the Worker
# lanes below are the black-box read checks of the cut-over application.
echo "Running signed host discovery and recognition against the pinned Silo service"
(CDPATH= cd -- "$REPOSITORY_ROOT" && run_silo_discovery_test silo_remote_discovery_round_trip)
echo "Running the Paimon default Worker against the pinned Silo service"
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test paimon_worker::silo_default_worker_paimon_round_trip)
echo "Running the Iceberg default Worker against the pinned Silo service"
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test iceberg_worker::silo_default_worker_iceberg_round_trip)
echo "Running the Delta default Worker against the pinned Silo service"
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test delta_worker::silo_default_worker_delta_round_trip)
echo "Running the Hudi default Worker against the pinned Silo service"
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test hudi_worker::silo_default_worker_hudi_round_trip)

docker stop --time 10 "$CONTAINER_NAME" >/dev/null
echo "Running endpoint-unavailable check"
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_silo_discovery_test silo_discovery_endpoint_unavailable_is_typed)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test paimon_worker::silo_default_worker_paimon_endpoint_unavailable_is_typed)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test iceberg_worker::silo_default_worker_iceberg_endpoint_unavailable_is_typed)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test delta_worker::silo_default_worker_delta_endpoint_unavailable_is_typed)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test hudi_worker::silo_default_worker_hudi_endpoint_unavailable_is_typed)

docker start "$CONTAINER_NAME" >/dev/null
refresh_endpoint
wait_until_ready
echo "Running post-restart recovery check"
(CDPATH= cd -- "$REPOSITORY_ROOT" && run_silo_discovery_test silo_remote_discovery_round_trip)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test paimon_worker::silo_default_worker_paimon_round_trip)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test iceberg_worker::silo_default_worker_iceberg_round_trip)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test delta_worker::silo_default_worker_delta_round_trip)
(CDPATH= cd -- "$REPOSITORY_ROOT" && \
  run_default_worker_silo_test hudi_worker::silo_default_worker_hudi_round_trip)

echo "Silo integration passed for $RELEASE_TAG ($RESOLVED_ARCHITECTURE)"
