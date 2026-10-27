# Bounded shared OCF reader

This module owns the existing bounded OCF framing/schema capture and checked
synchronous row implementation shared by format adapters. The mechanical
extraction preserves the Avro reader's behavior and source pins. Its
[integration record](../../docs/research/shared-ocf-integration-proof-20261023.md)
and [native regression](../../docs/research/shared-ocf-native-acceptance-20261023.md)
bind the accepted handoff to tested b26b9dab under ADR-0196. That extraction did not add complete-record or Iceberg capability. The new
opt-in Complete prerequisite below is under ADR-0199; its [scoped acceptance](../../docs/research/complete-ocf-admission-acceptance-20261023.md)
records selected-source gates and affected existing-caller native regression.

The module accepts delivered `Read + Seek` values. It does not open a path,
retain a Session/Job, select a format, own source authority, schedule blocking
work or depend on an SDK/Host/Worker/Document/DataFusion package.

## Interface

Without features: `inspect`, `OcfOpenBudget`, `OcfInspection`, `OcfBlock`,
`OcfMetadata` and `OcfSchemaNode`. Open validates complete Header metadata,
bounded JSON/schema graph, every Block's count/size/extents and repeated sync.
It seeks across stored payloads. `source_bytes` records actual framing/Header
reads; `total_rows` is declared framing, never actual decoded records.

`checked-records` additionally exposes `arrow_schema`, `read_batches`,
`decode_block_payload`, `OcfReadBudget` and `OcfBatchReader`. It uses the
existing inventoried synchronous
`arrow-avro =59.3.0` through the unchanged root source patch, with dependency
default features disabled. Passthrough `deflate` / `snappy` / `zstd` / `bzip2` /
`xz` enable that same selected checked codec; uncompressed OCF needs none.
The capture whitelist remains the existing six codecs even in a light build;
recognition is not codec availability or payload validation.

The existing private expanded-schema walk caps recursive/reference/name/
attribute/Fixed expansion before Arrow. It stays inside the reader module;
the legacy route does not use the new Complete admission API.
`arrow_schema` still builds a Header-only checked Reader after the original
validation. Caller working admission must precede any constructor; this
legacy route supplies no new allocator or complete-record proof.

`read_batches(..., None, ...)` preserves full-scan row-total checks when actually
drained; `Some(n)` remains explicit prefix-only. Header replay, exact decoder
errors, cancellation, codec policies and first-error termination are unchanged.
The private retained Header moves with the reader; no raw Header constructor or
mutable unchecked decoder metadata escape is added. Public capture structs
remain mutable source evidence, not trusted complete-record capabilities.

The concrete moved Rust declarations retain their existing `Avro*` names to
preserve derived Debug labels. Shared callers use `Ocf*` public reexports;
`prisena-avro` aliases the same types back to every old public name. Canonical
`type_name` module paths naturally reflect the new owner and are not serialized
contracts. Struct field types, derived traits, Debug text, String diagnostics and function
behavior retain the old implementations.

## Limits and authority

Open/reader defaults and every refusal/error remain the existing Avro policy;
the optional Complete profile does not change these legacy accepted payloads. Moving the modules does not make a standalone 64 MiB
OCF limit a table-wide resource account. All source, schema/decoder temporaries,
returned Arrow storage and retained aliases still need covering caller permits.

OCF codec feature unification is compilation, not per-source permission. A
Complete caller chooses its own null/native policy even when Avro enables all
codecs in the same Worker. No official Iceberg parser, format/source authority,
reader-schema resolution or application table capability is added.

## Verification on real integration

Keep the Avro test suite, test-support generator and native adapter unchanged.
Run the feature modes below, plus the existing Avro/source/Host/Worker/locked/
native gates. Light-mode tests demonstrate framing laziness; they do not validate
the deliberately malformed stored payload or claim a complete-preflight proof.

The neutral feature modes are independent gates; Avro selecting every codec in
another workspace build does not prove a feature-light build:

    cargo test -p prisena-ocf --locked --no-default-features
    cargo test -p prisena-ocf --locked --no-default-features --features checked-records
    cargo test -p prisena-ocf --locked --no-default-features --features deflate
    cargo test -p prisena-ocf --locked --no-default-features --features snappy
    cargo test -p prisena-ocf --locked --no-default-features --features zstd
    cargo test -p prisena-ocf --locked --no-default-features --features bzip2
    cargo test -p prisena-ocf --locked --no-default-features --features xz
    cargo test -p prisena-ocf --locked --all-features

Run warnings-denied all-target Clippy in each mode too. Preserve the unchanged
Avro public/native regressions, both source inventories and the independent
checked Arrow Avro harness. These commands are required checks, not a claim
that they have run at an unrecorded source revision.

## Optional Complete records (ADR-0199)

`complete-records` selects `checked-records` and the public `complete` module.
Default OCF stays JSON-only; legacy Avro callers keep every old entry point,
type/Debug identity, read/seek/checkpoint trace and prefix/full-scan policy.
These contracts and the affected existing-caller native regression are verified
at the exact sources in the scoped acceptance; native Complete/table adoption
remains separate.

`check_complete` consumes an immutable `Arc<[u8]>` and its already covering
source owner. A `CompleteControl` supplies typed current checkpoints and opaque
prior working permits from the **same caller ledger**, and `CompleteCheck`
provides the owned Send/Sync/static liveness check required by the existing
reader. No SDK, filesystem, Session/Job, scheduling or source-grant dependency
is added. The shared framing/schema seam and one checked all-column record
scanner are reused; source capture is not an alternate row decoder.

The named public `AcyclicNullableMetadataV1` family permits bounded nested
records, exact nullable pairs, arrays/maps, acyclic named references and its
supported scalar/fixed/decimal/logical pairings. Defaults must be first-branch
null or integer zero. Recursion, general unions/enums, complex defaults and
unsupported logical mappings refuse. It proves neutral records, not Iceberg
semantics. Header and batch visitors receive borrowed evidence plus the same
mutable control; domain Header checks, IDs, metrics and normalization remain
caller-owned. The excluded `spikes/ocf-complete-consumer` owns those test semantics.

The fixed first profile has these limits:

| Category | Limit |
| --- | --- |
| Immutable source / Header / retained capture evidence | 1 MiB / 256 KiB / 8 MiB |
| Header metadata entries / stored Data Blocks | 64 / 256 |
| Stored block / records per block and total | 1 MiB / 4,096 |
| Writer schema JSON / captured graph nodes and depth | 16 KiB / 512 / 32 |
| Neutral raw schema nodes/depth/container items | 2,048 / 32 / 2,048 |
| Expanded acyclic nodes / expansion depth / attributes | 256 / below 16 / 64 KiB |
| Batch rows / value bytes / checked batch accounted bytes | 64 / 64 KiB / 2 MiB |
| Collection items / decode values per block | 65,536 / 2,000,000 |
| Native Deflate decoded block / aggregate | 1 MiB / 4 MiB |
| Native Deflate calls per block / aggregate | 8,192 / 32,768 |
| Native prepass input and output step | each at most 16 KiB |

The 2 MiB checked batch account is **not** the total working reservation.
Prior source-derived terms cover schema expansion, bases, refresh/flush old/new
overlap, all retained outputs/controls, native state and error strings. They
are not a compression ratio, an observed-peak multiplier or process RSS proof.
A small caller budget can refuse before a constructor. No larger-file/table
support follows from these finite prerequisites.

Null is explicit per-source permission. `complete-native-deflate` separately
selects the exact optional `flate2=1.1.9` edge with `zlib-rs` and admits null or
strict raw Deflate under the supported macOS/aarch64/Rust 1.98.1 cohort. Compiling
legacy codecs cannot opt in. The native low-level pass checks every exact stored
slice before schema/Datum construction, requires StreamEnd/exact consumption,
and enforces output/cumulative work limits. It discards scratch output; its
counters are prepass observations. The existing final checked reader receives
its **separate prior** old/new decoded +32 KiB staging +native-state allowance,
then drains every writer column with no row limit to physical EOF and checks
row/batch totals. No final per-block metrics or free future reparse is invented.

A success `CompleteOcf` or owning `CompleteFailure` must outlive **every**
retained raw Arrow alias. A raw clone carries no automatic lease. EOF/drain
is not final storage release. Caller-made containers, copies, domain structures
and dynamic errors need their own same-ledger owners. For example, reserve the
alias container's slots **before** `Vec::with_capacity`, and hold that permit
until the Vec allocation is dropped as well as its elements. The public failure
has borrowed `cause()` and Error `source()` (original typed interruption or
resource error), with no consuming API that detaches causes from guards.

### Actual cohort gate

`scripts/check-ocf-complete-cohort.py` is a fail-closed two-phase checker. Create
a source stamp before an ordinary build, collect that build's Cargo JSON
`compiler-artifact` events and full metadata, identify the **explicit** library
fingerprint, then check with the same stamp/version/manifest/lock inputs.
It never guesses the newest artifact and never runs Cargo itself. Source,
reader inventory, accepting workspace lock, package IDs, target source paths,
features, filenames, fresh flags and artifact/fingerprint hashes are associated
through the real dependency fingerprint closure. Reviewed constructor packages
also require their exact published registry identity/checksum in both root and
accepting locks; same-version path/Git/alternate-registry replacements refuse.
Inventoried ArrowAvro is the explicit source exception. This uses the normal
trusted Cargo build-host/cache assumption. OCF itself must be ordinarily
rebuilt from that stamp; reused dependency artifacts remain explicitly labeled.

The direct prepass and final Arrow reader must resolve/use the same exact
flate2 package/artifact and selected zlib-rs 0.6.6 Rust allocator/std state,
with no C backend. Linked miniz does not become selected. JSON Map/Number,
ArrowAvro features, ArrowBuffer no-pool and public layouts must match this
source calculator. Local cfg cannot inspect another dependency's unified
features, so passing the accepting build gate is a supported-cohort precondition,
not permission for arbitrary external feature combinations. A new backend,
target, toolchain or layout needs its own reviewed proof.

Gate inputs are explicit (`--manifest-path`, `--reader-archive` for the stamp, `--source-stamp`,
`--metadata-json`, `--compiler-messages`, `--ocf-fingerprint`, `--rustc-version`,
`--mode`, `--output`). `scripts/test-ocf-complete-cohort.py` checks synthetic
refusals only; it does not accept an actual build.

Required additional verification, not results claimed here:

    cargo test -p prisena-ocf --locked --no-default-features --features complete-records
    cargo test -p prisena-ocf --locked --no-default-features --features complete-native-deflate
    cargo test -p prisena-ocf --locked --all-features

Run strict all-target Clippy and the actual cohort check in the same supported
modes, the unchanged legacy matrix above, independent consumer tests and its
requested-Layout executable in both policies, legacy trace/type checks, and the
existing reader inventories/workspace/Worker/native regression gates. Preserve
failed/interrupted runs, actual pre/post hashes and caller/alias/error last-drop
checks. The original cached PyIceberg fixture's extra compressed tail remains
a strict-profile refusal; new null/proper-Deflate derivatives keep distinct
hashes and trusted-test provenance. No current official writer or application
Iceberg acceptance is claimed.

## Schema Value representation-key restriction

Writer-schema capture rejects decoded `$serde_json::private::RawValue` and
`$serde_json::private::Number` before `before_schema` and actual Value construction,
including escaped, later and nested occurrences. These legal JSON keys are newly
restricted; string values and suffixed names stay admitted. The opt-in local list
leaves neutral defaults unrestricted. Comparisons use the existing work account;
ordinary input may incur more work/checkpoints or reach the existing limit earlier.
Legacy SchemaFirst retains String reasons; Complete FramingFirst maps policy
refusal to an owning Invalid cause, retaining earlier Header/wrapper payments
and original typed interruption/resource causes. Source/Raw authority and ceilings stay unchanged.

Leaf feature/codec, three root and two consumer actual Complete cohort gates,
both consumer tests/strict/requested-Layout policies, full standard/Worker and
fresh native Avro key-refusal/recovery checks pass. The key-error message source
bound (68 bytes, 204 bytes during growth) is funded by existing Header.errors,
without a Schema payment. Whole-call Layout probes retain original last-Drop
checks; they do not isolate String allocation. The [verification record](../../docs/research/value-key-guards-verification-20261024.md)
binds the observed stages. Complete still excludes raw/AP; legacy feature
references grant no wider Complete or native Iceberg admission.


### Exact immutable source bound for Complete Header payment

Complete's prior Header request now uses H=min(the unchanged Header policy cap,
the exact owned source Arc length). The private before_header callback receives
that length from Complete's own Cursor over that same Arc; it is not an
independently supplied caller/source claim. Capture checks every declared extent
against exact EOF before reserve/read. No public API, framing/read/parser/codec
limit, source grant, decoding behavior or legacy inspect entry point changes.

Only the six Header byte-buffer extents, decoded-key byte extent and the
6H+256 Header diagnostic growth bound narrow. All fixed metadata/schema/block
index families stay unchanged, and the diagnostic family independently retains
at least768 bytes for empty/short sources. Default null's4-byte String is only
constructed after a full magic/map/sync Header exists; reserve_exact byte buffers
have no amortized minimum-capacity substitute. No other family's allowance is
used as spare credit and original permits still survive values/errors to Drop.

At actual712 the normal Iceberg Open and its probe both had48MiB aggregate
retained+working ceilings; a mixed Open actually attempted54,249,730 bytes. For
its preserved1568–3351-byte OCF fixtures, the old256KiB Header upper overcharged
this single live family by at least6,469,825 bytes. The exact-source bound yields
47,779,905 bytes at that same refusal point without raising any native policy
cap. The saved74,677-byte padded Manifest similarly reduces its Header request
by4,686,675 bytes; its full success still requires real execution.

New real-capture tests cover0..21-byte inputs/default-null, exact/over Header
cap,70KiB padding, original q/q-minus-one ownership, declared data beyond exact
EOF, reserve_exact minimum capacities and Unicode/control codec diagnostics.
They are UNCOMPILED_UNRUN. Re-run every neutral feature mode/strict, legacy Avro
source/Worker gates and both exact Complete backend/artifact cohorts before any
new qualification. Source arithmetic or older tests do not qualify the new code.


### Complete metadata Schema scratch retirement

The metadata Complete path now drops its original `schema_temporary` permit
only after `metadata_family::validate` succeeds. Capture uses that same payment
for its first Value, name map/sets and traversal scratch; semantic validation
reuses it for a second sequential Value tree. Both trees and scratch have
actually dropped on successful return. The captured graph retains its separate
resident payment, while Header buffers/index/error families stay unchanged.

Interrupted or invalid validation still returns its owning failure with every
original prior permit. Caller Header materialization and checked-reader
constructors follow this boundary and retain their independent prior payments;
raw Arrow aliases still require the Complete success/error token through last
Drop. No scalar-test path, quote amount, limit, codec or source policy changes.
Source phase and numeric q/q-minus-one tests are UNCOMPILED_UNRUN; fresh neutral,
Complete backend/artifact, Avro/source/Worker and native gates remain required.
