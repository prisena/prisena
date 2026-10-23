# Inventoried official Iceberg checked-normalization source

This is a complete source snapshot of official `apache/iceberg-rust` at
`5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` (`iceberg` 0.10.1), paired with
[the inventoried official provider](../datafusion-iceberg/README.prisena.md)
0.12.0 at `b641e5ebe9e92967499ae7e440ba10d7797712df`.

**Independent source verification, 2026-10-24.** The locked/offline `checks/`
library suite passes all 22 unit tests (zero ignored), and all-target Clippy
passes with `-D warnings` on Rust 1.98.1. Actual host-filtered Cargo metadata and
compiler-artifact events select these inventoried core/property-macro/provider
paths and the 46 exact application engine packages. This is selected only by
the independent `checks/` workspace. The application's manifest, lock, Rust
floor, Worker selection, capabilities and default Parquet product are unchanged.

The upstream workspace is retained in full: the core inherits its workspace
manifest and depends on the sibling property macro. Every original manifest,
license, fixture and inward license symlink is preserved. The exact Git archive
contains 456 non-directory entries / 7,405,367 bytes. `source-origin.json`
records its revision and raw `git archive --format=tar` SHA-256
`ab092d9cfb607508a0cab373c9f105de8887338259045f72711e5205a553f080`.
The archive is a Git revision archive, not a published crate release or a
reconstructed tarball. Keep the original supplied archive for verification.

## Narrow checked-record seam

`iceberg::spec::checked_records` accepts already checked complete
`apache_avro::types::Value` records and their exact frozen writer schema.
The input profile `PrimitiveValuesV1` supports primitive values, arrays,
records and either ordering of a two-branch nullable single-value union, at
schema/value depth at most 64. It explicitly refuses recognized logical value variants (including
decimal and UUID), Fixed, Enum, Avro Map, schema references, general unions and V3.
These are unsupported representations, not a declaration that valid Iceberg
files using them are corrupt. Plain Bytes retain their original width/bytes.
An Iceberg metrics `array` with `logicalType: "map"` remains an Array in the
Apache schema and is allowed by this profile; it is not Avro Map. Its ordered
key/value records preserve duplicates for the raw metric checks. The profile
does not claim to reject every arbitrary logical attribute.
Every input record must have exactly its writer fields in writer order,
including explicit union discriminants and null fields; Apache Value::validate
alone permits omissions/naked union branches and is insufficient for this
profile. Missing fields in the writer schema remain missing for official DTO
defaults, which differs from dropping a field from a complete writer record.
The API contains no decoder, codec, raw-byte reparse or FileIO.

This source does **not** implement Complete OCF/Arrow → Value bridging. A future
bridge must retain the exact admitted writer schema, physical field absence,
null branch/order and primitive/raw byte representation, with original prior
owners. It must refuse an unprovable representation and must not add another
binary scanner or canonicalize decimal bytes. An Arrow logical schema alone
cannot prove these facts. Current tests obtain Values from the exact Apache
reader over trusted test fixtures; that is a differential oracle, not admission
of that reader for untrusted native input.

Manifest List V1 invokes Apache 0.22's existing `Value::resolve` with the exact
canonical upstream reader schema when the writer schema differs, matching the
old raw reader's conditional resolution. The upstream private list DTO and
`try_into` remain the conversion authority. V2 keeps its upstream aliases,
required fields and defaults. Manifest entries use the existing private
`Resolved` wrapper, DTOs, partition projection by name and `try_into` methods.
The original nullable-v1-snapshot limitation is retained. There is one shared
parent-inheritance/lineage implementation used by the legacy and checked
routes; each call carries its actual parent Manifest occurrence. The checked
v1/v2 route explicitly refuses V3 row-lineage values.

Raw duplicate metric IDs, negative/noninteger counts and malformed bounds
refuse before the official HashMap conversion can overwrite/drop them. Known
bounds use the existing official typed Datum conversion. Unknown schema IDs
remain legal evolution: their raw byte shape is validated and the upstream
converter may ignore them. Do not reinterpret this as blanket corrupt-file
rejection for evolved IDs.

## Actual scan/provider injection

`TableScanBuilder::with_metadata_reader` installs a scan-local
`ScanMetadataReader` in the actual PlanContext and each ManifestFileContext.
Both Manifest List and Manifest reads select the injected branch before the
Table's raw cache/FileIO branch. Missing/unknown injected members have no
fallback. Repeat scans do not populate or borrow the Table's raw metadata
cache through this path. Existing default constructors retain the raw route.

The paired static provider exposes `with_metadata_reader_factory`.
`IcebergDataSource::open` calls that factory on the **actual** executing
`Arc<TaskContext>` on each physical open, before scan metadata work, then
passes the resulting reader to this real core scan. A native implementation
must validate its current Query/runtime/pool/frozen options and finite member
closure there. Factory refusal does not fall back. Checked-route Iceberg errors
become DataFusion `External` errors retaining the original typed/owning cause;
the default route retains its original public error encoding. Data/delete
physical reads are unchanged; this patch does not admit their decoder.

The core still has asynchronous planning tasks and channels. This source seam
alone does not register or join them, prove cancellation, or establish a final
revision fence. Runtime lifetime and source activity/value lifetime/account-zero
are separate native gates.

## Allocation and lifetime boundary

There is no new SDK or accounting dependency in either upstream source.
Before using the seam on untrusted input, a caller must prepay on its original
P all overlapping raw/schema/value storage, Apache resolver maps/defaults,
private DTO/RawLiteral/projection storage, typed bounds/metrics, output Vec/Arc
controls, caches, all reallocation overlaps and dynamic errors. W/data reads
need their own actual execution ownership. These constructors are not admitted
by a row limit, EOF token, snapshot Arc or post-construction size measurement.

Returned bare Manifest/ManifestList, nested entry Arcs, Datum/Arrow/Bytes clones
and errors do **not** automatically carry a lease. Hold the original covering
owners until every derived object/error's actual last Drop, with causes and
containers dropped before their permits. Never detach a cause from an owning
failure. Do not retain a strong Query/runtime/cache cycle. These outstanding
obligations block native integration; the patch grants no Iceberg plugin,
metadata/source authority, Preview, Query rows or product promotion.

## Independent checks and exact source verification

`checked-records.patch` is the exact delta against the original archive;
`source-inventory.json` lists every original and added source entry, original
and current hashes, kinds, modes and extents. `verify-source.py` checks both
whole snapshots, their original archive identities, exact added/changed sets,
unchanged Git executable/symlink modes, inventories and patches. Git modes
are checked independently of checkout umask/group-write permission bits. It is read-only and does not
fetch, extract, build or modify Cargo caches.

```sh
python3 third_party/iceberg-rust/verify-source.py \
  --core-archive /tmp/prisena-iceberg-rust-5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3.tar \
  --provider-archive /tmp/prisena-datafusion-iceberg-b641e5ebe9e92967499ae7e440ba10d7797712df.tar
python3 third_party/iceberg-rust/checks/verify-cohort.py
```

The original archives can be reproduced read-only from existing exact official
Git objects with `git -C <official-checkout> archive --format=tar <revision>`.
Do not modify the checkout, delete upstream source or use a replacement archive
whose hash differs. No network is required if the exact objects are cached.

The independent harness lock preserves the complete P1 resolved graph and
46 application engine packages. Only core/property-macro/provider source
identities become these local inventoried paths; Apache Avro 0.22.0 is an
explicit direct **test oracle** dependency already present in P1. No package
version/checksum or existing dependency edge changes. `verify-cohort.py` checks
the full graph against P1 plus those explicit differences and the application
engine cohort. Upstream source manifests/locks remain original, with no
root patch. The independent source floor remains Rust 1.95; the app's 1.94
floor does not change. Root adoption requires its own dependency-policy decision.

Verified independent commands, run from the repository root with its pinned
1.98.1 toolchain (do not enter the preserved upstream nightly workspace):

```sh
env -u CARGO_TARGET_DIR cargo +1.98.1 test --manifest-path third_party/iceberg-rust/checks/Cargo.toml --lib --locked --offline -j 1
env -u CARGO_TARGET_DIR cargo +1.98.1 clippy --manifest-path third_party/iceberg-rust/checks/Cargo.toml --all-targets --locked --offline -j 1 -- -D warnings
env -u CARGO_TARGET_DIR cargo +1.98.1 metadata --manifest-path third_party/iceberg-rust/checks/Cargo.toml --locked --offline --format-version 1 --filter-platform aarch64-apple-darwin
```

Use the independent harness's ordinary target/profile, serially with the
repository's compiler budget. Do not run the original upstream workspaces to
substitute their different locks/cohorts for this harness. Keep failed attempts,
source pre/post hashes, actual artifact/feature cohort proof and ordinary
format checks. The 22 passing unit tests include the seven unchanged P1 tests, public
normalizer differential/refusal tests and actual provider routing/task identity,
repeat scans, warmed-cache isolation, missing-list/manifest no-fallback, typed owning-error Drop,
historical/empty snapshots, deletes and partition-evolution literal results.
The first cold compilation caught the test Writer constructor's Result return;
strict checks then caught two helpers missing their test cfg, deprecated Writer
append and unnecessary fixture copies. Only those new test helpers changed;
no original P1 assertions, official normalizer/provider source or refusal
boundary changed. Failed attempts are retained with their source pre/post logs.
Unfiltered offline metadata required an uncached wasm-only package; the actual
macOS-target metadata above passes without downloading or changing the lock.
Core uses its default feature, provider/property macro use no features; actual
artifacts were first compiled cold in this harness's ordinary target/profile.
Native/domain integration is not accepted by these results. Allocation probes,
exact/one-less original P,
reserve-armed cancellation, Complete OCF bridge fidelity, native descriptor
source/revision/drain and all alias ownership remain later required gates.
