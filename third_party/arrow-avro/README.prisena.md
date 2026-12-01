# Checked Arrow Avro 60.2.0 source

This directory is the published `arrow-avro` **60.2.0** crate, with a narrowly
recorded synchronous Object Container File (OCF) reader patch. It preserves the
package name/version, the published manifests and dependency declarations, the
upstream `LICENSE.txt` / `NOTICE.txt`, and all 30 published source/package files.
It is not an Arrow/DataFusion engine fork. It follows the application's shared
Arrow 60.2.0 and DataFusion 56.0.0 cohort
([ADR-0301](../../docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)).

Upstream archive: `https://static.crates.io/crates/arrow-avro/arrow-avro-60.2.0.crate`.
Its crates.io SHA-256 identity is
`ee843c3d6581309f43323ddb6a6e4a3a5e03b7318874128e3ab6eb6fda631ea3`.
`source-inventory.json` records both upstream and checked SHA-256 for every
published file. `checked-reader.patch` is the exact source delta; no build output
or binary fixtures belong in this directory.

## Selected contract

`ReaderBuilder::with_block_limits(stored_bytes, decoded_bytes)` checks the stored
length before reservation/accumulation and bounds decompression for Deflate,
Snappy, Zstandard, Bzip2 and XZ. The decoded limit also applies to `null` codec.
Both defaults are **64 MiB**. Fixed-width padding generated for null values also
consumes the decoded-byte ceiling, cumulatively across an OCF block; an encoded
null cannot force an unchecked fixed-width allocation.

`ReaderBuilder::with_decode_limits(records_per_block, collection_items, value_bytes)`
checks record counts before payload acquisition; shares one cumulative item
budget across all nested array/map collections, Avro collection blocks and Arrow
batches in one OCF block; and bounds each bytes/string/fixed value or map key
before copying. Defaults are **1,000,000 records**, **1,000,000 collection items**
and **16 MiB per value**. The upstream `i32::MAX` collection-offset guard remains.
`ReaderBuilder::with_decode_work_limit(values)` bounds cumulative root records,
nested field values, skipped values and generated null children, before expansion.
It defaults to **2,000,000 values per OCF block**; its effective ceiling is also at
most `max(decoded_block_bytes * 8, batch_size)`. Values and collection budgets are
shared across Arrow batches of the same Block.

`ReaderBuilder::with_batch_memory_limit(bytes)` defaults to **64 MiB** of
accounted decoded batch storage. It spans OCF Blocks and resets only after an
Arrow batch flush. Admission charges 64 bytes per root/nested/skipped/generated
value plus copied bytes/fixed payloads and fixed null padding before append.
Per-Block limits alone cannot bound a batch assembled from many compressed
Blocks. Decoder/schema base storage remains separately caller-admitted.

`ReaderBuilder::with_decode_checkpoint(callback)` accepts a caller-owned
`Fn() -> Result<(), String> + Send + Sync + 'static`. It runs before record decode,
at most every **1,024 value operations**, and between streaming decompression
chunks of at most **16 KiB**. Snappy is one bounded raw-block codec call with
checks before and after. All errors stop the producer once.

The caller can lower these limits to its frozen operation policy. These are
logical payload/work ceilings, not an allocator-resident-byte accounting API.

Codec workspace ceilings are independent of output: Zstandard permits at most an
**8 MiB frame window** (`window_log_max(23)`), XZ uses liblzma
**64 MiB decoder memory admission**, and Bzip2 has its format-fixed maximum
900,000-byte block with the dependency's bounded per-block workspace. Snappy
checks its advertised output length before allocation. Deflate uses its fixed
32 KiB format window. Larger otherwise-valid frames are rejected with a codec
error rather than raising these ceilings.

The published 60.2.0 reader already assembles all 16 bytes of fragmented
Header and Block sync markers and validates repeated markers before
decompression, so the patch no longer carries those fixes or a Header
change. The patch validates Snappy's minimum checksum extent before its CRC,
and forwards one error before terminating without polling the source again.
Nullable unions reject indices outside their two
branches even when skipped by a projection. Negative-count collection Blocks
must consume their declared byte extent on the decode path. Record counts drive zero-byte record decoding; truncated
blocks and count/payload mismatches are errors. Pure Avro `null` fields are marked
nullable in Arrow so valid zero-width `array<null>` / `map<null>` can flush.
Nested empty records keep their logical lengths in arrays/maps/nullable fields,
and dense-union branch offsets reset with each Arrow batch.

`ReaderBuilder::with_record_limit(records)` explicitly requests a decoded prefix
and stops record parsing at that count, including inside one stored Block. It
defaults to a complete scan. Prefix decoding still validates the framing/sync
and decompresses the whole required bounded Block; it does not claim validation
of unrequested record payloads or later Blocks.

`CompressionCodec::decompress_block(stored, decoded_limit, checkpoint)` exposes
the same checked codec path for a format-owned derived Bytes view. The caller
first admits the stored source extent and validates its source/sync identity;
the helper performs no source I/O and infers no record positions.

Header metadata and schema complexity admission, total block count and source
bytes, cancellation, source revision/authority and result/IPC bounds are owned by
the application's bounded OCF leaf and Worker. The reader's limits alone do not
admit an arbitrary source. Reader-schema default expansion and streaming SOE APIs
are outside this selected OCF contract.

Async and object-store features are **not selected or accepted** by this checked
path. Their source remains in the unmodified published snapshot; the patch makes
no claim that those producers have equivalent framing, budget or termination
behavior. Keep `default-features = false` and explicitly select only the five
codec features at the application boundary.

Scalar validation rejects Boolean bytes other than 0/1 and decimal unscaled
values outside their declared precision, for both bytes and fixed encoding and
both Decimal128/Decimal256. Positive/negative precision boundaries are checked
without overflowing on the minimum signed value. Avro duration months/days are
unsigned u32, whereas Arrow's interval components are signed i32: values above
`i32::MAX` fail explicitly rather than wrapping negative. Its complete unsigned
millisecond range fits Arrow nanoseconds and remains accepted. The same checked
mapping is used for decoded values, defaults and projected-field skippers.

Negative-count array/map blocks are traversed even when projected away, so their
inner scalar validation and exact declared byte extents are preserved. This
uses the existing cumulative collection/value/batch budgets and checkpoints;
projection is not a shortcut around validation or work admission. It can reject
a very large ignored collection that previously qualified for a raw byte skip.
This is a bounded selected-reader contract, not a claim of complete validation
of every Avro logical-type or schema-resolution rule.

## Verify

From the repository root:

```sh
python3 third_party/arrow-avro/verify-source.py
CARGO_TARGET_DIR="$PWD/target" cargo test --manifest-path third_party/arrow-avro/checks/Cargo.toml --locked
CARGO_TARGET_DIR="$PWD/target" cargo clippy --manifest-path third_party/arrow-avro/checks/Cargo.toml --all-targets --locked -- -D warnings
cargo fmt --manifest-path third_party/arrow-avro/checks/Cargo.toml -- --check
tmp=$(mktemp -d) && cp -R third_party/arrow-avro "$tmp/" && CARGO_TARGET_DIR="$PWD/target" cargo clippy --manifest-path "$tmp/arrow-avro/Cargo.toml" --lib --locked --no-default-features --features deflate,snappy,zstd,bzip2,xz -- -D warnings
```

The verifier is offline and accepts `--archive PATH` if Cargo's registry cache is
elsewhere. It checks the archive identity, every source hash, the exact six-file
patch allowlist and the recorded patch. The independent `checks` workspace pins
all used Arrow libraries at 60.2.0 and exercises only the published synchronous
reader with all five codecs; it needs no external fixture repository. The upstream
unit tests remain intact but their fixture-dependent suite is not the selected
security regression command.

Clippy lints only workspace members, so the `checks` lint never reaches this
path dependency. The last command lints the checked crate as its own package,
with its published lockfile and the five application codecs. It runs on a copy
because Cargo would otherwise attach the directory to an enclosing workspace,
such as the main checkout around an agent worktree.
