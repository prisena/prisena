# Hudi v6 MOR: bounded implementation research

Observed 2026-10-27. This is primary-source research and a bounded measurement of
immutable fixtures, not an implementation, dependency adoption, new test result,
source permission or native acceptance. It informs H4 in the
[Hudi plan](../HUDI_PLUGIN_PLAN.md). H3 COW and its new Preview/Query paths retain
their separate, pending qualification; this note changes none of them.

## Recommendation

Implement a small source-neutral Hudi log framing/selection/merge module and
reuse checked physical readers. The first useful MOR subset can merge existing
Parquet bases with self-contained Parquet log blocks, under an explicit
legacy payload profile with at most one admitted log change per key, while
refusing rollback, compaction and unsupported
blocks. It is a correct restricted snapshot only when every relevant input fits
that profile; it is not completion of MOR. In parallel, extend the **existing
checked Arrow-Avro implementation** for Hudi's framed raw datums and the necessary
control schemas. Do not create a second generic Avro decoder, fabricate an OCF
header, or treat the stock Hudi reader as a bounded native producer.

The proposed first profile is exact table 6/layout 1/MERGE_ON_READ, Parquet,
populated metadata fields, stored non-null UTF-8 keys and an explicit
`org.apache.hudi.common.model.OverwriteWithLatestAvroPayload`, with an inventoried
single non-null Int64 precombine field. Conflicting merge settings, unavailable
policy inputs or a different payload refuse. A precombine
field is not permission to substitute event-time semantics. Rollback/compaction,
Avro/Delete and log-only support follow their separate stages below; none may be
silently ignored while producing a snapshot. This profile is proposed, not
implemented or natively accepted.

An official reader is not technically mandatory for this finite subset. Its
wire and merge rules can be implemented locally and checked against independent
official fixtures. Adopting all of hudi-core would still require source/feature/
dependency policy, controlled I/O and original-payment work: its streaming
window is not a quote for header maps, record batches, merge maps or errors.
The recommendations below are engineering inferences, not an approved new
dependency or schema-normalization contract.

## Source identities and evidence levels

The Rust reference is the complete official `apache/hudi-rs` revision
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`. The original archive is 9,714,545 bytes,
SHA-256 `59f28c314c9557bdcd992cc1444d9f116d8464f07c33aa66fc086d8dfeaca084`.
For this investigation all 686 original inventory entries, file bytes, modes and
symlink targets matched the tracked [inventory](../../spikes/hudi-readonly-cohort/UPSTREAM_INVENTORY.json).
The fourteen inspected log/merge/selection files are byte-identical in the local
`original/` and H1-patched `upstream/` trees. For example, official log `reader.rs`
SHA-256 is `c23c1de955c5e1f8a5031c41f0b2dd8ca436641cf478dfc9889a9507a57c8aa4`,
`content.rs` is `c516bcc412ec5b0b13df1aa24f6919d6bdad4332f515531ae5e6af1240515abe`,
and reader2 `log_record_reader.rs` is
`bc0db8c38178f24effc910bfe249b3a05e8b74e87c905d19bace77dfea10ce9b`.
[Official archive](https://codeload.github.com/apache/hudi-rs/tar.gz/cc5365b59a4fc84051718fbb40abe2dd444ce0ba).

For the Java legacy-wire comparison, the official annotated `release-0.14.1`
tag resolves through tag object `3e4a1dde006eed980315a86d6545dc4ba40fedb2` to commit
`5b0d67bc79852b16eb8de12e74c8087abba13bb3`. This is a frozen reference, not a claim
that this exact Java binary generated every later fixture. Versioned website
documentation supplies query/payload context; byte-level decisions below use
immutable Java and Rust source, rather than assuming a website version label
fixes all historical semantics.
[Tag object](https://api.github.com/repos/apache/hudi/git/tags/3e4a1dde006eed980315a86d6545dc4ba40fedb2).

The H1 [five-test record](../../spikes/hudi-readonly-cohort/PROBE_RESULTS.json)
includes two v6 MOR semantic controls: rollback yields Alice/Bob/Carol active;
the update fixture yields Alice=false/Carol=true where explicit read-optimized
base-only mode yields Alice=true/Carol=true. These are SQL-derived expected
fields in authentic Spark-authored fixtures, not a new full-row Spark execution
or native proof. H1b's eight tests establish controlled routing, with exact Task
identity asserted for COW; its MOR tests do not qualify execution-factory
snapshot/incremental normalization. Upstream reader2's additional golden cases
are source evidence, not tests rerun here.
[H1 assertions](../../spikes/hudi-readonly-cohort/harness/tests/cohort.rs#L117),
[H1b scope](../../spikes/hudi-readonly-cohort/caller-source/README.md#L60),
[upstream harness scope](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/harness_tests.rs#L20-L29).

The inspected H3 working-source inputs are separately bound in scratch:
native query SHA-256 `3ebcfe8fe16080ce72c666446f9d7f3bcea1c2644dc441fcbc6a69fe0d3ee68a`,
policy `e9da77938552a58c6177d818b6932c1e7f60052fc7dcca0dc40de69ba9359255`
and schema leaf `b18132ba3d78224d89f3171480a0ac59974de54c487a65a0f77abadb8d325c67`.
They describe candidate source, not a passed MOR producer or an accepted Some
profile. Existing COW selection/schema interfaces remain unchanged by this study.

## Exact log framing and payloads

For format V1, at file offset B, the fixed-width integers below are big-endian.
The enclosing Hudi framing is not Avro's variable-length integer encoding.

| Ordered field | Width / meaning |
| --- | --- |
| Magic | Six literal bytes `23 48 55 44 49 23` (`#HUDI#`) |
| L | Eight-byte block length, excluding magic **and this length field** |
| Log format version / block type | Four bytes each; format 1 is separate from the content version |
| Header H | Four-byte entry count; each entry is four-byte ordinal, four-byte byte length, then that many string bytes |
| C | Eight-byte content byte length, then exactly C payload bytes |
| Footer F | Same count/entry wire shape; count 0 in every measured v6 block |
| Reverse pointer R | Eight bytes; `R = L+6`, excluding its own eight bytes |

Here H/F include their counts, `L = 24+H+C+F`, and the complete extent ends at
`B+14+L`. Validate checked arithmetic, all nested extents and the reverse pointer
before allocating from any file count/length. A strict first reader should
require exact EOF at a block boundary and reject damaged/partial tails rather
than inherit corruption recovery. Rust's reader can instead resynchronize after
a corrupted span and treats an UnexpectedEof while reading magic as EOF; that
behavior is not a complete-tail proof for a frozen native snapshot.
[Java writer, lines152–214](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/HoodieLogFormatWriter.java#L152-L214),
[Rust framing/checks, lines 157–182 and 229–281](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/reader.rs#L157-L281).

Block type ordinals are Command 0, Delete 1, Corrupted 2, AvroData 3, HFileData 4,
ParquetData 5 and CDC 6. Header ordinals are instant 0, rollback target 1, schema 2,
command type 3, compacted-block-times 4, record positions 5 and block identifier 6.
Rust additionally recognizes later-table keys partial 7 and base-instant-of-
positions 8. Java's pinned footer enum is empty: the initial subset should require
footer count 0, not reinterpret arbitrary footer keys as known headers. Reject
unknown or duplicate keys, malformed strings and unsupported semantic headers.
For the initial data profile, instant 0/schema 2 suffice; accepting position,
partial or compaction metadata requires its own semantics.
[Rust enums](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/log_block.rs#L75-L203),
[Java header/footer/encoding](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/block/HoodieLogBlock.java#L167-L267).

| Payload | Concrete decoding requirement |
| --- | --- |
| AvroData (type 3) | Content starts with four-byte content version, then four-byte record count. Each datum has a four-byte byte length followed by raw Avro bytes using header schema 2. Rust accepts content versions 2/3; every measured v6 example is 3. Bound counts, individual/aggregate lengths, require exact datum consumption and reconcile count/end-of-content. |
| Delete (type 1), content version 3 | Four-byte version 3, four-byte datum length, then **one** raw `HoodieDeleteRecordList` datum. Its array items contain nullable recordKey, partitionPath and a tagged orderingVal wrapper. Header schema 2 is the table schema, not the delete-list schema; Rust deliberately uses the dedicated compiled schema. Decode under that exact inventoried schema, then validate key/partition/order policy. Version 2 is Kryo and unsupported by this Rust decoder; it cannot be reinterpreted as Avro. |
| ParquetData (type 5) | Content is a self-contained Parquet member, not an Avro-content-version/count envelope. Derive a bounded subrange of the held log member and use the checked physical helper; stock Rust instead reads content into a Vec and builds the ordinary Parquet reader. |
| Command (type 0) | Rollback command value is text `0` in header 3, target in header 1, own instant in header 0; measured content is empty. It changes visibility, not output rows. Unknown commands must refuse. |

These observations follow the actual
[Rust content dispatcher and Avro framing](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/content.rs#L232-L287),
[Avro/Parquet implementations, lines438–518](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/content.rs#L438-L518),
[Delete3 implementation, lines521–596](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/content.rs#L521-L596),
and [Java Delete versions](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/block/HoodieDeleteBlock.java#L94-L168).
Inside a datum, use actual Avro encoding, including signed zigzag variable-length
integers, union branch tags and array/map block counts/negative-count byte extents;
do not apply the outer fixed big-endian rules there.
[Avro 1.12 binary encoding](https://avro.apache.org/docs/1.12.0/specification/#binary-encoding).

Hudi's raw records contain neither an OCF `Obj\x01` header nor a single-object
fingerprint. The Rust adapter internally adds a `C3 01` prefix and little-endian
Rabin fingerprint to feed Arrow-Avro, then rebuilds its decoder after a full union
batch. Those are adapter-created bytes requiring payment, not original file
evidence. It also unpacks dictionaries and normalizes UTC spellings; none of
those constructors is an already admitted native Hudi handoff.
[Actual adapter, lines145–256](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/avro.rs#L145-L256).

## What the original fixtures actually contain

Read-only measurement verified each ZIP against the full official inventory
before opening a bounded private byte snapshot. It inspected framing, lengths,
header ordinals and payload versions, **not decoded rows**. These ten v6 MOR
ZIPs contain eleven log files/blocks: three AvroData, one Delete, one Command and
six embedded Parquet. All outer formats are 1; all observed Avro/Delete content
versions are 3. Maximum log length is 12,117 bytes, content 9,156 bytes, and framed
Avro record body 228 bytes. These small observed values are fixture facts, not
production caps or allocation quotes.

| Official fixture basename | Logs / blocks | Observed content |
| --- | --- | --- |
| `table_uncommitted_log_v6.zip` | 2 / 2 | Two AvroData blocks; one instant absent from completed metadata |
| `v6_trips_8i1u.zip` | 1 / 1 | AvroData, content version 3, one framed update |
| `v6_trips_8i3d.zip` | 1 / 1 | Delete content version 3 list datum |
| `v6_complexkeygen_hivestyle.zip` | 1 / 1 | ParquetData |
| `v6_empty.zip` | 0 / 0 | No log; not a merge oracle |
| `v6_nonpartitioned.zip` | 1 / 1 | ParquetData |
| `v6_nonpartitioned_rollback.zip` | 3 / 3 | ParquetData, rollback Command, later ParquetData |
| `v6_simplekeygen_hivestyle_no_metafields.zip` | 0 / 0 | Base-only; not proof of metadata-free merging |
| `v6_simplekeygen_nonhivestyle.zip` | 1 / 1 | ParquetData; H1 snapshot differs from base-only |
| `v6_simplekeygen_nonhivestyle_overwritetable.zip` | 1 / 1 | ParquetData plus replacecommit history |

The first three are under `crates/test/data/quickstart_trips_table/mor/avro/`;
the other seven are under `crates/test/data/sample_table/mor/parquet/` in the
same immutable source. Original SQL says `v6_trips_8i1u` changes rider-D fare
to 25.0 and `v6_trips_8i3d` deletes riders A/C/D. These give real proposed Avro
positive oracles; neither was newly executed here.
[Update generator](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i1u.sql#L20-L53),
[delete generator](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i3d.sql#L41-L51).

The rollback command's actual instant is 20250126040936578 and target is
20250126040826878. The accompanying SQL's hardcoded rollback timestamp differs;
use captured bytes/metadata for selection, not that generator literal.

The rollback fixture has a real OCF timeline member
`.hoodie/20250126040936578.rollback`: 1,944 bytes, SHA-256
`3bf4a3792824af4b5e2844a12cc2caa1528f95161bfa34bde34e797544c45631`.
Its Header has null codec and 1,409 schema bytes; one stored block declares one
record and 480 payload bytes. Header/block measurement did not decode that datum.
The actual writer schema contains `version: [int,null]` default 1 and
`instantsRollback` default `[]`. Current Complete OCF metadata admission requires
its nullable/default family and rejects defaults other than first-branch null
or integer 0. Thus the existing Complete family is not a ready rollback decoder.
The official schema also names commitsRollback, partitionMetadata,
success/failed-delete paths, rollbackLogFiles and failed-commit log paths.
An eventual bounded rollback projection must validate target instants/actions
and cross-check relevant command targets/log membership; path strings remain
declarations and never open files or trigger deletions. Unsupported restore or
failed/inconsistent rollback state must refuse rather than guess.
[Official rollback schema](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/test/data/avro_schemas/HoodieRollbackMetadata.avsc#L1-L53),
[current Complete defaults](../../crates/prisena-ocf/src/complete/metadata_family.rs#L108).

Nine ZIPs declare an empty `.hoodie/archived/`; the uncommitted-log ZIP does not
declare that directory. Preserve current native missing-archive refusal/metadata
behavior. That fixture can test block completion in a source-neutral unit, but
must not acquire a fake closed-history witness or be silently modified and
relabeled as an exact-original native positive.

## Snapshot selection, merging and Java/Rust differences

For v6 a log filename is
`.<fileId>_<baseInstant>.log.<version>_<writeToken>`: its timestamp names a base
slice, **not each contained delta's commit**. Associate it with the correct
partition/file group/base slice at captured T. Sort numeric log versions and
write tokens deterministically; preserve block offset and record order. Reject
malformed/aliased names instead of choosing a filename maximum. MOR JSON write
stats add `baseFile` and `logFiles`, and `path` may itself name a log. The current
COW-only write reduction therefore needs an additive typed MOR projection over
the same bounded JSON grammar, not reinterpretation of a COW selected path.
Log-only slices are legitimate but can be an explicit initial refusal.
[Rust names/order](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/mod.rs#L35-L133),
[v6 association and log-only slices](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/mod.rs#L241-L291),
[MOR write-stat handling](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/builder.rs#L86-L159),
[Java comparator](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieLogFile.java#L219-L244).

The exact Rust default is reader2, not the older `merge/record_merger.rs` route.
For v6, reader2 accepts data/delete only from the caller's completed set, minus
pending instants, at the snapshot boundary. However absent or unpopulated gate
inputs can admit all blocks; its optional archived boundary also admits older
instants without archive reads. A native closed-history profile must supply
actual captured membership, refuse unavailable positive completion evidence,
and use no inferred archived fallback while requiring an empty archive. Merely
testing `block.instant <= T` admits an older inflight writer straddling a later
completed delta. The Table producer supplies these inputs; a naked per-slice
reader is insufficient.
[Reader2 default](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/config/read.rs#L260-L278),
[gate behavior, lines 88–128 and 198–231](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/log_record_reader.rs#L88-L231),
[Table handoff](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/table/mod.rs#L692-L737).

Rollback removes a target instant's data/delete contributions before merging.
Compacted-block-times replaces earlier blocks; it is not an additional copy of
their rows. Completed major compaction becomes a new base snapshot, whereas a
pending compaction must not expose its unfinished base or discard older logs.
The first native subset should refuse both timeline compaction/rollback/restore
controls and compacted-block headers. Later support needs captured control
metadata, visibility reduction and independent before/during/after-compaction
oracles, including replacement of a file group. Clean is not a new data instant.
No damaged/missing latest slice may silently fall back to an older one.
[Java gates/rollback/compacted-block queue](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/AbstractHoodieLogRecordReader.java#L609-L720),
[Rust passes1/2](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/log_record_reader.rs#L239-L410).

There are material source differences to test rather than flatten into “official
parity.” Pinned Java 0.14.1 stops at a future block before its Command branch;
this Rust reader2 exempts Command from future/range/completion gates. Its older
scanner collects rollback targets separately, while reader2 removes target
entries during the forward pass. Rust recovery also skips corrupt/missing-
instant blocks. Initial strict refusal avoids relying on those differences;
future-command/as-of, reappearing target and corrupted-tail controls are required
before broader admission. H1 did not establish all of them.

Merge policy must come from original properties, not from “precombine exists.”
The Java `OverwriteWithLatestAvroPayload` uses ordering for preCombine but returns
the incoming record for base-vs-log update; `DefaultHoodieRecordPayload` checks
event ordering at update time. Reader2 resolves pre-v8 payload classes before
strategy IDs; its legacy merger instead sorts by key, first ordering field and
commit sequence, and its append-only branch does not apply deletes. These are
different routes. For the initial subset require the exact supported payload,
metadata fields and key representation; reject ambiguous/custom/event-time modes
until separately specified. Never substitute append-only to make a merge succeed.
[Java overwrite](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/OverwriteWithLatestAvroPayload.java#L51-L76),
[Java event-time payload](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/DefaultHoodieRecordPayload.java#L60-L85),
[Rust policy inference](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/resolver.rs#L220-L374),
[legacy merge](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/merge/record_merger.rs#L89-L188).

The pinned Java log scanner converts its merger to preCombine mode, which calls
the newer payload's `preCombine` against the older log payload. Thus “latest
payload” does **not** mean “ignore ordering for log-vs-log.” Exact Rust reader2
instead maps that class to commit-time mode and its delta merger unconditionally
keeps the new record. This is an unresolved cross-reference semantic distinction,
not proof that either behavior applies to every v6 writer/reader combination.
Before admitting duplicate-key logs, pin the intended Java reference and test a
later log with a **smaller** ordering value, separately from final base-vs-log
merge. The first profile should reject multiple admitted log changes for one
key, where that difference cannot arise; broader support needs the two stages
specified and oracle-checked, not a copy of reader2's mode label.
[Java scanner mode](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/HoodieMergedLogRecordScanner.java#L438-L442),
[actual preCombine call](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodiePreCombineAvroRecordMerger.java#L35-L53).

A bounded key merge must validate non-null stored `_hoodie_record_key` and
partition identity, preserve last-write/tie order and tombstones, and apply SQL
filters/projection **after** deciding each key's winner. A mutable-value filter
can otherwise reveal an obsolete base row. For event-time support later, retain
the ordering type and distinguish null/default ordering from a genuine numeric
zero: reader2 explicitly distinguishes its Default sentinel from Long(0), while
the legacy `ordering.rs` has numeric-zero behavior. Cross-type, null, equal-time,
late-arrival, delete-then-reinsert and same-instant ties need actual Java oracles.
Decode/admit every relevant log change before emitting even a Preview prefix:
a later log can change the first base key, and a late duplicate can invalidate
the initial restricted profile. A header-only pass cannot establish those facts.
Dedicated Delete blocks, built-in `_hoodie_is_deleted`, operation fields and
custom delete markers are distinct inputs; support or refuse each explicitly.
[Reader2 merger](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/record_merger.rs#L30-L230),
[legacy ordering](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/merge/ordering.rs#L34-L98),
[delete context](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/delete_context.rs#L43-L108).

## Reuse and actual source/payment work

The existing checked Arrow-Avro `ReaderBuilder` already exposes writer schema
store/fingerprint plus `build_decoder`, and its shared record constructor wires
value/collection/work/batch limits. But its guide explicitly excludes streaming
SOE and reader-schema default expansion from the selected synchronous OCF
contract. Schema-store parsing, decoder/cache construction, flush/rebuild overlap,
framing copies, typed errors and raw aliases need an admitted prior quote and
the same current control. Extend this implementation with a narrow framed-datum
entry, preserving the OCF APIs/traces/defaults; do not invoke an existing public
raw builder and call it accepted merely because limits happen to flow inside.
[Builder/decoder source](../../third_party/arrow-avro/src/reader/mod.rs#L1049),
[raw construction](../../third_party/arrow-avro/src/reader/mod.rs#L1198),
[selected contract](../../third_party/arrow-avro/README.prisena.md#L84).

Delete3 needs the dedicated schema's union wrappers. They are not the current
H3 nullable-pair schema arena and not a type supported by H3's output buffer
bridge. A checked internal decode may project bounded delete events and then
destroy its union arrays while their original W still lives. Do not pass an
unadmitted UnionArray through the COW bridge. Reject unsupported ordering tags,
composite orderings and legacy Kryo explicitly. Likewise, authentic rollback OCF
needs a named schema-family extension/checked projection, not a fake OCF made
from log bytes. Preserve Arrow schema/type metadata and UTC policy explicitly;
do not add unquoted dictionary unpacking, casts, default fill or schema evolution.

Extending the inventoried `arrow-avro=59.3.0` checked snapshot does not require
an engine/version bump. It does require preserving published inventory/licenses,
updating the exact checked patch and changed checked hashes, running
`avro-source:check`, the independent locked checks harness, relevant neutral/codec
feature modes, strict checks and existing Avro/OCF/native regressions. New raw
and control-schema contracts require their own source/artifact/feature/Layout/
owning-error/alias evidence; old OCF Complete acceptance supplies none by name.
If new third-party source/features become necessary, obtain the dependency-policy
decision first. This research makes no such selection.
[Checked source guide](../../third_party/arrow-avro/README.prisena.md),
[OCF limits/Complete contract](../../crates/prisena-ocf/README.md).

Reuse the actual H3 held-member range approach, with a private subrange facade
for an embedded Parquet payload. Derive its offset/length from the checked block
index and original held member; translate exact bounded reads into the same SDK
TableReads ledger. No raw path, arbitrary length, process proof token or second
source grant is needed. Base and log schemas must satisfy the latest captured
logical declaration. Initially refuse incompatible writer schemas/nullable/type/
metadata/timezone shapes instead of generalizing H3's exact-schema checks into
an unreviewed Avro-to-Parquet normalizer.
[Current private binder](../../plugins/formats/hudi/native/src/row_source/query.rs),
[held ranges](../../plugins/formats/hudi/native/src/row_source/ranges.rs),
[source-neutral range contract](../../crates/prisena-parquet-admission/src/physical/ranges.rs#L37).

| Capture fact | Original classification and obligation |
| --- | --- |
| Literal properties; completed commit/deltacommit/replace metadata used by reduction; supported rollback/compaction controls if later admitted | Required bytes/witnesses; original C bounds, captured latest schema/config and final fence |
| Complete actual root/partition/metadata tree and pending marker observations | Original Discovery at capture/final publication; freezes membership, grants no reads by itself |
| Literal `.hoodie/archived` | Required complete empty listing for the first closed-history profile; missing/wrong kind is labelled metadata before I/O, actual failed listing poisons/refuses |
| Selected base and every relevant log/rollback-bearing log member | Required held SDK descriptors; full listing-to-held witness equality, original size/range binding, no reopen |
| Ordinary new commits/log names after publication | Do not advance captured T; new Open captures a new recipe. Appending/replacing a selected log changes its Required witness and must refuse the old Session under this strict policy |

Log file names alone cannot prove completeness or committedness. The MOR recipe
must bind ordered slice/log membership, captured completed/pending sets, merge
configuration, selected member identities and original metadata Revision. Owned
leaf locators are ordinary ordinals/ranges, never payment or source authority.
Original COW counts must not silently become base-count-only limits: logs and
control files also consume the existing member/FD/path/retention headroom.
No SDK permission widening follows from a raw-datum helper extension.

Before construction, quote all simultaneously live P families: source controls,
bounded header/block/schema index, metadata/error copies, original logical and
physical schemas, provider/factory/final-verification captures. Actual producer W
must cover read/codec/decoder old-new overlap, retained input batches, key/order/
tombstone arena, sort/hash scratch, winner indices, output `take`/builders, alias
controls and owning failures. A small output can retain a large input batch;
count its actual backing, including zero-visible aliases. Derived merge output
needs its own original-W subdivision in addition to surviving input leases; an
unrelated physical receipt cannot pay new merge allocations.

Use fixed admitted counts/bytes and flat owned arrays before insertion/growth;
the original W ledger enforces their aggregate. The existing COW 64 MiB helper
and 8 MiB bridge terms do not fund a new merge map or accumulated input batches.
Derive new terms from actual constructor layouts and lifetime overlap, not a
small fixture's measured peak. Preserve original E/SDK source causes and P/W
through success, allocation/refusal, cancellation, arbitrary retained aliases
and owning errors/panics. If the selected reader callback still returns String, retain the original E in
an originally paid private slot and recover it, as the existing Complete record
scanner does; do not stringify a source error and then call it original.
No operational Session/Task/runtime enters a value owner.
Stop/drain/final Required checks, actual runtime join, value last-Drop and real
Job account-zero remain separate. The existing Preview Some cap is not an
automatic larger MOR allowance.

## Finite delivery and minimum tests

These stages can be prepared in parallel but require coherent integration;
none authorizes another production path or declares H4 complete.

| Stage | Deliverable / explicit scope | Minimum positive and negative evidence |
| --- | --- | --- |
| A: pure planning/framing | Add bounded MOR baseFile/logFiles projection to shared JSON; format 1 block index, exact owned locators and prior quote. Initially require bases, explicit supported payload/meta fields, empty archive, supported schemas and no rollback/compaction/partial/position headers. | Authentic v6 Parquet-log update; numeric log versions 10 versus 2, shuffled listings, older pending instant, corrupt/truncated/header-duplicate/overflow/unknown-footer/type and exact/one-less bounds. No silent incomplete fallback. |
| B: checked raw datum/control families | Extend the existing checked implementation for bounded AvroData3 and Delete3, with separate later rollback OCF family. No generic duplicate parser, OCF fabrication or default/evolution fallback. | Original v6 trips update/deletion full values; negative datum length/count/trailing bytes, invalid union/boolean/decimal/UTF-8, oversized collections and unused dictionary entries, batch-boundary refresh and original error preservation. Rollback family must first admit the actual non-null defaults safely. |
| C: finite keyed merge | Same typed input interface for checked base/log rows; one admitted log change per key first, then separately specified log-precombine/final-merge, event-time and deletion semantics. No statistics or mutable-value filter pushdown. | Base-only control must fail update oracle; key update/insert/delete/reinsert, stale later-log ordering, same-key ties, post-merge filters and projection, schema mismatch, null keys, cross-group/partition identities. Wrong expected value and skipped-log mutants must fail. |
| D: actual native adapter | Compose A/C, plus B for Avro support, into original held-source capture/Session and one real funded producer. Keep unsupported MOR as metadata/refusal; preserve H3 COW. | Ordinary factory/Host source-change before/final read, missing selected log, appended log, metadata/config mutation, no-follow/FD limits, actual Task/P/W, cancel and same-process recovery; raw 8/9/COW regressions. |
| E: remaining MOR controls and acceptance | Add correlated rollback metadata/commands, completed and pending compaction, compacted-block dedup, replace and log-only slices only with oracle-backed rules. Then current closed Worker and paired native acceptance. | Real rollback fixture plus future command/as-of, target reappearance, malformed OCF/command mismatch, before/pending/after-compaction row equivalence, compacted-original double-count mutant, log-only inserts/deletes, file-group replacement; actual row/Preview/Run/source/alias/retirement gates. |

A bounded policy can start from current source/member/count ceilings and existing
checked row/value/collection limits, but must independently name log-byte,
block-count, header/schema aggregate, datum-count/length, merge-input rows, live
keys, key bytes and total work ceilings. The eleven tiny measured blocks do not
choose those production values. Pre-admit aggregates across all selected logs
and all scans, narrow each decoder to remaining allowances, and refuse before
work/allocation; no per-file reset may launder a table-wide limit.

The minimum **independent** oracle set is (1) original Parquet update against
base-only, (2) original Avro fare update across all eight rows, (3) original
Delete3 with five surviving rows, (4) original rollback with three active rows,
(5) original uncommitted-v6 completion counterexample, and (6) a reproducibly
generated legitimate compaction/log-only/tie/late-event fixture with pinned
Java/Spark expected typed values. Keep original ZIP/member hashes and generator/
oracle identities; do not use the implementation under test to manufacture its
expected winners. Existing H1's limited-field assertions are useful controls,
not substitute full-row evidence. Keep unsupported/no-archive and metadata-free
fixtures as explicit refusal tests, not synthetic closed-source positives.

Requested-Layout tests must observe allocation-free shape/quote, quote-exact and
one-less, every reached reservation/cancellation prefix, no growth, old/new
decoder/schema/merge/output overlap, and raw/sliced/child/zero-visible aliases
after producer/Session/Task drop. Exercise source, decoder, merge, encoding and
owning-error/panic failures, real final fences and authoritative account-zero.
Run focused feature/strict/source gates before an exact-source ordinary spawned
Worker SQL/Preview gate and paired native lifecycle/appearance/minimum-window
checks. No such new Rust, Worker or native gate was run for this note.

Initial explicit refusals include MOR versions/layouts outside 6/1, nonempty or
unclosed archive, log-only/empty schema, unsupported replace/rollback/restore/
compaction state, HFile/MDT/CDC/Lance/ORC, legacy log format 0, Avro content outside
the admitted versions, Delete content versions 1/2 (legacy/Kryo), partial updates, position-only semantics,
custom payload/merger/delete marker, duplicate admitted log changes per key in
the first profile, ambiguous or incompatible event ordering,
missing metadata keys, schema evolution/default fill and unsupported physical
types/codecs. Later stages may remove a refusal only with its real semantics,
source/constructor funding and oracle/native qualification.

## Checks performed for this research

No Cargo, engine, target, Worker or GUI execution; no dependency/pin/production
changes, V1 restoration or ADR. New measurements are limited to original
inventory/hash/mode validation and bounded ZIP/log/OCF-Header framing. Scratch
evidence is under `/private/tmp/prisena-hudi-mor-research/`: inventory script
SHA-256 `ac08ac721b3d128be4aee5fcd8ebcb3ced1217026bd7e0a146424377d2729126`,
v6 inventory JSON SHA-256
`03f61d495c43c22f7ec670f9087d08f24e991965333ba999a4dc389ec514dfee`, plus
exact source hashes and the rollback Header/schema observation. An initial
rollback-member lookup was corrected to use the exact inventoried member rather
than also matching ZIP `__MACOSX` auxiliaries; it produced no datum/result claim.
The repository change is only this research note. H4 and integrated acceptance
remain pending in the [plan](../HUDI_PLUGIN_PLAN.md).
