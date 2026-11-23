#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

# The Host (prisena-core, and the Tauri package `prisena` with and without the
# embedded-asset feature) must stay engine-free on both macOS targets: its
# normal and build dependency edges, as resolved by Cargo, may not reach an
# engine or any workspace package besides the Host's own (ADR-0144, ADR-0155),
# so a format leaf, the Worker runtime or a helper added later is refused
# without being named here. The schema export (`prisena-schemas`, which
# `bun run wire:write` runs) is held to the same rule; besides the Host's
# packages it may reach each plugin's wire crate (`plugins/formats/<id>/wire`),
# never a plugin's native crate or format leaf. Every violation is printed with
# the inverted dependency path that reaches it.
engines='^(datafusion|datafusion[-_].*|arrow|arrow[-_].*|parquet)$'
# The HDFS contract leaf only decodes saved settings on main.
host_packages='prisena|prisena-core|prisena-model|prisena-hdfs-contract|prisena-format-plugin-contract|prisena-format-plugin-host|prisena-storage-access|prisena-worker-diagnostics'
schema_packages="$host_packages|prisena-schemas|prisena-plugin-[a-z0-9-]+-wire"
hdfs_packages='prisena-hdfs-contract|prisena-hdfs-file-observation|prisena-hdfs-nn|prisena-hdfs-dn'
targets=(aarch64-apple-darwin x86_64-apple-darwin)

violations=0
# check_graph <package> <features> <allowed workspace packages>
check_graph() {
  local package="$1" features="$2" allowed="^($3)\$" arguments target graph names name
  for target in "${targets[@]}"; do
    arguments=(tree --locked -p "$package" --edges normal,build --target "$target")
    if [[ -n "$features" ]]; then
      arguments+=(--features "$features")
    fi
    graph="$(cargo "${arguments[@]}" --prefix none --format '{p}|{f}' | sed 's/ (\*)$//')"
    names="$(awk -F '|' '{ split($1, fields, " "); print fields[1] }' <<<"$graph" | sort -u)"
    if [[ -z "$names" ]]; then
      printf '%s\n' "cargo tree resolved no packages for $package ($target)" >&2
      exit 1
    fi
    if awk -F '|' '$1 ~ /^prisena-format-plugin-host / && $2 ~ /(^|,)harness-inherit-stderr(,|$)/ { enabled=1 } END { exit !enabled }' <<<"$graph"; then
      violations=$((violations + 1))
      printf 'Worker stderr inheritance is reachable from %s%s on %s:\n' \
        "$package" "${features:+ [$features]}" "$target" >&2
      cargo "${arguments[@]}" --format '{p} [{f}]' --invert prisena-format-plugin-host >&2 || true
    fi
    while IFS= read -r name; do
      [[ -z "$name" ]] && continue
      violations=$((violations + 1))
      printf 'engine-free graph violation: %s%s on %s reaches %s:\n' \
        "$package" "${features:+ [$features]}" "$target" "$name" >&2
      cargo "${arguments[@]}" --invert "$name" >&2 || true
    done < <(
      grep -E "$engines" <<<"$names" || true
      grep -E '^prisena(-|$)' <<<"$names" | grep -Ev "$allowed" || true
    )
  done
}
check_graph prisena-core "" "$host_packages"
check_graph prisena-core s3 "$host_packages"
check_graph prisena-core sftp "$host_packages"
check_graph prisena-core hdfs "$host_packages|$hdfs_packages"
check_graph prisena-core hdfs-kerberos "$host_packages|$hdfs_packages|prisena-hdfs-auth"
check_graph prisena "" "$host_packages"
check_graph prisena tauri/custom-protocol "$host_packages"
check_graph prisena remote-sources,tauri/custom-protocol "$host_packages|$hdfs_packages|prisena-credential-vault|prisena-hdfs-auth"
check_graph prisena-schemas "" "$schema_packages"
check_graph prisena-storage-access "" "prisena-storage-access"
check_graph prisena-storage-access loopback "prisena-storage-access"
check_graph prisena-storage-access s3 "prisena-storage-access"
check_graph prisena-storage-access sftp "prisena-storage-access"
check_graph prisena-storage-access hdfs "prisena-storage-access|$hdfs_packages"
check_graph prisena-storage-access hdfs-kerberos "prisena-storage-access|$hdfs_packages|prisena-hdfs-auth"
if ((violations > 0)); then
  printf '%s\n' "engine-free dependency graphs contain $violations forbidden implementation edge(s)" >&2
  exit 1
fi

printf '%s\n' "Host, schema export and Storage Access Layer graphs exclude engines and harness stderr inheritance on both macOS targets"
