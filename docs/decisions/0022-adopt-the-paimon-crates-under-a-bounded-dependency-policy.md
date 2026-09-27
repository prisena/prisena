# ADR-0022: Adopt the Paimon crates under a bounded dependency policy

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the Paimon integration, `prisena-paimon` and the pinned `paimon`/`paimon-datafusion` revision left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted; amended 2026-08-17 for the remote Paimon injection pin
- **Date:** 2026-08-06
- **Relates to:** ADR-0003 (published DataFusion release), ADR-0021 (Paimon
  table directory as one Inspection Target)
- **Supersedes:** nothing
- **Scope:** Which crates the Paimon slice depends on, at which versions, under
  which feature set, MSRV, and security conditions. The seam, the structure
  evidence source, the session lifecycle, and query semantics are decided
  separately.

## Context

The Paimon slice can either adopt the published Apache paimon-rust crates or
hand-roll snapshot and manifest reading, primary-key merge, deletion-vector
application, and a DataFusion table provider.

Research recorded on the map's research tickets established the adoption facts.
`paimon` 0.3.0 and `paimon-datafusion` 0.3.0 are Apache-2.0, require
`datafusion ^54` and `arrow`/`parquet ^58`, and therefore co-resolve with
Prisena's pinned DataFusion 54.1.0 and arrow/parquet 58.4.0 with a single arrow
family in the tree. Their workspace MSRV is 1.91.0. A bare table directory can
be bound without the filesystem catalog, whose `warehouse/<db>.db/<table>`
layout Prisena cannot satisfy, by composing the public `FileIO::from_path`,
`SchemaManager::latest`, and `Table::new`. Primary-key merge-on-read and
deletion vectors are implemented in the read path, with typed fail-closed errors
for unsupported option combinations.

A source review at tag `v0.3.0` then examined the surfaces that matter for an
offline application whose core action is opening a directory chosen by the user
and possibly obtained from an untrusted party.

## Decision

1. **Adopt** `paimon` and `paimon-datafusion` together. The local-only slice
   originally used the published `0.3` crates. Remote Paimon now pins both to
   community revision `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`, which is
   versioned `0.4.0` and contains the public caller-owned
   `FileIOBuilder::with_fs_operator` and catalog-free
   `Table::from_resolved_schema` interfaces. The revision is immutable and
   must return to a published release when those interfaces ship there.
2. **DataFusion stays at 54.1.0.** ADR-0003 is unchanged and no engine upgrade
   is required for this slice.
3. **MSRV rises from 1.88 to 1.91** when the dependency lands. The edition stays
   2024.
4. **Keep the crates' default features.** Trimming to `storage-fs` is
   unattainable while `paimon-datafusion` is in the graph, because its own
   `paimon` dependency uses default features and Cargo unifies them, and cloud
   storage backends are wanted in a later milestone. The consequence is recorded
   honestly. Prisena enables no Paimon `storage-s3` feature and constructs no
   built-in Paimon cloud backend; remote bytes enter only through the caller-
   owned Operator implemented by `prisena-core::remote_access`.
5. **Network surface: accepted as linked but dormant.** `reqwest` is an
   unconditional dependency that no feature combination removes; removing it
   would require a fork. On a local filesystem path it is unreachable: the HTTP
   client is constructed only by the REST API, which is constructed only by the
   REST catalog and REST token file IO; `Table::new` receives `rest_env: None`;
   the filesystem catalog, schema manager, snapshot manager, scan, read, and
   manifest paths contain no network references; and the crate performs no
   telemetry, version check, or other network call at initialization.
   Prisena therefore constrains itself to construct no REST catalog, no REST
   environment, and no Paimon-owned cloud `FileIO`. The one remote FileIO wraps
   Prisena's already-contained, revision-guarding, read-only Operator. Note that Tauri capabilities and
   the CSP govern the WebView and do not constrain Rust-side sockets, so this is
   a code-discipline constraint verified by review, not a sandbox guarantee.
6. **Dynamic library loading: accepted.** `libloading` is unconditional and not
   gateable, but the loaded path comes from the `LUMINA_LIB_PATH` environment
   variable or a compile-time constant filename and never from table metadata,
   and the single load site is reachable only through the vector-search builders,
   which are disjoint from the scan path and from `PaimonTableProvider`.
   Prisena therefore constrains itself to call no vector-search, hybrid-search,
   full-text, or index-build builder, and to register no user-defined table
   functions through the crate's SQL context.
7. **Adoption is conditional on containment.** The crate follows
   manifest-supplied file paths without confinement: an absolute
   `_EXTERNAL_PATH` is opened verbatim, `..` segments are never rejected, the
   local operator is rooted at the filesystem root, and manifest Avro decoding
   is unbounded in both decompressed size and preallocated entry count.
   Local containment is enforced by the validated Open walk. Remote containment
   additionally roots the injected Operator at one table prefix, freezes every
   positive Object Revision and negative absence observation, and rejects
   unknown paths and every mutation method. Release acceptance still requires
   the recorded native/adversarial/artifact gates; implementation alone does
   not make the product production-ready.
8. **File an upstream issue** with apache/paimon-rust for the unconfined
   manifest paths and unbounded manifest decoding. This affects every embedder,
   not only Prisena. No issue has been filed under this record.

## Consequences

- `AGENTS.md` records the Paimon crate policy and the conditional MSRV.
- The dependency graph grows substantially: opendal and its service backends,
  `apache-avro`, `orc-rust`, `roaring`, the Mosaic and vector-index cores, and
  the crypto crates that exist only for cloud request signing. A wider
  supply-chain surface is the principal cost of this decision, and it is
  accepted deliberately rather than incidentally.
- `orc-rust` arrives as a hard dependency, so reading ORC-backed data files
  becomes technically available. Limiting the first slice to Parquet-backed
  tables is therefore a product cut, not a technical limit.
- The parquet 59 removal of the raw page-header API remains a known future
  blocker for the existing private page scanner. It arrives with DataFusion 55,
  not with this adoption, and the research note records the two rework paths and
  their evidence-fidelity trade-off.
- `SECURITY.md` is not amended by this record, because no shipped code carries
  these risks yet. The specification ticket carries the network, dynamic-loading,
  and containment entries into `SECURITY.md` when implementation lands.
- Hand-rolling remains available if the containment gate proves impossible, but
  it would reopen the correctness risk described below.

## Alternatives considered

### Hand-roll snapshot, manifest, merge, and provider

Rejected. It removes the supply-chain cost and gives complete control of path
handling, but it requires reimplementing Avro manifest decoding, LSM sort-merge
with sequence and value-kind semantics, deletion-vector application, and
schema-evolution mapping. The characteristic failure of a partial
reimplementation is silently returning unmerged or undeleted rows, which is
precisely the outcome the product's evidence rules forbid.

### Trim to the minimal `storage-fs` feature set

Rejected as unattainable. Cargo feature unification restores the default set
through `paimon-datafusion`, and cloud storage is wanted later. Were it
attainable it would still not remove `reqwest`, which the crate's REST modules
depend on unconditionally.

### Defer adoption until an upstream confinement fix

Rejected. The gate can be built at open time over the pinned snapshot's own
manifests, which makes containment ours to enforce rather than upstream's to
schedule. Blocking the route on another project's release cadence buys no
additional safety.
