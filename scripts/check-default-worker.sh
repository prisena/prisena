#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

# The one Worker binary compiles each selected plugin behind `plugin-<id>`
# (ADR-0155); `scripts/build-worker.ts` derives those names from
# plugins/formats/*/plugin.json and adds `query` and `generate`. Keep the
# feature surface and the declared plugins in exact agreement: besides the
# plugin features only `default`, `lifecycle-test-adapter`, `query`,
# `query-test-controls`, `generate` and support features enabled by some
# plugin feature may exist.
features_json="$(
  cargo metadata --locked --no-deps --format-version 1 \
    | jq -c '.packages[] | select(.name == "prisena-default-worker") | .features'
)"
declared_plugins="$(
  for manifest in plugins/formats/*/plugin.json; do
    jq -r '"plugin-" + .id' "$manifest"
  done | sort | jq -R . | jq -sc .
)"
if ! jq -e --argjson plugins "$declared_plugins" '
  . as $features
  | ([keys[] | select(startswith("plugin-"))] | sort) == ($plugins | sort)
    and (.default == ["lifecycle-test-adapter"])
    and has("query") and has("generate") and has("lifecycle-test-adapter")
    and has("query-test-controls") and (."query-test-controls" == [])
    and ([keys[]
          | select(. as $name
              | (["default", "lifecycle-test-adapter", "query", "query-test-controls", "generate"] | index($name)) == null
                and ($name | startswith("plugin-") | not))
          | . as $support
          | [$plugins[] | $features[.][]] | index($support) != null]
         | all)
' <<<"$features_json" >/dev/null; then
  printf '%s\n' "default Worker features do not match the declared plugins and supported capabilities" >&2
  exit 1
fi

plugin_list="$(jq -r '.[]' <<<"$declared_plugins")"
all_plugins="$(jq -r 'join(",")' <<<"$declared_plugins")"

# An Inspection or Query selection must not pull a TPC-H writer into the
# Worker; only `generate` does.
for plugin in $plugin_list; do
  for features in "$plugin" "$plugin,query"; do
    if cargo tree --locked -p prisena-default-worker --no-default-features \
      --features "$features" --edges normal --prefix none \
      | grep -Eq '^prisena-generator '; then
      printf '%s\n' "Inspection-only Worker ($features) unexpectedly reaches a generator" >&2
      exit 1
    fi
  done
done

# A plugin reaches its own format leaf (`prisena-<formatId>`, when the
# workspace has one) and no other declared format's leaf: format crates do not
# call one another, and a selection compiles only its own formats.
workspace_packages="$(
  cargo metadata --locked --no-deps --format-version 1 | jq -r '.packages[].name'
)"
declared_formats="$(
  for manifest in plugins/formats/*/plugin.json; do jq -r '.formatId' "$manifest"; done | sort -u
)"
for manifest in plugins/formats/*/plugin.json; do
  plugin="plugin-$(jq -r '.id' "$manifest")"
  own_format="$(jq -r '.formatId' "$manifest")"
  plugin_tree="$(
    cargo tree --locked -p prisena-default-worker --no-default-features \
      --features "$plugin,query,generate" --edges normal --prefix none
  )"
  for format in $declared_formats; do
    leaf="prisena-$format"
    grep -qx -- "$leaf" <<<"$workspace_packages" || continue
    if [[ "$format" == "$own_format" ]]; then
      if ! grep -Eq "^$leaf " <<<"$plugin_tree"; then
        printf '%s\n' "$plugin does not reach its own format leaf $leaf" >&2
        exit 1
      fi
    elif grep -Eq "^$leaf " <<<"$plugin_tree"; then
      printf '%s\n' "$plugin unexpectedly reaches another format's leaf $leaf" >&2
      exit 1
    fi
  done
done

worker_tree="$(
  cargo tree --locked -p prisena-default-worker --no-default-features \
    --features "$all_plugins,query,generate" --edges normal,build --prefix none
)"
forbidden='^(prisena-core|prisena-format-plugin-host|tauri)( |$)'
if grep -Eq "$forbidden" <<<"$worker_tree"; then
  printf '%s\n' "default Worker graph reaches a host, shell, or external adapter owner:" >&2
  grep -E "$forbidden" <<<"$worker_tree" >&2
  exit 1
fi

selections=()
for plugin in $plugin_list; do
  selections+=("$plugin" "$plugin,query" "$plugin,generate" "$plugin,query,generate")
done
# Development configurations add the Query test controls (`testControls`).
selections+=("$all_plugins,query,generate" "$all_plugins,query,generate,query-test-controls")

for features in "${selections[@]}"; do
  cargo check --locked -p prisena-default-worker --lib --bin prisena-default-worker \
    --no-default-features --features "$features"
done

cargo fmt --all -- --check
cargo test --locked -p prisena-format-plugin-contract
cargo test --locked -p prisena-format-worker-runtime
cargo test --locked -p prisena-plugin-sdk --all-features
cargo test --locked -p prisena-default-worker
# Each plugin's native crate (`plugins/formats/<id>/native`) builds on the SDK
# and its own leaf crates; its tests and lints run with and without its
# features (Generate). Its wire crate (`plugins/formats/<id>/wire`), when it
# has one, has no features.
for manifest in plugins/formats/*/plugin.json; do
  native="prisena-plugin-$(jq -r '.id' "$manifest")"
  for features in --no-default-features --all-features; do
    cargo test --locked -p "$native" "$features"
    cargo clippy --locked -p "$native" --all-targets "$features" -- -D warnings
  done
  if [[ -d "$(dirname "$manifest")/wire" ]]; then
    cargo test --locked -p "$native-wire"
    cargo clippy --locked -p "$native-wire" --all-targets -- -D warnings
  fi
done
cargo test --locked -p prisena-generator --lib \
  --no-default-features --features parquet-writer
for features in "${selections[@]}"; do
  cargo test --locked -p prisena-default-worker --lib \
    --no-default-features --features "$features"
done
cargo clippy --locked -p prisena-format-worker-runtime --all-targets -- -D warnings
cargo clippy --locked -p prisena-plugin-sdk --all-targets -- -D warnings
cargo clippy --locked -p prisena-plugin-sdk --all-targets --all-features -- -D warnings
cargo clippy --locked -p prisena-default-worker --all-targets -- -D warnings
cargo clippy --locked -p prisena-generator --lib \
  --no-default-features --features parquet-writer -- -D warnings
for features in "${selections[@]}"; do
  cargo clippy --locked -p prisena-default-worker --all-targets \
    --no-default-features --features "$features" -- -D warnings
done

printf '%s\n' "default Worker plugin features, isolated libraries, catalog fixtures, and graph are valid"
