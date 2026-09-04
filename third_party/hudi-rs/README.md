# Audited Hudi Rust dependency snapshot

> **Temporary source dependency — not release readiness or product support**

This directory is a reduced, auditable snapshot of the two Hudi Rust crates
needed before a future `prisena-hudi` module can be considered. It is not an
official Apache Hudi release, is not a Prisena workspace member, and adds no
user-visible Hudi capability by itself.

## Source identity

- Official repository: <https://github.com/apache/hudi-rs>
- Official PR: <https://github.com/apache/hudi-rs/pull/698>
- Upstream base commit: `c3e4009136443057be564b717c41c99420ae821c`
- Prisena compatibility/caller-owned-storage patch:
  `../../spikes/hudi-df54-route/hudi-pr698-df54-caller-owned-store.patch`
- Patch SHA-256:
  `31c7d025983f6637b1de1b94c2aa6881819979770361f837a9363d3f5c7a9e58`

`UPSTREAM_README.md`, `LICENSE`, and `NOTICE` are exact copies from that
patched checkout's upstream root. `PROVENANCE.toml` records the machine-checkable
identity.

On 2026-09-03 Prisena added the separately recorded
`patches/0001-decode-parquet-url-path-once.patch` (SHA-256
`46d6df5962b2ae0238fe54bb2680c080b0102dcd6b6438f2fc24c84f725399c5`).
It changes only the COW DataFusion adapter's Parquet object-path conversion:
an already escaped URL path is decoded once into `object_store::Path`, avoiding
double escaping of spaces, Unicode and literal percent sequences. The upstream
base commit, original compatibility patch, dependency pins and strict contained
read-only store are unchanged. The regression is exercised at the consumer seam
by `cow_query_decodes_url_paths_once_without_weakening_containment` in
`crates/prisena-hudi/src/tests.rs`, and by the generated 64-target roundtrip gate.

## Included source

Only the two production crates and their required inputs are retained:

- `crates/core/src/**`;
- `crates/core/schemas/**`;
- `crates/datafusion/src/**`;
- the two crate manifests and reduced two-member workspace manifest;
- the upstream toolchain declaration, README, LICENSE, and NOTICE;
- provenance, source checksums, and verification script.

The original reduction retained the complete upstream `src/**` trees, including
`#[cfg(test)]` modules colocated with implementations. External `tests/`, test
fixture archives, the `hudi-test` crate, Python/C++ bindings, benchmarks,
release automation, and unrelated crates are deliberately absent. Crate-local
dev-dependencies on the omitted `hudi-test` crate were removed. No production
Rust source was rewritten during reduction; the separately recorded URI-path
patch above is a later, narrowly scoped change to that source identity.

## Dependency contract

The admitted cohort is:

- DataFusion `54.1.0`;
- Arrow/Parquet `58.4.0`;
- `object_store` `0.13.2`;
- Rust `1.94` for verification, with upstream MSRV `1.91.1` retained.

Every Prisena consumer must declare `default-features = false`. The upstream
default enables the RocksDB spill tier; Lance is also optional. Neither native
spill nor Lance has passed Prisena's dependency, license, build, resource, or
shipping gates.

The vendored pair is intentionally outside the root Cargo workspace. Creating
`prisena-hudi`, adding workspace membership, or editing root Cargo policy is a
later explicitly authorized step.

## Verify

From the repository root:

```bash
third_party/hudi-rs/verify.sh
```

The script verifies every retained-file hash and the exact patch identity,
then runs locked/offline checks, rustfmt, and warnings-denied Clippy for the two
production libraries with default features disabled.

The separate packaging evidence at
`../../spikes/hudi-df54-route/PACKAGING.md` records a fresh consumer built from
the generated local packages. That consumer passes caller-owned COW and real
Avro-log MOR queries with `cargo test --locked --offline`; it contains no path
to the upstream Git checkout.

## Update procedure

Do not edit vendored upstream source in place without replacing the recorded
source identity.

1. Create a clean checkout of the recorded or newly reviewed upstream commit.
2. Apply the reviewed compatibility patch.
3. Run the full spike semantic and package-consumer gates.
4. Copy only the allowlisted production files described above.
5. Review the complete old/new source diff, including security-sensitive
   storage, timeline, log, merge, and provider changes.
6. Regenerate `SOURCE_SHA256SUMS` and update `PROVENANCE.toml` atomically.
7. Re-run `verify.sh`, license/NOTICE review, and the complete Prisena gates
   required by the dependency decision.

Exit this vendor at the first accepted immutable controlled fork or published
upstream release that preserves the admitted engine cohort, caller-owned
storage, COW/MOR semantics, and notice obligations.
