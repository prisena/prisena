#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

usage() {
  printf '%s\n' 'Usage: bun run default-worker:check [--plugin <id>]' >&2
  exit 2
}

requested_plugin=""
case $# in
  0) ;;
  2)
    [[ "$1" == "--plugin" && -n "$2" ]] || usage
    requested_plugin="$2"
    ;;
  *) usage ;;
esac

declarations_json="$(jq -cs 'sort_by(.id)' plugins/formats/*/plugin.json)"
declared_plugins="$(jq -c 'map("plugin-" + .id)' <<<"$declarations_json")"
if [[ -n "$requested_plugin" ]] && ! jq -e --arg feature "plugin-$requested_plugin" \
    'index($feature) != null' <<<"$declared_plugins" >/dev/null; then
  printf 'Unknown format plugin %q. Declared IDs: %s\n' "$requested_plugin" \
    "$(jq -r 'map(.id) | join(", ")' <<<"$declarations_json")" >&2
  exit 2
fi

changes_are_plugin_local() {
  local native_root="plugins/formats/$1/native"
  local path
  while IFS= read -r -d '' path; do
    case "$path" in
      */Cargo.toml|*/Cargo.lock|*.generated.rs) ;;
      "$native_root"/src/*|"$native_root"/host_tests/*) continue ;;
    esac
    printf 'Change outside the scoped native sources and Host tests: %q\n' "$path" >&2
    return 1
  done
}

scoped_plugin=""
new_plugin=""
if [[ -n "$requested_plugin" ]]; then
  if ! baseline="$(git merge-base HEAD refs/remotes/origin/main 2>/dev/null)"; then
    printf '%s\n' 'Cannot determine the merge base with origin/main.' >&2
  elif ! git cat-file -e "$baseline:plugins/formats/$requested_plugin" 2>/dev/null; then
    if jq -e --arg id "$requested_plugin" 'any(.[]; .id == $id and (.sources | index("remoteRange") != null))' <<<"$declarations_json" >/dev/null; then
      printf '%s\n' 'A new Range Channel declaration requires the remote feature selection.' >&2
    elif bun run scripts/extension-probe.ts --audit "$baseline" "$requested_plugin" >/dev/null; then
      scoped_plugin="$requested_plugin"
      new_plugin="$requested_plugin"
    fi
  elif {
    git diff --name-only -z --no-renames --ignore-submodules=none "$baseline" HEAD -- &&
    git diff --name-only -z --no-renames --ignore-submodules=none --cached HEAD -- &&
    git diff --name-only -z --no-renames --ignore-submodules=none -- &&
    git ls-files --others --exclude-standard -z --
  } | changes_are_plugin_local "$requested_plugin"; then
    scoped_plugin="$requested_plugin"
  fi
  if [[ -z "$scoped_plugin" ]]; then
    printf '%s\n' 'Running the full Worker matrix for this change scope.' >&2
  fi
fi

# The one Worker binary compiles each selected plugin behind `plugin-<id>`
# (ADR-0155); `scripts/build-worker.ts` derives those names from
# plugins/formats/*/plugin.json and adds `query` and `generate`. Keep the
# feature surface and the declared plugins in exact agreement: besides the
# plugin features only `default`, `lifecycle-test-adapter`, `query`,
# `query-test-controls`, `developer-detail`, `worker-memory-ceiling`, `generate`,
# `remote-sources`, `test-support` and
# support features enabled by some plugin feature may exist.
metadata_json="$(cargo metadata --locked --no-deps --format-version 1)"
features_json="$(jq -c '.packages[] | select(.name == "prisena-default-worker") | .features' <<<"$metadata_json")"
test_support="$(jq -c --argjson plugins "$declared_plugins" '
  [.packages[]
   | select(.name as $name | any($plugins[]; "prisena-" + . == $name))
   | select(.features | has("test-support"))
   | .name + "?/test-support"] | sort
' <<<"$metadata_json")"
remote_features="$(jq -c '[.[] | select(.sources | index("remoteRange")) | "prisena-plugin-" + .id + "?/remote-sources"]' <<<"$declarations_json")"
if ! jq -e --argjson plugins "$declared_plugins" --argjson test_support "$test_support" --argjson remote_features "$remote_features" '
  . as $features
  | ([keys[] | select(startswith("plugin-"))] | sort) == ($plugins | sort)
    and (.default == ["lifecycle-test-adapter"])
    and has("query") and has("generate") and has("lifecycle-test-adapter")
    and has("query-test-controls") and (."query-test-controls" == [])
    and (."developer-detail" == ["prisena-format-worker-runtime/developer-detail", "dep:regex-syntax"])
    and (."worker-memory-ceiling" == ["prisena-format-worker-runtime/worker-memory-ceiling"])
    and (."remote-sources" == $remote_features)
    and (."test-support" | type == "array" and sort == $test_support)
    and ([keys[]
          | select(. as $name
              | (["default", "lifecycle-test-adapter", "query", "query-test-controls", "developer-detail", "worker-memory-ceiling", "generate", "remote-sources", "test-support"] | index($name)) == null
                and ($name | startswith("plugin-") | not))
          | . as $support
          | [$plugins[] | $features[.][]] | index($support) != null]
         | all)
' <<<"$features_json" >/dev/null; then
  printf '%s\n' "default Worker features do not match the declared plugins and supported capabilities" >&2
  exit 1
fi

plugin_ids="$(jq -r '.[].id' <<<"$declarations_json")"
all_plugins="$(jq -r 'join(",")' <<<"$declared_plugins")"
selected_ids="${scoped_plugin:-$plugin_ids}"
composed_features="$all_plugins,query,generate"
if [[ -n "$scoped_plugin" ]]; then
  composed_features="plugin-$scoped_plugin,query,generate"
fi
if [[ -n "$new_plugin" ]]; then
  composed_features="plugin-parquet,plugin-$new_plugin,query,generate"
fi

selections=()
for plugin in $selected_ids; do
  feature="plugin-$plugin"
  selections+=("$feature" "$feature,query" "$feature,generate" "$feature,query,generate")
done
if [[ -z "$scoped_plugin" ]]; then
  # The development composition adds Query test controls and Developer Detail.
  selections+=("$composed_features" "$composed_features,query-test-controls,developer-detail")
  if [[ -f build-configs/delta-memory-ceiling-development.json ]]; then
    selections+=("plugin-parquet,plugin-delta,query,generate,query-test-controls,developer-detail,worker-memory-ceiling")
  fi
  remote_plugins="$(jq -r '.[] | select(.sources | index("remoteRange")) | .id' <<<"$declarations_json")"
  for plugin in $remote_plugins; do
    selections+=("plugin-$plugin,query,developer-detail,remote-sources")
  done
elif [[ -n "$new_plugin" ]]; then
  selections+=("$composed_features")
fi
printf 'Worker selections (%s)\n' "${#selections[@]}"
printf '  %s\n' "${selections[@]}"

# An Inspection or Query selection must not pull a TPC-H writer into the
# Worker; only `generate` does.
for plugin in $selected_ids; do
  for features in "plugin-$plugin" "plugin-$plugin,query"; do
    inspection_tree="$(cargo tree --locked -p prisena-default-worker --no-default-features \
      --features "$features" --edges normal --prefix none)"
    if grep -Eq '^prisena-generator ' <<<"$inspection_tree"; then
      printf '%s\n' "Inspection-only Worker ($features) unexpectedly reaches a generator" >&2
      exit 1
    fi
  done
done

# Match how plugin-cli.ts resolves the CLI in the selected Worker's graph.
engine_features() {
  sed 's/ (\*)$//' | awk '/^(arrow(-[^ ]+)?|datafusion(-[^ ]+)?|parquet|tokio(-[^ ]+)?|tonic(-[^ ]+)?) v/' | LC_ALL=C sort -u
}

check_engine_features() {
  local features="$1" worker_tree="$2" test_tree="$3"
  local qualified="prisena-default-worker/${features//,/,prisena-default-worker/}"
  local cli_tree worker_engine package
  cli_tree="$(cargo tree --locked -p prisena-default-worker -p prisena-plugin-harness \
    --no-default-features --features "$qualified,prisena-plugin-harness/cli" \
    --edges normal,build --prefix none --format '{p}|{f}')"
  worker_engine="$(engine_features <<<"$worker_tree")"
  for package in arrow datafusion parquet tokio tonic; do
    if ! grep -Eq "^$package v" <<<"$worker_engine"; then
      printf 'Worker graph for %s is missing %s\n' "$features" "$package" >&2
      exit 1
    fi
  done
  if ! diff -u -L 'Worker' -L 'Plugin CLI' \
      <(printf '%s\n' "$worker_engine") <(engine_features <<<"$cli_tree") ||
     ! diff -u -L 'Worker' -L 'Host tests' \
      <(printf '%s\n' "$worker_engine") <(engine_features <<<"$test_tree"); then
    printf 'Worker, CLI and Host tests must share engine features for %s\n' "$features" >&2
    exit 1
  fi
}

# Each plugin reaches its own format leaf and preserves its engine features
# across the three Cargo invocations for the same selection.
workspace_packages="$(jq -r '.packages[].name' <<<"$metadata_json")"
declared_formats="$(jq -r 'map(.formatId) | unique[]' <<<"$declarations_json")"
for plugin in $selected_ids; do
  features="plugin-$plugin,query,generate"
  own_format="$(jq -r --arg id "$plugin" '.[] | select(.id == $id).formatId' <<<"$declarations_json")"
  plugin_tree="$(
    cargo tree --locked -p prisena-default-worker --no-default-features \
      --features "$features" --edges normal,build --prefix none --format '{p}|{f}'
  )"
  test_tree="$(cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$features,test-support" --edges normal,build,dev --prefix none --format '{p}|{f}')"
  for format in $declared_formats; do
    leaf="prisena-$format"
    grep -qx -- "$leaf" <<<"$workspace_packages" || continue
    if [[ "$format" == "$own_format" ]]; then
      if ! grep -Eq "^$leaf " <<<"$plugin_tree"; then
        printf '%s\n' "plugin-$plugin does not reach its own format leaf $leaf" >&2
        exit 1
      fi
    elif grep -Eq "^$leaf " <<<"$plugin_tree"; then
      printf '%s\n' "plugin-$plugin unexpectedly reaches another format's leaf $leaf" >&2
      exit 1
    elif grep -Eq "^$leaf " <<<"$test_tree"; then
      printf '%s\n' "plugin-$plugin tests unexpectedly reach another format's leaf $leaf" >&2
      exit 1
    fi
  done

  for other in $plugin_ids; do
    if [[ "$other" != "$plugin" ]] && grep -Eq "^prisena-plugin-$other " <<<"$test_tree"; then
      printf '%s\n' "plugin-$plugin tests unexpectedly reach unselected native crate prisena-plugin-$other" >&2
      exit 1
    fi
  done
  for upstream in deltalake-core iceberg; do
    if ! grep -Eq "^$upstream " <<<"$plugin_tree" && grep -Eq "^$upstream " <<<"$test_tree"; then
      printf '%s\n' "plugin-$plugin tests unexpectedly reach $upstream" >&2
      exit 1
    fi
  done
  check_engine_features "$features" "$plugin_tree" "$test_tree"
done

worker_tree="$(
  cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$composed_features" --edges normal,build --prefix none --format '{p}|{f}'
)"
remote_worker_tree="$(
  cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$composed_features,remote-sources" --edges normal,build --prefix none --format '{p}|{f}'
)"
forbidden='^(prisena-core|prisena-format-plugin-host|prisena-plugin-harness|prisena-storage-access|tauri)( |$)'
if grep -Eq "$forbidden" <<<"$worker_tree"$'\n'"$remote_worker_tree"; then
  printf '%s\n' "default Worker graph reaches a host, shell, or external adapter owner:" >&2
  grep -E "$forbidden" <<<"$worker_tree"$'\n'"$remote_worker_tree" >&2
  exit 1
fi

if [[ -z "$scoped_plugin" || -n "$new_plugin" ]]; then
  composed_test_tree="$(cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$composed_features,test-support" --edges normal,build,dev --prefix none --format '{p}|{f}')"
  check_engine_features "$composed_features" "$worker_tree" "$composed_test_tree"
fi
if [[ -n "$scoped_plugin" ]]; then
  if ! grep -Eq "^prisena-plugin-$scoped_plugin " <<<"$worker_tree"; then
    printf 'Scoped Worker does not reach its selected native crate prisena-plugin-%s\n' "$scoped_plugin" >&2
    exit 1
  fi
  if [[ -n "$new_plugin" ]] && ! grep -Eq '^prisena-plugin-parquet ' <<<"$worker_tree"; then
    printf '%s\n' 'The new plugin composition must reach the Parquet adapter.' >&2
    exit 1
  fi
  scoped_tree="$worker_tree"
  if [[ -n "$new_plugin" ]]; then
    scoped_tree+=$'\n'"$composed_test_tree"
  fi
  for plugin in $plugin_ids; do
    if [[ -n "$new_plugin" && "$plugin" == parquet ]]; then
      continue
    fi
    if [[ "$plugin" != "$scoped_plugin" ]] && grep -Eq "^prisena-plugin-$plugin " <<<"$scoped_tree"; then
      printf 'Scoped Worker unexpectedly reaches unselected native crate prisena-plugin-%s\n' "$plugin" >&2
      exit 1
    fi
  done
fi

# Workspace format/tests/Clippy run in the standard local checks. This gate
# adds feature combinations those checks do not compile; Clippy also checks
# each selected binary, so a separate cargo check pass adds no coverage.
cargo test --locked -p prisena-plugin-sdk --all-features
# Each plugin's native crate (`plugins/formats/<id>/native`) builds on the SDK
# and its own leaf crates; its tests and lints run with and without its
# features (Generate). A crate without features needs only one pass; wire
# crates have no features and are covered by the workspace checks.
for plugin in $selected_ids; do
  native="prisena-plugin-$plugin"
  feature_modes=(--no-default-features)
  if jq -e --arg name "$native" '.packages[] | select(.name == $name) | .features | length > 0' \
      <<<"$metadata_json" >/dev/null; then
    feature_modes+=(--all-features)
  fi
  for features in "${feature_modes[@]}"; do
    cargo test --locked -p "$native" "$features"
    cargo clippy --locked -p "$native" --all-targets "$features" -- -D warnings
  done
done
if [[ -z "$scoped_plugin" ]]; then
  cargo test --locked -p prisena-generator --lib \
    --no-default-features --features parquet-writer
fi
for features in "${selections[@]}"; do
  cargo test --locked -p prisena-default-worker --lib \
    --no-default-features --features "$features,test-support"
done
cargo clippy --locked -p prisena-plugin-sdk --all-targets --all-features -- -D warnings
if [[ -z "$scoped_plugin" ]]; then
  cargo clippy --locked -p prisena-generator --lib \
    --no-default-features --features parquet-writer -- -D warnings
fi
for features in "${selections[@]}"; do
  cargo clippy --locked -p prisena-default-worker --all-targets \
    --no-default-features --features "$features,test-support" -- -D warnings
done

if [[ -n "$scoped_plugin" ]]; then
  printf 'Scoped Worker plugin %s features, isolated libraries, catalog fixtures, and graph are valid\n' "$scoped_plugin"
else
  printf '%s\n' 'default Worker plugin features, isolated libraries, catalog fixtures, and graph are valid'
fi
