#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
cd "$repo_root"

case "$(uname -s):$(uname -m)" in
  Darwin:arm64) platform=macos-aarch64 ;;
  Darwin:x86_64) platform=macos-x86_64 ;;
  *) echo "Parquet native package conformance requires macOS" >&2; exit 1 ;;
esac

configs=(
  build-configs/parquet-plugins-development.json
  build-configs/parquet-verifier-development.json
  build-configs/parquet-auditor-development.json
)
plugins=(parquet-basic parquet-verifier parquet-auditor)
package_root="$repo_root/.scratch/format-build/staging/active/format-plugins/$platform"

bun test tests/parquet-auditor.test.tsx tests/parquet-verifier.test.tsx tests/plugin-capabilities.test.ts tests/provider-routing.test.ts \
  tests/plugin-run-admission.test.tsx
cargo test --locked -p prisena-format-plugin-host --test plugin_packages conformance::tests
cargo test --locked -p prisena-default-worker --no-default-features \
  --features format-parquet,query,generate-parquet --test parquet_worker

for index in "${!configs[@]}"; do
  config="${configs[$index]}"
  plugin="${plugins[$index]}"
  bun run prisena:prepare -- --profile dev --config "$config"
  bun run prisena:verify -- --profile dev --config "$config"
  PRISENA_PLUGIN_TEST_ROOT="$package_root" PRISENA_PLUGIN_TEST_B="$plugin" \
    cargo test --locked -p prisena-format-plugin-host --test plugin_packages \
      -- --ignored --nocapture
done

preview_config=build-configs/parquet-preview-no-query-development.json
bun run prisena:prepare -- --profile dev --config "$preview_config"
bun run prisena:verify -- --profile dev --config "$preview_config"
node scripts/ci/check-parquet-preview-package.mjs "$package_root"
