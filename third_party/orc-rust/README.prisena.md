# Checked ORC reader snapshot

This directory starts with every file of the immutable published
`orc-rust-0.9.0.crate` archive, SHA-256
`e54c163f843c4f0fcfca65b9b73ca6f93c37c8e86736d5a1e578c6e843eed0a0`.
The archive records upstream commit
`d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307`. `source-inventory.json` states
every original and maintained checksum; `checked-reader.patch` is the exact
source delta. The verifier reads the original Cargo registry archive without
network or extraction, checks the complete inventory, exact patch surface and
unexpected files. The published crate omits standalone license/notice files;
`LICENSE` provides Apache-2.0 and the explicitly Prisena-authored `NOTICE`
preserves attribution without claiming an upstream notice.

Only `bounded::{CheckedMetadata, ReaderLimits, BoundedArrowReader}` is
admitted for application input. Legacy builders and async/predicate/index
paths retain their upstream trust assumptions and are outside this API.
The engine is Arrow 60.2.0 / DataFusion 56.0.0
([ADR-0301](../../docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)).
No published orc-rust release requires Arrow 60 yet, so the maintained
manifests raise its `arrow` requirement from 59.0 to 60.0, and its dev-only
`arrow-ipc` / `arrow-json` from 58.0 to 60.0, exactly as the open upstream
upgrade datafusion-contrib/orc-rust#91 does; the source compiles unchanged.
Other dependency versions and features are unchanged; the maintained manifests
also raise minimum Rust to the application's 1.94. The original lockfile is
unchanged; `checks/` has an independent exact-Arrow test lock and uses the
application's target directory for verification.

`CheckedMetadata::try_new(file_size, postscript, footer, stripe_footers, limits)`
takes the exact messages from the caller's allocation-bounded protobuf
preflight. It does not parse user bytes or claim to limit allocations a caller
already made. Graphs, references, arity, rows, stream kinds/encodings, complete
source extents, dimensions, dictionaries and writer timezone are validated
before schema conversion or decoder construction. Encryption/LZO/v2 are
explicit failures. Prefer `try_new_with_tail(file_size, tail_start,
raw_postscript_length, ...)`, retaining both framing facts from the actual
bounded reads. It checks complete tail geometry without reserializing unknown
fields and handles a missing Footer `content_length`. The common constructor
requires that declared boundary and derives the raw PostScript length from
the remaining file/tail dimensions. The shared Arc is retained across scans; `retained_bytes`
accounts owned capacities for Session admission and `schema()` describes the
same Arrow schema used by batches.

`BoundedArrowReader::try_new(source, Arc<CheckedMetadata>, limits, checkpoint)`
accepts a caller-owned `ChunkReader`. It never opens a path. Source length is
checked; every read uses checked metadata extents in 64 KiB delivery quanta.
Cancellation/revision errors from the caller stop iteration permanently.
The caller additionally keeps its source Revision fence after execution.

The reader streams batches through one Stripe at a time. A Stripe's selected
data streams are decoded under both individual and aggregate limits before
the existing value decoders consume zero-copy plain Bytes. It never invokes
the published growing metadata reader/decompressor on user input. Index and
Bloom streams are retained as metadata extents and skipped for rows; no
predicate, row selection or index-derived evidence is fabricated.

Default `ReaderLimits` (callers may freeze smaller allowances):

| Resource | Default |
| --- | --- |
| Batch rows | 1,024 (hard maximum8,192) |
| Stored / decoded bytes of one stream | 32 / 64 MiB |
| Stored / decoded data bytes of one Stripe | 128 / 128 MiB |
| Values in one array, including expanded List/Map children | 262,144 |
| Aggregate decoded-array allocation admission per batch | 64 MiB |
| One string/binary value | 1 MiB |
| Dictionary entries / decoded bytes per column | 65,536 / 16 MiB |
| Aggregate retained decoder/Dictionary initialization admission | 64 MiB |
| Schema types / depth / Stripes / total Streams | 4,096 /32 /16,384 /262,144 |
| Already-materialized metadata's encoded-byte allowance | 64 MiB |
| Codec output block / ZSTD window | At most8 MiB each |

These are component allowances, not RSS or aggregate execution memory claims.
Stored/decoded streams, exact metadata, decoded dictionaries, batch arrays and
downstream-held batches may coexist. The caller accounts its scan/channel
working reservation separately and can narrow the frozen limits to that
reservation. A fourfold fixed-width estimate (64 bytes/value), explicit
variable-byte charges, 32 KiB/factory fixed RLE allowance and a depth-weighted
schema-copy allowance are checked before underlying allocations. Aggregate
initialization admission covers dictionaries and simultaneously live nested
schema/decoder copies. Arrow offset overflow, negative/wrapped lengths,
dictionary expansion and child cardinalities are refused before allocation.
`working_bytes_upper_bound()` uses checked arithmetic for the documented
stored/decoded Stripe, schema, decoder, two-output-batch, directory and codec
allowances. Its default is 884 MiB. `CheckedMetadata::reader_limits(&base)`
tightens actual counts, stored extents, scalar rows and dictionary shapes.
Compressed output is also bounded by the maximum possible chunk count times
the declared block ceiling; NONE uses exact extents. Tiny tested scalar,
string and dictionary sources then reserve under 64 MiB, while large or nested
sources keep their base worst-case allowances. A finite engine pool can refuse
the resulting reservation before decoding.

The checked path supports Boolean, Byte/Short/Int/Long, Float/Double,
String/Varchar/Char, Binary, Decimal128 (precision1–38, scale0–precision),
Date32, timestamp and timestamp-instant as nanoseconds, Struct, List, Map and
sparse Union (1–127 variants), within these bounds. Timestamp/decimal values
outside the representable Arrow/chrono range fail explicitly. Unknown schemas,
encodings, unsupported encryption and codecs do not fall back to null values.
Per-value Decimal scales are signed; rescaling must be exact, checked for
overflow and within declared precision. Map keys must fit Arrow's non-null
key contract. An ancient DATE before 1582-10-15 requires an explicit proleptic
Gregorian calendar; hybrid/unknown calendar rebasing is refused instead of
silently shifting its civil date. Modern dates agree under both calendars.
TIMESTAMP requires a known writer timezone on each nonempty Stripe and a
unique epoch; missing/unknown zones fail row binding. TIMESTAMP_INSTANT remains
UTC. Nanosecond timestamps outside Arrow's range fail explicitly. Calendar
semantics follow the [ORC configuration contract](https://orc.apache.org/docs/core-java-config.html)
and [date-conversion API](https://orc.apache.org/api/orc-core/org/apache/orc/impl/DateUtils.html).
NONE, raw DEFLATE (ORC ZLIB), raw SNAPPY, raw LZ4 and ZSTD have bounded codec
output and scratch/window sizes; raw DEFLATE requires an exact terminal marker.

```sh
python3 third_party/orc-rust/verify-source.py
CARGO_TARGET_DIR="$PWD/target" cargo test --manifest-path third_party/orc-rust/checks/Cargo.toml --locked --offline
CARGO_TARGET_DIR="$PWD/target" cargo clippy --manifest-path third_party/orc-rust/checks/Cargo.toml --all-targets --locked --offline -- -D warnings
CARGO_TARGET_DIR="$PWD/target/orc-vendored-lint" RUSTC_WRAPPER="$(rustup which clippy-driver)" RUSTFLAGS="-D warnings -A clippy::chunks_exact_to_as_chunks -A clippy::manual_is_multiple_of -A clippy::manual_repeat_n -A clippy::unnecessary_map_or" cargo check --manifest-path third_party/orc-rust/checks/Cargo.toml --locked --offline
```

`cargo clippy` lints only workspace members, so it never reaches this
snapshot, a path dependency of `checks`. The last command compiles the
harness with `clippy-driver` as the compiler wrapper instead: Cargo caps lints
on registry crates, so it lints only the harness and this snapshot, against
the exact `checks/Cargo.lock` (the preserved original lockfile no longer
resolves on Arrow 60). Four lints are allowed because they fire only in
unmodified upstream lines (nine sites in `bloom_filter.rs`,
`encoding/byte.rs`, `encoding/integer/util.rs` and
`encoding/integer/rle_v2/short_repeat.rs`); changing those lines would only
grow the recorded patch. Prisena's `src/bounded` code passes every other
lint. The separate target keeps the wrapper's flags from invalidating
ordinary builds.

Checks generate deterministic fixtures from protobuf framing and value streams;
they include all five admitted codecs, nullable strings, nested nullable
Struct/List/Map, Decimal128/timestamps, dictionary expansion, exact and
one-smaller budgets, malformed RLE and schema, cancellation and terminal error
behavior. Passing these checks does not establish native application acceptance.
