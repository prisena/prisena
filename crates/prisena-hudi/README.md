# prisena-hudi (local admission module)

This crate is Prisena's Apache Hudi admission module. It is a root
workspace member composed by `prisena-core`; it remains independent from core,
Tauri, and frontend types. Local, deterministic contained-remote, and real v6
COW Silo gates pass; native/release acceptance remains open.

## Interface and binding

`HudiWorkbench` accepts one caller-owned `Arc<dyn ObjectStore>`, a contained
`file://` or `memory://` table URI, and a bounded `HudiOpenPolicy`.

1. `select_current()` asks the audited upstream Timeline for its latest
   completed Instant and returns an opaque, process-local selection token.
2. `open_selected(token)` consumes that token and performs the authoritative
   second Open. The bound Instant and properties, timeline, log, and complete
   path/revision-inventory fingerprints must still agree.
3. `HudiArena` owns the immutable evidence, opaque references, bounded pages,
   typed numeric resource account, active Parquet base-file member subjects,
   provider inventory, and optional exact DataFusion provider.

There is no filename-maximum fallback and no catalog/default-storage chain.
Every listed object must remain under the contained root. Every object must
have an ETag or version. Query uses the caller store through an exact inventory
guard that supplies conditional revisions, returns the frozen listing, denies
mutations, and rejects changed or unlisted positive reads.

Remote composition stays outside this crate: core converts only a committed
Mounted Root/AccessLease into the same caller-owned `ObjectStore` interface,
using a synthetic contained namespace and hashed revision metadata. Query and
Open Latest reacquire a fresh Generation and rebuild the provider; no remote
credential, endpoint, bucket, key, or Generation enters this arena.

Open does **not** copy Parquet base files or Hudi log payloads into Session
memory. It retains bounded properties and completed-Instant values and reads
only bounded Hudi log framing/header/footer ranges. The provider holds the
guarded caller store and reads data/log payloads only during Query. The native
resource vector independently measures retained allocation/string/raw-value
bytes, witnessed subjects, provider paths, and opaque handles; the decimal map
is only its derived wire projection.

## Admitted matrix

- V6 COW: exact completed Instant, structure, and DataFusion snapshot Query.
- V6 MOR: real Avro update, Avro delete, and rollback-command execution.
- V9 MOR: log-only File Slice and compacted-block deduplication through reader
  v2.
- V8 and V9 layout-2 COW: basic exact Open.
- V8 MOR: structure may Open, Query remains a typed terminal.

V9 fixtures that merely declare metadata partitions may use the upstream
contained-listing fallback. A packaged metadata table, HFile/Lance/ORC base
data, CDC or corrupted/partial/unknown log blocks, unknown log/table/layout
versions, packaged V2 LSM/archive history, unproved schema/delete ordering,
catalogs, writes, and remote stores remain fail-closed. The audited upstream
loader still marks V2 LSM history decoding TODO, so this module does not
invent archived occurrences from manifest/file names. Embedded Avro/Parquet
log payloads are Hudi blocks, never
standalone Prisena file subjects. Only active Parquet base members expose
`fileRef`, `artifactRef`, `relativePath`, `bytes`, and `format` for later core
composition.

## Fixtures and provenance

The eight compressed official fixtures, their SHA-256 identities, source
revision, and materialization command are owned by
[`test-data/hudi/README.md`](../../test-data/hudi/README.md).

## Verification

From the repository root:

```text
cargo test -p prisena-hudi --locked --offline
cargo fmt --all -- --check
cargo clippy -p prisena-hudi --all-targets --locked --offline -- -D warnings
cargo tree -p prisena-hudi --locked --offline --depth 1
```

The root manifest pins DataFusion 54.1.0, Arrow 58.4.0, and object_store 0.13.2
and supplies only the audited `third_party/hudi-rs` pair with
`default-features = false`. The root `Cargo.lock` is authoritative.
