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

echo "Silo integration script lifecycle contract passed"
