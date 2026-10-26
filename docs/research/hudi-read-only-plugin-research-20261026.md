# Hudi read-only plugin: source and integration research

Observed 2026-10-26. This is planning evidence, not dependency adoption,
application support, a compile result, or native acceptance. It informs the
[Hudi plugin plan](../HUDI_PLUGIN_PLAN.md). Current repository authority remains
the [plugin contract](../PLUGINS.md), [build policy](../BUILD.md), and source
admission rules in the [table plan](../TABLE_FORMAT_PLUGIN_PLAN.md).

## Recommendation

Implement a new local, read-only development plugin through the current generic
path. Start with truthful bounded properties/timeline inspection, then admit
Parquet Copy-on-Write (COW) snapshot Preview/SQL; deliver Merge-on-Read (MOR)
snapshot semantics as a distinct required stage. Keep the current engine pins.
Use an inventoried official Hudi Rust snapshot with a reviewed, exact patch for
the selected cohort, held source authority and resource controls. A dependency
PR must qualify that source before native row activation.

This recommendation is an engineering inference from the compatibility and
source findings below. There is no released drop-in provider on Prisena's
current cohort, and merely registering the stock provider would not meet the
repository's source, revision or memory contracts.

## Exact source findings

The GitHub connector resolved official `apache/hudi-rs` main to
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`, committed 2026-10-24. Latest release
is `0.5.0`, published 2026-09-10, tag `release-0.5.0`, commit
`c6c4bac4e3b63d9cec8211513ae9689c84887479`. The moving raw-main web cache still
showed the old DF54 manifest during this investigation; the exact revision
files and live repository API were used to resolve that disagreement.
[Main commit](https://github.com/apache/hudi-rs/commit/cc5365b59a4fc84051718fbb40abe2dd444ce0ba),
[official release](https://github.com/apache/hudi-rs/releases/tag/release-0.5.0),
[release tag identity](https://api.github.com/repos/apache/hudi-rs/git/ref/tags/release-0.5.0).

| Source | Declared DataFusion | Declared Arrow/Parquet | Consequence |
| --- | --- | --- | --- |
| Prisena root and lock | 55.1.0 | 59.3.0 | Preserve existing policy and exact lock |
| Hudi 0.5.0 | 54.1 | 58 | Provider types are from the wrong major cohort |
| Current exact Hudi main | 55.2 | 59.2.0 | Arrow requirements can admit 59.3; DF requirement cannot admit 55.1 |
| Historical spike base `c3e4009` | 55 | 59.2.0 | Manifest can admit 55.1, but this old PR state is not current upstream |

These are manifest requirements, not a proved unified build graph. Hudi main
also declares `object_store` 0.13.2 and Rust 1.94.1. The DF55 port in
[upstream PR #698](https://github.com/apache/hudi-rs/pull/698) merged on
2026-10-24 as `017f0bb278ab882898dd78cd0b25a0a9db1c979e`; its final head is
`b4d440653ea1a4ddd02cad0479d8c6299d32e398`, different from the August spike
head. Do not import that spike's DF54 backport as a present compatibility fix.
[Release manifest](https://github.com/apache/hudi-rs/blob/c6c4bac4e3b63d9cec8211513ae9689c84887479/Cargo.toml),
[current manifest](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/Cargo.toml),
[historical manifest](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/Cargo.toml).

The dependency stage should compare a minimal 55.2-to-55.1 compatibility patch
against a released-0.5.0 forward port and select one exact official base. It
must prove all DataFusion family versions, Arrow/Parquet, feature unification,
and the existing checked Arrow-Avro patch together. Do not silently update the
global DataFusion pin or accept two incompatible provider type graphs.

## Native build and feature costs

Current Hudi core directly depends on Lance 11.0.0. Lance is not optional in
that manifest; its build needs `protoc`. It also introduces Arrow 58 aliases
beside the main Arrow 59 API, joined through an FFI conversion. Thus
`default-features = false` does not remove Lance or its old Arrow graph. The
selected source needs an explicit feature policy, including whether to make
the unused Lance path optional for the Parquet-only initial profile.
[Core manifest](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/Cargo.toml).

Default `spill-rocksdb` enables a native RocksDB build; disabling it removes
that spill tier and a merge that needs it fails instead. The current README
also documents a macOS arm64 debug-link workaround when both Arrow majors and
Lance are linked. These are real dependency/build choices even for a read-only
table consumer. The Rust core/provider route does not require selecting the
separate Python, C++ or JVM binding crates; no Spark/JVM service is needed for
that application route. Spark can remain an independent fixture oracle.
[README and compatibility table](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/README.md),
[provider manifest](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/datafusion/Cargo.toml),
[umbrella manifest](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/hudi/Cargo.toml).

Preserve the complete official inventory, original manifests, licenses and
notices, immutable archive identity, exact patch and a locked independent
harness, matching the repository's existing source-adoption pattern. Hudi's
root has both ASF LICENSE and NOTICE; carry them into attribution. The old
spike's packaging findings are historical and must be rerun for a new source.
[Official LICENSE](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/LICENSE),
[Official NOTICE](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/NOTICE),
[historical packaging evidence](../../spikes/hudi-df54-route/PACKAGING.md).

## Table and timeline semantics

COW updates/deletes rewrite base files; snapshot reads select committed file
slices. MOR stores changes in log files and snapshot reads must merge them.
Read-optimized MOR intentionally reads base files and can omit newer committed
changes. Therefore a Parquet directory glob, or a base-only MOR scan presented
as snapshot, is not Hudi table reading.
[Official table/query types](https://hudi.apache.org/docs/1.0.2/table_types/).

Timeline state includes requested, inflight and completed instants. Commit,
deltacommit and replacecommit change row visibility differently; completed
compaction appears as commit and completed clustering as replacecommit.
Replacement/rollback and completion ordering belong in snapshot selection,
not filename sorting alone. Inspection should retain exact source identity
and distinguish raw metadata from normalized declarations.
[Official timeline](https://hudi.apache.org/docs/1.0.2/timeline/).

Current Hudi Rust validation accepts only table versions 6, 8 and 9, with
layout 1 for version 6 and layout 2 for 8/9; it refuses dropped partition
columns. These are upstream ceilings, not automatically the initial plugin's
admitted set. Freeze supported versions/layouts/types/mergers explicitly and
test negative cases before enabling capabilities.
[Exact validation](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/table/validation.rs).

Layout 1 active instants live under `.hoodie`; layout 2 uses configurable
`.hoodie/{hoodie.timeline.path}` (default `timeline`). Completed layout-2
filenames include requested and completion timestamps. Active commit metadata
uses JSON in layout 1 and Avro in layout 2; a JSON-only parser cannot claim
general version-8/9 inspection.
[Loader](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/loader.rs),
[selector](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/selector.rs).

Archived timeline payloads are not implemented by that loader: V1 enumerates
names rather than records inside real Avro archive logs; V2 returns empty.
The table API has an explicit incremental-window refusal for starts before the
active boundary. Do not advertise history/time-travel/incremental completeness
based on an empty archive result. For the first snapshot profile, prove its
specific active-timeline/file-slice closure; archived-history-dependent cases
must refuse until separately implemented and qualified.
[Archive loader](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/loader.rs#L278),
[table boundary check](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/table/mod.rs#L949).

Hudi's optional metadata table is itself MOR. The exact HFile decompressor
implements only None/GZIP; LZO, Snappy, LZ4, BZIP2 and ZSTD return unsupported
errors despite having codec enum values. There is no basis to claim those
codecs work. A first COW implementation can intentionally omit MDT acceleration
only if bounded filesystem listing still proves the complete selected input;
fallback cannot swallow corruption, resource or source-change failures.
[Technical specification](https://hudi.apache.org/learn/tech-specs/),
[HFile codec source](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/hfile/compression.rs).

## Source authority and resource gaps

The stock builder resolves cloud/HOODIE environment variables, reads table
properties and tries global `hudi-defaults.conf` (default `/etc/hudi/conf`).
It constructs separate timeline and filesystem-view storage from options.
This is incompatible with treating the user's held local table root as the
only authority. Add an explicit already-admitted construction path with no
environment/global-config lookup, no credential fallback and one controlled
source passed through every child reader.
[Builder and option resolver](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/table/builder.rs).

`Storage::new` constructs a store through `parse_url_opts`. Its injected-store
constructor is test-only and crate-private. A public caller-owned-store seam
does not exist on this source. The old spike proves a design possibility,
not upstream adoption or complete source containment; reimplement and test
propagation for properties, timeline, partitions, data/log files and MDT.
[Storage constructors](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/storage/mod.rs#L220),
[historical isolated route](../../spikes/hudi-df54-route/README.md).

The stock provider constructs from URI/options, caches construction-time
schema/statistics, registers table storage at each `scan`, resolves file
slices, and chooses a Parquet source or Hudi execution path. It is not an
adapter over Prisena's frozen captured Session. Both branches need explicit
held-member/checked-reader admission; disabling one branch in a test does not
qualify the other. Retain the exact executed plan for Run evidence.
[Provider source](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/datafusion/src/lib.rs).

Whole `get_file_data` collection and `AvroReader::new` are visible on the
commit-metadata path. Source length caps and streaming batch size alone do not
prepay schema expansion, decompression, records, collections, retained values
or errors. Layout-2 metadata requires complete bounded OCF/datum admission
before official normalization, using a reviewed neutral seam if the existing
OCF leaf is reused. Do not couple the Hudi plugin to the declared Avro plugin.
[Commit decoder](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/metadata/commit.rs#L133),
[shared OCF contract](../../crates/prisena-ocf/README.md).

Original Open C and Query P/W must cover source constructor/planner/reader/
normalizer controls, buffers, schemas, retained aliases and owning errors
before allocation, through last Drop. Source cancellation, actual producer
drain, source quiescence, final Required fence and actual account-zero are
separate gates. An upstream memory knob, an ObjectStore wrapper, SQL LIMIT,
or dropping a stream proves none of them. This is a repository integration
requirement, not a claim about Hudi's public API guarantees.
[Query funding contract](../PLUGINS.md#query-is-a-runtime-service),
[table admission requirements](../TABLE_FORMAT_PLUGIN_PLAN.md#production-parser-admission-after-p1).

## MOR stage and acceptance cases

Upstream reader v2 normally streams merged chunks; v1 can fall back to a
whole merged batch. Custom merge modes require the correct merger and may
refuse. The current public API also refuses incremental streaming. The plugin
must pin its admitted reader/profile and reject an unqualified fallback;
supporting one bounded MOR fixture does not establish all payload classes,
ordering policies or schema evolution.
[Reader dispatch/fallback](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader.rs#L479),
[read API guarantees](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/docs/reader-spec.md).

Use independent expected rows for COW insert/update/delete, replacecommit,
pending writes and compaction. For MOR, require real Avro and Parquet update
blocks, deletes, rollback commands, log-only groups, log-compaction duplicate
suppression, ordering and supported schema changes. Include columns used only
by filters, projection, partition pruning, COUNT, empty/zero-row tables and
repeated scans. Compare snapshot and read-optimized results where they differ,
so a base-only shortcut cannot pass.

Across both modes, add malformed/truncated metadata and payload, path escape,
symlink/special-file, source mutation and new-Open recovery, finite budget,
cancellation/drain and alias-lifetime tests. Then run source/cohort/locked
harnesses, the affected full application gates, and native Open/Document/
Preview/SQL with real Results/Plan/Profile, retained Runs after File close,
all appearance modes and minimum-window checks. Existing spike tests are
historical fixture evidence only; no Hudi native result was run in this
research task.

## Blocking decisions for the dependency PR

1. Select and inventory one exact official base and its 55.1 compatibility
   patch; prove the application lock without changing the global engine pin.
2. Decide whether unused Lance/cloud dependencies become explicitly optional;
   review mandatory build tools, second Arrow graph and attribution.
3. Define the finite COW version/layout/schema/metadata profile, its complete
   snapshot source closure and exact unsupported refusals.
4. Qualify original C/P/W, controlled metadata and physical reader injection,
   every fallback/error and actual source drain before Rows is activated.
5. Deliver the separately bounded MOR semantics and native matrix before
   declaring the user's local read-only Hudi goal complete.
