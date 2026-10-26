# H1b caller-source and reader-hook probe

This isolated source-routing probe supplements [H1](../README.md). It enables
no application dependency, Hudi capability or native rows. The actual execution
`Arc<TaskContext>` identity is tested only on a trusted COW fixture. General
factory snapshot/incremental behavior and MOR time normalization remain
unqualified. Stock test readers establish routing, not checked decoding,
frozen membership, source admission or original planning/working payment.

## Exact source and harness

The complete official `apache/hudi-rs`
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba` archive and H1 compatibility patch
are the starting point. The existing H1 verifier, patch, lock, tests and results
retain their original bytes and default route.

| Artifact | SHA-256 |
| --- | --- |
| [Supplemental patch](hudi-cc5365b5-caller-source-reader-seams.patch), applied after H1 | `b76d29bc4d11c74b21fe6219f3bb4d7df03a8631a39399f2815b5fb1c0346d3a` |
| [Combined patch](hudi-cc5365b5-cohort-and-reader-seams.patch), applied directly to the official original | `149dd179166b74e197d3a5a12360243f9861207aed6f818700d4c54d62650f2d` |
| [Original preparation source binding](source-binding.json) | `1c9f1e0088aa65e56914e26c7882d2828052424d4596da8ffb9aba1cbe9493cd` |
| [Standalone lock](Cargo.lock) | `8dfc20ebe8fb55276184fa663b24b6261ea810dd666f55a4bf22521b2ca5d639` |
| [Eight routing regressions](harness/tests/controlled_source.rs) | `7d983ddd7f9f6fa8294795397644ca37851f3dcaa7805bac3cfeb98d1e93b55d` |

The binding retains all 539 file hashes and 686 file/directory modes from the
independently reviewed preparation packet. Its historical absolute paths are
provenance labels; reproduction does not read those paths. The supplemental
patch changes twelve Rust files, preserving every source path/mode, manifest,
LICENSE and NOTICE. No complete upstream source or build target is stored here.
The combined and sequential patches must produce identical full inventories.

The captured harness manifest adds only `async-trait`, `futures` and
`serde_json` as direct edges to packages already resolved by H1. The verifier
compares every other lock package record exactly, including dependency edges,
versions, sources and checksums. It copies H1's unchanged `cohort.rs` during
preparation. Root application manifest, lock, engine pins and sources are read
only. The selected graph remains DF55.1.0, Arrow/Parquet59.3.0 and
object_store0.13.2, without selected Lance, Arrow58, RocksDB or prost-build.

## Source changes and observed routing

- Public `Storage::new_with_object_store` and `TableBuilder::from_storage`
  preserve the supplied store through properties, timeline, filesystem view,
  file-group readers and metadata-table children. This explicit route skips
  environment/default-file/storage-option resolution. Absolute-path reads and
  storage-option replacement refuse. The caller remains responsible for a
  frozen held-member recipe, containment, revision checks and mutation denial.
- `BaseFileReaderFactory` dispatches both file-group reader versions, schema
  fallback and HFile reads. Factory refusal propagates. Stock footer pruning
  and size estimation are skipped when a custom reader is selected. The tests
  deliberately delegate successful reads to stock readers.
- `HudiDataSource::from_table` preserves the selected table. Caller-source and
  hook routes avoid the independent COW `ParquetSource` and runtime store
  registration. A prepared reader can rebind its base-reader factory while
  retaining its source, schema and completion gates.
- `ExecutionReaderFactory` receives the actual execution Task. The COW test
  asserts `Arc::ptr_eq` against the Task passed to physical collection. It
  creates no extra runtime and proves no P/W, alias ownership or drain.

The eight tests cover fake-URI in-memory COW propagation and exact Task
identity; v1/v2 MOR real Parquet update-log source routing; refusing COW reader;
storage-option rejection and explicit wrapper write denial; synthetic metadata
child construction; missing-commit-schema refusal before base I/O; and actual
metadata-table files-partition HFile reads plus refusal propagation. The two
real metadata tests freshly extract the official
`crates/test/data/quickstart_trips_table/mor/avro/v8_trips_8i3u1d.zip`.
The five unchanged H1 tests remain separate semantic compatibility controls.

The source has additional generalized entry points whose full semantics these
tests do not qualify. In particular, only the COW case installs the execution
factory; MOR tests do not establish its snapshot/incremental time normalization.
No general public-source, reader-version or table-version support claim follows.

## Reproduce from this checkout

Use a new temporary directory. Every Cargo invocation rechecks the complete
original, H1 and H1b source inventories, checked Arrow-Avro inventory, exact
harness inputs and unchanged root manifest/lock before running.

```bash
python3 spikes/hudi-readonly-cohort/caller-source/verify.py prepare \
  /private/tmp/hudi-h1b-fresh --archive /private/tmp/prisena-hudi-upstream-cc5365.tar.gz
python3 spikes/hudi-readonly-cohort/caller-source/verify.py source /private/tmp/hudi-h1b-fresh
python3 spikes/hudi-readonly-cohort/caller-source/verify.py metadata /private/tmp/hudi-h1b-fresh
python3 spikes/hudi-readonly-cohort/caller-source/verify.py fmt /private/tmp/hudi-h1b-fresh
python3 spikes/hudi-readonly-cohort/caller-source/verify.py check /private/tmp/hudi-h1b-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
python3 spikes/hudi-readonly-cohort/caller-source/verify.py test /private/tmp/hudi-h1b-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
python3 spikes/hudi-readonly-cohort/caller-source/verify.py clippy /private/tmp/hudi-h1b-fresh \
  --target-dir /private/tmp/prisena-hudi-cohort-target
```

Omit `--archive` to fetch the exact official archive, still checksum-verified.
`--app-root PATH` selects the checkout containing the inventoried checked
Arrow-Avro source. Preparation applies both patches afresh, verifies direct
combined-patch equivalence and retains untouched `original/` and `h1-upstream/`
trees. It performs no compilation. Cargo is locked and offline by default;
`--online` is an explicit registry opt-in. All commands use Rust1.98.1, two
jobs, DEV/TEST debug0 and incremental0. Check available disk before compiling;
serialize builds sharing a target directory. Records have numbered names and
bind exact input/script/test/lock hashes, command, environment, exit, timing
and log hash. Metadata is unfiltered, not a compiled-unit count.

## Integrated verification and retained history

[PROBE_RESULTS.json](PROBE_RESULTS.json) binds the fresh integrated preparation
and actual source/format/check/test/strict gates, with raw command log hashes. Three
negative guard checks reject changed source bytes, source modes and the
harness lock; source validation passes after restoring each input.
The integrated output is `/private/tmp/prisena-hudi-caller-source-integrated-01`;
its metadata JSON log remains there rather than being copied into this repo.
Command records are retained under [results/](results/); raw logs stay in the
temporary output.
All eight caller-source and five original fixture/control tests pass with no
ignored tests. Harness all-target strict Clippy passes. This covers the
selected default-off Hudi feature cohort and harness targets; upstream core
unit tests, all features, bindings and application/native acceptance are not
claimed. The macOS test linker emits the known large `__eh_frame` warning;
these are not warnings-denied native link/distribution results.

[history/](history/) preserves earlier preparation command and RED records,
including raw log hashes and their original temporary paths in
[PROBE_RESULTS.json](PROBE_RESULTS.json). Raw logs remain in the original
preparation packet, which reproduction never edits.
The unchanged real-MDT regression first demonstrated local backend reopening
in `mdt-partition-red-before-fix.log`; the next run reached the supplied store
but exposed inherited parent schema/merge configuration. Both source fixes
are present in the immutable final supplemental patch. Earlier five/six/eight
test runs retain their historical scopes and do not replace integrated gates.
These diagnostic records are retained evidence, not a standalone
reconstruction of every intermediate source tree.

## Remaining qualification

Original planning P is still required before stock properties/timeline/JSON/
OCF/schema/provider/file-slice/error/closure construction. A typed process-only
reconciled seed is a possible next seam, not implemented here. Its constructor
would require already-admitted declarations and frozen selected membership,
with original source and P ownership; missing declarations must not reload raw
metadata.

COW working W needs the checked Parquet helper over original Query source
reads and actual Task ownership, including footer/schema normalization, every
Arrow alias and owning error through last Drop. MOR additionally needs paid
log framing, decoding, writer schemas, merge/delete/ordering normalization,
record keys, v1/v2 buffers and output aliases; a base-reader factory alone
cannot cover them. Full factory temporal semantics need independent tests.

The current Session/Job/runtime binding, Required final fences, actual producer
stop/join and source drain, quiescence, last-Drop and Job account-zero remain
unimplemented. Independent semantic negatives, source/feature/allocator gates
and real confined/native Open/Document/Preview/Query/Run lifecycle acceptance
remain required by [the Hudi plan](../../../docs/HUDI_PLUGIN_PLAN.md).
