# Bounded dedicated Delete V3 declarations

This source-neutral module decodes declarations from an original
`log_framing::Frame` of type Delete. Its implementation and sixteen tests are
included in the later Hudi282/0 component result. Native `mor_scan` now calls
`delete_v3::visit` on complete original-W frame bytes and applies the typed
selector before output. This leaf itself still provides no filesystem, OCF
reader, JVM, Arrow materializer or independent source/payment authority.
Current c0/f7 qualification is recorded in [the source record](../../docs/research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](../../docs/research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.


`storage_quote`, `measure` and `visit` admit one content-version3 block: the
big-endian version and datum-length fields followed by exactly one binary Avro
HoodieDeleteRecordList datum. Versions1/2 use different serialization and refuse.
The fixed grammar validates array block counts/byte extents, union ordinals,
integer ranges, UTF-8 and exact datum EOF. It constructs no heap collection;
original text and private spans borrow the complete original framed input.
`visit` validates the entire input and admits the full measured replay work
before its first callback. Original interruption/visitor E is moved intact;
caller output prefixes must be discarded on failure.

| Per-call axis | Ceiling |
| --- | --- |
| Content / datum bytes | 8 MiB / 8 MiB minus8 |
| Records / array blocks | 4,096 / 128 |
| Key / partition bytes | 256 / 1,024 |
| Aggregate text | 2 MiB |
| Semantic depth / work | 5 / 64 Mi units |

Every limit can only narrow, including zero. Repeated files/calls, source input
backing, callbacks, collected identities and actual C/P/W remain caller-owned.
The zero-heap quote is not original payment or an allocator/RSS bound for callers.
Original source offsets remain attached to decoded borrowed declarations.

Ordering stays typed as `Null`, `DefaultIntZero` or `Long(i64)`. Nonzero Int and
other wrapper families refuse. Integer0 is distinct from Long0 and explicit null;
no bool tombstone or default zero is synthesized. The
[typed key selector](MOR_KEY_SELECTION.md) explicitly refuses Null and repeated
LOG changes before callbacks. A sole dedicated delete suppresses its matching
BASE under the exact legacy overwrite payload, without comparing BASE ordering.
Competing LOG reduction, cross-type ordering and row-delete markers remain
unsupported; this module does not merge records.

The pinned [Delete block writer](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/block/HoodieDeleteBlock.java)
and [Java scanner](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/HoodieMergedLogRecordScanner.java)
distinguish the serialized datum and LOG precombine from final BASE application.
The original182-byte fixture datum is contained in the attributed tracked
[log fixtures](checks/log_framing/FIXTURE_PROVENANCE.json). The independent
Apache Avro fixture decoder established three keys and Integer0 in that datum;
it did not execute candidate Rust, explicit Long mutations or a complete Hudi
merge oracle. The typed selector's original SQL expectations remain separate
from real decoded Parquet records and native snapshot acceptance.

Current source bindings are recorded in
[the import record](checks/mor_integration/SOURCE_IMPORTS.json). Pure Rust tests,
limits/allocator/error checks and actual lists/strict must run on the combined
source. Native adoption still needs complete captured members, metadata/profile,
checked physical/schema/records, original P/W and aliases, merge/delete oracles,
stop/drain/final source fences, Worker and ordinary Preview/Query acceptance.
