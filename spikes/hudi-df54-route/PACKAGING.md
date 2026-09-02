# Hudi dependency packaging and product-adoption decision

> **Status:** isolated dependency evidence, not application integration
>
> **Observed:** 2026-08-30
>
> **Upstream base:** official `apache/hudi-rs` PR #698 head
> `c3e4009136443057be564b717c41c99420ae821c`, plus
> `hudi-pr698-df54-caller-owned-store.patch`

## Decision

Use a **reviewed Git fork pinned to one immutable commit** as the temporary
product dependency if the next step is to create `prisena-hudi` now. Make the
fork an explicit dependency-policy decision and set an exit condition: return
to published upstream crates when Hudi releases the required caller-owned
storage seam on Prisena's accepted DataFusion/Arrow/object-store cohort.

Do not treat the locally generated `.crate` files as release-ready artifacts:
they omit the repository's `LICENSE` and `NOTICE`, and `hudi-datafusion` cannot
be independently packaged against crates.io until matching `hudi-core
0.5.0-dev` is published. An audited vendor is technically viable but is the
second choice because Prisena would own notice assembly, checksums, source
updates, and every upstream diff.

This recommendation is what permits the next `prisena-hudi` module. Waiting
for an upstream release does not permit implementation now; an audited vendor
could, but only after its licensing and update procedure is accepted.

### Worktree outcome after this comparison

ADR-0085 subsequently selects the **audited vendored snapshot** for this
worktree because no external fork creation or maintenance authority was
granted. The repository now retains the exact LICENSE/NOTICE, reduced
production source, provenance, patch and source checksums, independent
lockfile, and offline verifier under `third_party/hudi-rs/`. The immutable
controlled fork remains the preferred exit when explicitly authorized; this
does not retroactively make vendor maintenance cheaper than the comparison
above.

## Commands and package results

The following commands ran in the exact patched temporary checkout. Nothing
was published.

```bash
cargo package -p hudi-core --allow-dirty --no-default-features --list
cargo package -p hudi-core --allow-dirty --no-default-features

cargo package -p hudi-datafusion --allow-dirty --no-default-features --list
cargo package -p hudi-datafusion --allow-dirty --no-default-features
```

`hudi-core` assembled and verified normally:

- 209 files;
- 6.7 MiB uncompressed as reported by Cargo;
- 1,000,688-byte `.crate` (`977.2 KiB` as reported by Cargo);
- SHA-256
  `2e33a3b5756581bb98dbc0eff5699b643ea5021a918c68565a45911f8a4c5d7c`.

`hudi-datafusion` initially failed before assembly verification with:

```text
failed to select a version for hudi-core = "^0.5.0-dev"
candidate versions found which didn't match: 0.4.0, 0.4.0-rc.1, 0.3.0, ...
```

`--no-verify` alone does not bypass dependency preparation. The package then
assembled and verified successfully only when Cargo was given a temporary
registry patch for the sibling core source:

```bash
cargo package -p hudi-datafusion \
  --allow-dirty --no-default-features \
  --config 'patch.crates-io.hudi-core.path="crates/core"'
```

Result:

- 13 files;
- 344.6 KiB uncompressed as reported by Cargo;
- 78,309-byte `.crate` (`76.5 KiB` as reported by Cargo);
- SHA-256
  `0dd7f4dabb7182744d0f9cc8fd912fda8b6c417e6127f3723392ce5a23f05235`.

The exact hashes are also stored in `PACKAGE_SHA256SUMS`; `check-packages.sh`
verifies a regenerated checkout's `target/package` directory.

## Package contents and minimum distributable source

### `hudi-core`

The package contains the normalized/original manifests, README, two Avro
schemas, all production Rust modules, four integration-test sources, and a
large test-data tree including HFiles, Parquet files, log blocks, timelines,
and table properties.

Production compilation needs:

- normalized manifest and lock resolution;
- `src/**`;
- `schemas/HoodieDeleteRecord.avsc` and
  `schemas/HoodieDeleteRecordList.avsc`;
- README and distribution notices.

The packaged `tests/**` fixtures are useful for upstream verification but are
not required to compile the product dependency. They account for most of the
6.7 MiB package and should be excluded by an upstream package-contents decision
if minimal distribution size matters.

### `hudi-datafusion`

The 13 packaged files are:

- normalized/original manifests, lockfile, README, VCS record;
- `src/lib.rs`, `src/hudi_exec.rs`, and two `src/util` files;
- the caller-owned route, plan, and query tests plus one small properties
  fixture.

Production compilation needs the manifest, README, and `src/**`; its tests are
not required at runtime.

### LICENSE and NOTICE gate

Both manifests declare `license = "Apache-2.0"`, but `cargo package --list` and
the generated tarballs contain neither `LICENSE` nor `NOTICE`. The repository
root has an 11 KiB Apache-2.0 `LICENSE` and a 163-byte ASF `NOTICE` identifying
Apache Hudi RS and the Apache Software Foundation.

Therefore:

- a Git fork preserves the authoritative root files and history, but Prisena's
  shipping notice assembly must still include them;
- an audited vendor must copy the exact root `LICENSE` and `NOTICE` beside the
  two vendored packages and include them in product attribution;
- a future upstream package should include crate-local copies or an accepted
  Cargo packaging arrangement before its `.crate` is considered a complete
  distribution artifact.

The isolated consumer copied those two root files to its `vendor/` root solely
to demonstrate the required vendor layout. This is engineering evidence, not
legal advice or release acceptance.

## Crate relationship after packaging

Cargo normalizes the workspace path dependency in `hudi-datafusion` to:

```toml
[dependencies.hudi-core]
version = "0.5.0-dev"
features = ["datafusion"]
default-features = false
```

The original sibling `path = "../core"` is intentionally absent from the
generated package. Consequences:

1. A registry release must publish `hudi-core` before `hudi-datafusion` can be
   prepared normally.
2. A local pair of generated packages needs a local registry or
   `[patch.crates-io] hudi-core = { path = ... }`.
3. A Git dependency on the common repository/revision naturally keeps both
   crates on one source revision and retains the sibling path relationship.
4. A vendor must record both package hashes and update them atomically.

The normalized packages resolve the intended engine cohort:

- DataFusion `54.1.0`;
- Arrow/Parquet `58.4.0`;
- `object_store` `0.13.2`;
- Rust minimum `1.91.1` (the fresh consumer used Rust `1.94`).

For the currently proved route, use `default-features = false`. Hudi's default
enables the RocksDB spill tier and its native build requirements; Lance is a
separate optional feature. A product decision to enable spill or Lance needs
its own dependency, license, build-toolchain, and runtime-budget gates.

## Fresh packaged consumer proof

The two generated `.crate` files were extracted into a new directory:

```text
/private/tmp/hudi-packaged-consumer-20260830/
  vendor/hudi-core-0.5.0-dev/
  vendor/hudi-datafusion-0.5.0-dev/
  vendor/LICENSE
  vendor/NOTICE
```

The consumer depends on those two paths and patches the normalized
`hudi-datafusion → hudi-core` registry edge to the extracted core package. It
has no dependency or text reference to the patched Git checkout. `cargo tree`
shows only:

```text
hudi-packaged-consumer
├── datafusion v54.1.0
├── hudi-core v0.5.0-dev (.../vendor/hudi-core-0.5.0-dev)
├── hudi-datafusion v0.5.0-dev (.../vendor/hudi-datafusion-0.5.0-dev)
└── object_store v0.13.2
```

Two tests use fixtures copied into the consumer itself and a mutation-denying
caller-owned InMemory store:

1. COW: filters IDs 1 and 4 and returns updated Alice/false plus Diana/true.
2. MOR: reads the official V6 Avro-log fixture and returns rider-D's merged
   fare `25.0` rather than the base value `33.90`.

Both passed from the fresh package sources. A second run passed with
`cargo test --locked --offline`, proving the tests do not need the temporary
Git checkout or a network. The consumer also passed rustfmt and all-target
Clippy with warnings denied.

## Product adoption options

| Option | Can create `prisena-hudi` next? | Benefits | Blocking cost/risk |
| --- | --- | --- | --- |
| Wait for upstream release | No, not today | Published provenance; upstream owns packaging, updates, and inter-crate release order | No released caller-owned seam on Prisena's cohort; timing and final DF version are external |
| Maintain an immutable Git fork | **Yes — recommended temporary route** | Preserves upstream history and root notices; pins both crates to one reviewed revision; smallest delta from the already-tested patch; easy upstream comparison | Requires an explicit dependency-policy decision, fork maintenance, CI against upstream, and a planned exit to crates.io |
| Audited vendor of generated packages | Yes, after a separate vendor acceptance | Build is independent of Git and was proved offline; exact source and checksums can be frozen | Prisena owns LICENSE/NOTICE assembly, atomic two-crate updates, source audit, security fixes, package pruning, and every future diff |

### Recommended transition

1. Record an ADR/dependency-policy exception for one immutable fork revision.
2. Create `prisena-hudi` against `hudi-core` and `hudi-datafusion` from that
   same revision, with default features disabled.
3. Keep all Hudi behavior behind the format module; do not leak upstream types
   into `prisena-core` or the frontend seam.
4. Run the existing patch verifier, semantic MOR matrix, and package consumer
   in dependency-update CI.
5. Replace the fork with published upstream crates only after package notices,
   caller-owned storage, engine cohort, and the admitted fixture matrix all
   pass unchanged.

## Primary sources

- [Official apache/hudi-rs repository](https://github.com/apache/hudi-rs)
- [Official PR #698](https://github.com/apache/hudi-rs/pull/698)
- [Exact upstream base commit](https://github.com/apache/hudi-rs/commit/c3e4009136443057be564b717c41c99420ae821c)
- [Cargo package documentation](https://doc.rust-lang.org/cargo/commands/cargo-package.html)
- [Cargo dependency overrides](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html)
- [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)
