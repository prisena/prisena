# Hudi read-only dependency cohort probe

> Isolated H1 preparation, outside Prisena's Cargo workspace. This directory
> does not select an application dependency or enable Hudi capabilities.
> Its query tests use trusted official fixtures and stock storage; they grant
> no production metadata, P/W, controlled-reader or native row authority.

Observed 2026-10-26. The owning stages and remaining acceptance are in
[the Hudi plugin plan](../../docs/HUDI_PLUGIN_PLAN.md).

## Selected candidate

The candidate is the complete official `apache/hudi-rs` archive at
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`, plus
[hudi-cc5365-df551-optional-lance.patch](hudi-cc5365-df551-optional-lance.patch).
The archive is fetched only from [the official immutable codeload URL](https://codeload.github.com/apache/hudi-rs/tar.gz/cc5365b59a4fc84051718fbb40abe2dd444ce0ba):

- archive SHA-256: `59f28c314c9557bdcd992cc1444d9f116d8464f07c33aa66fc086d8dfeaca084`;
- archive length: 9,714,545 bytes;
- [full inventory](UPSTREAM_INVENTORY.json): 686 files/directories/symlinks,
  each with its exact mode and file hash or link target;
- the preparation output retains an untouched `original/` tree, including
  original manifests, ASF LICENSE/NOTICE, fixtures and all bindings;
- `upstream/` is a separate complete copy with the exact patch applied.

The latest release, 0.5.0, targets DF54/Arrow58 and would need a forward port.
The current source already has the DF55 adapter and its subsequent semantic
fixes, so it is the lower-delta candidate for this probe. The old August
`c3e4009` PR state and its DF54 backport remain historical evidence. Selecting
this candidate for investigation is not a root dependency-policy decision.
[Research and exact official source links](../../docs/research/hudi-read-only-plugin-research-20261026.md).

The patch changes 12 exact upstream paths. It pins the Hudi workspace's
DataFusion family declarations to 55.1.0 and Arrow/Parquet declarations to
59.3.0. It introduces an optional `lance` feature while preserving upstream's
existing default-on behavior. The feature forwards through `hudi-datafusion`
and `hudi`; a no-feature physical-reader/schema request for Lance explicitly
refuses. Backend-specific tests are gated and a no-feature refusal test is
added. Lance-only stored options are retained only when Lance or upstream unit
tests are selected. The test helper no longer silently re-enables provider defaults.
No caller-owned-store, metadata hardening, resource-account, revision or
physical-reader authority patch is smuggled into this dependency probe.

The standalone harness selects no Hudi defaults. It uses the existing checked
Arrow-Avro source copied from the application tree and verified against
[its complete inventory](CHECKED_AVRO_INVENTORY.json). Its lock is independent;
the application manifest, lock and source trees are read only.

## Reproduce

Run from the repository root with a new temporary output path:

```bash
python3 spikes/hudi-readonly-cohort/verify.py prepare /private/tmp/hudi-cohort-fresh
python3 spikes/hudi-readonly-cohort/verify.py metadata /private/tmp/hudi-cohort-fresh
python3 spikes/hudi-readonly-cohort/verify.py fmt /private/tmp/hudi-cohort-fresh
python3 spikes/hudi-readonly-cohort/verify.py check /private/tmp/hudi-cohort-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
python3 spikes/hudi-readonly-cohort/verify.py clippy /private/tmp/hudi-cohort-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
```

`prepare` copies the tracked standalone lock. Cargo defaults to locked/offline
operation, uses Rust 1.98.1 and two compiler jobs, and writes all output outside
the workspace. `--archive PATH` reuses a downloaded official archive after
verifying its exact checksum. `--app-root PATH` selects a checkout with the
same inventoried checked Arrow-Avro source. `--online` explicitly permits Cargo
registry access; dependency compilation never runs during preparation/metadata.

Once a deliberate execution/link gate has enough disk and memory headroom:

```bash
python3 spikes/hudi-readonly-cohort/verify.py test /private/tmp/hudi-cohort-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
```

`lock` is a separate maintenance action. The harness explicitly pins the
55.1.0 common-runtime/doc/macros helpers because a fresh compatible semver
resolution otherwise selects 55.2.0. Metadata checks every active DF and Arrow
family, object_store, and absence of Lance/Arrow58/RocksDB/prost-build.
Per-command JSON records bind the source revision, patch/script/test hashes,
exit code, timing and full log hash. Source inventories are rechecked before
subsequent Cargo commands. Existing command records receive numbered filenames
rather than being replaced.

## Observations and failed gates

Raw preparation/results remain under
`/private/tmp/prisena-hudi-cohort-run-01/` and
`/private/tmp/prisena-hudi-cohort-run-02/` and
`/private/tmp/prisena-hudi-cohort-run-03/`; these are local diagnostics, not
shipped assets. The accompanying `PROBE_RESULTS.json` records the completed
scope and hashes. No native GUI or application Worker was exercised.

The initial offline lock generation passed. The initial metadata command
failed on uncached `quad-rand 0.2.3`; Cargo's direct TLS download then failed.
Direct curl fetched the official crate archive, whose SHA-256 matched the
standalone lock (`5a651516ddc9168ebd67b24afd085a718be02f8858fe406591b013d101ce2f40`),
allowing offline metadata to continue. Both failures are retained.

The first full graph correctly exposed transitive drift: `datafusion-common-runtime`,
`datafusion-doc` and `datafusion-macros` were 55.2.0 despite the main provider
being 55.1.0. The guard refused that graph. The standalone lock was repaired
and the final harness directly constrains those three helpers so regeneration
also stays on 55.1.0. This did not modify the application lock.

The final third preparation passes exact archive/inventory comparison,
`git apply --check`, patch application, locked/offline metadata, harness
rustfmt, `cargo check --tests`, and standalone-harness
`cargo clippy --all-targets --locked --offline -- -D warnings`. The final five
tests pass, with no failures/ignored tests, using fresh extraction from the
inventoried official ZIP on every run. The MOR snapshot and read-optimized
control share the same newly extracted table within their one test.

The final source is bound to patch
`36e14fd9ebb3d66be300fcb9492eab9b650a9bf1ef6a1150b2a52cf834c3fe9f`,
script `6af32337881c79a35184429b7efa3ef4d5dfe8398316874b570ceff7ed30952e`,
test `2aef9b7b7424a242e13cf842576a377d35ec90026332d4bca1f4fde572032e4f`
and standalone lock
`14c2413f7a391993bc831b8f545a26721ffdbb0b32ad48e546142f2d9a240828`.
The final check/Clippy/test log hashes and timings are in
[PROBE_RESULTS.json](PROBE_RESULTS.json); final test log SHA-256 is
`d883c9ef1ec0fcb471965a07fddb824625b659df2bc6a58c9892ade1f6ee7535`.

Its unfiltered Cargo resolve graph has 384 packages, every DF family at
55.1.0, Arrow/Parquet 59.3.0 and object_store 0.13.2. Lance, Arrow 58, RocksDB
and prost-build are absent from that selected graph. Unselected optional
records may remain in the lock. Metadata is not filtered by platform and its
package count is not a compiled-unit count. Actual compiler/test host is
Rust 1.98.1 / aarch64-apple-darwin.

Earlier four/five-test results retain their original patch/script/test hashes.
Those earlier runs used the upstream mutable extraction cache; they are
historical compatibility observations, superseded for final fixture provenance
by the fresh-extraction run. Their no-Lance `Storage.options` dead-code warning
is fixed by conditional field/initializer ownership in the final patch, without
a lint allowance. The macOS test linker still reports an `__eh_frame` size
warning. Tests execute successfully and strict harness Clippy passes, but this
is not warnings-denied native link/distribution acceptance or a whole-upstream
lint/feature suite.

The fifth test reads official `V6SimplekeygenNonhivestyle` MOR-Parquet twice
in snapshot mode and twice in explicit read-optimized mode. With `byteField=10`,
snapshot returns Alice=false/Carol=true while base-only returns
Alice=true/Carol=true, exactly the fixture's Spark-authored update. A base-only
shortcut cannot satisfy that result. The other tests cover V6 COW update/
filter/projection/repeated scans, V9 COW replacecommit exclusion, V6 MOR
rollback and no-feature Lance refusal. These are trusted fixture SQL proofs;
native/source-budget qualification remains separate.

## Feature and behavior matrix

| Candidate surface | Probe selection | Evidence required |
| --- | --- | --- |
| Core + provider, no defaults | Selected | Locked graph, compiler check and five fixture/control tests pass |
| Parquet physical reader | Selected for trusted fixtures | COW6 update/filter/projection/repeated scan and COW9 replacecommit rows pass |
| MOR Parquet log merge/rollback | Trusted fixture tests pass | Independent rollback oracle and update result demonstrably different from base-only |
| Lance feature enabled | Defaults preserved in source; unselected | Separate full-feature graph/compile/runtime gate; no build performed |
| RocksDB spill enabled | Defaults preserved in source; unselected | Separate native build and bounded spill/error semantics gate |
| Stock cloud backend features | Inherited from exact upstream dependency declarations | No remote source or transport acceptance follows from compilation |
| Checked Arrow-Avro | Exact copied source selected | Active path and hash evidence; existing source checks plus Hudi handoff tests |
| Public caller-owned storage | Absent from this H1 base; separate [H1b routing probe](caller-source/README.md) | H1b source/reader routing is fixture-tested; original P/W, frozen membership, checked decoding and native authority remain separate |
| Production metadata/rows | Disabled | Original C/P/W, bounded decoding, revision/Required, drain and native gates |

## Archived V1 reconciliation

The source identities of the ten historical inputs are retained in
[ARCHIVED_FEATURE_INPUTS.json](ARCHIVED_FEATURE_INPUTS.json). This matrix reads archive commit
`ba586c9175ae472aae8860a2ce224dc9df6dca9b`
(`archive/v1-formats-20260926`) as historical requirements evidence. Nothing is
restored from it. The archive's own native/release limits remain attached to
its source; none is transferred to this candidate.

| Archived capability or rule | Historical owner | Current route and required follow-up |
| --- | --- | --- |
| Exact selected completed Instant, two-Open drift check | `crates/prisena-hudi/README.md`, ADR-0086 | New captured Session and fresh Open Latest; bind actual properties, timeline, paths and negative observations |
| Table contract, requested/completion/action/state, schema/key/partition/precombine facts | `model.rs`, `quick_look.rs`, ADR-0086 | New bounded leaf facts and generic Inspection Document; retain source labels and coverage |
| Timeline occurrence, Instant metadata, partitions, File Groups/Slices, artifacts, log-block lists | `hudiInformationArchitecture.ts`, old plugin function declaration | New paged Document/Outline projections from retained admitted capture; no old action tree |
| Raw values, provider inventory and typed resource account | archived leaf and route vocabulary | Bounded source windows plus current SDK accounting/Required evidence; no synthetic native metrics |
| Active Parquet child structure, preview and page-introspect | old `plugin.json`, active-member subjects | Explicit current neutral checked Parquet seam if retained in scope; embedded log payloads remain Hudi blocks |
| V6 COW snapshot SQL | leaf admitted matrix | Trusted fixture probe first; original Task/provider/checked-read production qualification afterward |
| V6 MOR Avro update/delete/rollback | leaf admitted matrix; eight-fixture README | Fresh exact-source semantic matrix with independent expected rows and unsupported policy |
| V9 MOR log-only and compacted-block deduplication, reader2 | leaf admitted matrix | New exact fixtures/reader2/ordering/alias/error budget gates; no reader1 fallback assumption |
| V8/V9 layout2 COW basic Open | leaf admitted matrix | Bound OCF datum admission and official normalization; basic Open remains weaker than Query |
| V8 MOR query, packaged MDT/HFile, Lance/ORC, archive history, CDC, unproved schema/orderings | archived explicit exclusions | Keep typed refusal until individually implemented/qualified; do not relabel as restored support |
| Contained local store, revision inventory, mutation denial, no-follow member access | contained_store.rs; ADR-0086 | Current descriptor-held source/SDK/Worker confinement; historical listing race must not return |
| Remote mounted roots/Silo, generation/lease refresh | ADR-0086 historical remote evidence | Out of the new local-only goal; no remote composition is copied |
| Generator | old declaration has `generateFeature: null`; ADR-0147 retired it | Remains out of scope; no writer or generation capability |
| Source packaging and DF54/Arrow58 vendor | ADR-0085 and archived dependency tree | Superseded reference only; this probe preserves a new complete official archive and exact patch |

Still required before dependency adoption: archived feature classification
review, exact fixture/license/update-policy reconciliation and the dependency-
policy decision. H1 remains a compatibility probe. Before the user's full goal completes,
COW and admitted MOR Preview/SQL need current source controls, bounded physical
handoffs, original C/P/W and aliases/errors, complete Required/final fences,
actual producer drain, native Open/Document/Run tests, retained-Run lifecycle,
appearance/minimum-window checks and explicit product-scope documentation.
