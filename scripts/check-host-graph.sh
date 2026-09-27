#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

# The Host (prisena-core, and the Tauri package `prisena` with and without the
# embedded-asset feature) must stay engine-free on both macOS targets: its
# normal and build dependency edges, as resolved by Cargo, may not reach an
# engine or any workspace package besides the Host's own (ADR-0144, ADR-0155),
# so a format leaf, the Worker runtime or a helper added later is refused
# without being named here. Every violation is printed with the inverted
# dependency path that reaches it.
engines='^(datafusion|datafusion[-_].*|arrow|arrow[-_].*|parquet)$'
host_packages='^(prisena|prisena-core|prisena-model|prisena-credential-vault|prisena-format-plugin-contract|prisena-format-plugin-host)$'
forbidden_names() {
  local names
  names="$(cat)"
  grep -E "$engines" <<<"$names" || true
  grep -E '^prisena(-|$)' <<<"$names" | grep -Ev "$host_packages" || true
}
roots=("prisena-core|" "prisena|" "prisena|tauri/custom-protocol")
targets=(aarch64-apple-darwin x86_64-apple-darwin)

violations=0
for target in "${targets[@]}"; do
  for root in "${roots[@]}"; do
    package="${root%%|*}"
    features="${root#*|}"
    arguments=(tree --locked -p "$package" --no-default-features --edges normal,build --target "$target")
    if [[ -n "$features" ]]; then
      arguments+=(--features "$features")
    fi
    names="$(cargo "${arguments[@]}" --prefix none --format '{p}' | awk '{ print $1 }' | sort -u)"
    if [[ -z "$names" ]]; then
      printf '%s\n' "cargo tree resolved no packages for $package ($target)" >&2
      exit 1
    fi
    while IFS= read -r name; do
      [[ -z "$name" ]] && continue
      violations=$((violations + 1))
      printf 'host graph violation: %s%s on %s reaches %s:\n' \
        "$package" "${features:+ [$features]}" "$target" "$name" >&2
      cargo "${arguments[@]}" --invert "$name" >&2 || true
    done < <(forbidden_names <<<"$names")
  done
done
if ((violations > 0)); then
  printf '%s\n' "host dependency graph contains $violations forbidden implementation edge(s)" >&2
  exit 1
fi

cargo fmt --all -- --check
# Native codegen reads the generated icon on a fresh checkout as well.
bun run icon
cargo check --locked -p prisena-core
cargo check --locked -p prisena

printf '%s\n' "host graph is engine-free on both macOS targets"
