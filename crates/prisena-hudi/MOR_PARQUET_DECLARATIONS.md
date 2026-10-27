# Finite MOR Parquet declaration candidate

This main-based candidate adds `mor_parquet_declarations`, a source-neutral, zero-heap **declaration** module using `log_framing` and the existing Hudi timeline types. Its23 cases pass within the integrated Hudi151 / JSON21 run and strict all-target Clippy at `2f6cc97b`; see [the source-bound qualification](../../docs/research/hudi-mor-foundation-verification-20261027.md). No native caller selects either API. This result is pure leaf only and enables no Worker, native run or row capability.

The interface is `storage_quote`, `measure` and `visit` over borrowed `Input { profile, instants, slices }`. Each ordinary `Slice` supplies its partition, an original base basename/source ordinal, and original log basenames/source ordinals/bytes plus the complete borrowed `Frame` slices emitted by the frozen framer. The caller separately binds all those declarations to real captured Required members, payloads and complete namespaces. Public structs/ordinals can be assembled by a caller; no source proof, authority, budget/payment token, Task or Job is made.

`measure` validates all supplied declarations. `visit` first performs the same complete validation with **zero visitors**, preadmits the exact remaining replay plus dispatch work, then replays that same implementation under the **same cumulative meter**. Checkpoint and visitor failures retain the original generic E on separate paths. A caller must discard any output prefix on error. There is no owned arena/index and no Vec/String/Box/Arc/HashMap constructor in production.

`Candidate` contains **candidate embedded-Parquet bytes**, the original header schema text and ordinary ordinals. `PAR1` plus a bounded little-endian footer extent is an envelope check only. The tests intentionally show that invalid actual Thrift metadata can pass this envelope. Header schema presence, valid framing UTF-8 and literal equality do not parse Avro or prove writer/logical/physical type compatibility. A candidate MUST NOT be used to claim physical/record/snapshot admission.

## Finite declarations admitted or refused

- Exact table-6/layout-1 timeline declarations. Every supplied action must be `deltacommit`. **All `commit` actions refuse**, because a completed major compaction is represented by `commit` and these filename-only inputs cannot distinguish that operation. Replace/rollback/restore/compaction/logcompaction/clean/other actions also refuse, including future control actions. A future delta metadata projection must still correlate actual operation/payloads; delta filenames alone do not prove UPSERT or complete control history.
- State grouping matches the pinned official source: a completed instant supersedes its own retained requested/inflight filenames. Requested/inflight without any completed occurrence remain pending. Duplicate same-state occurrences refuse. There must be positive completed data; no empty-set or inferred archived-boundary fallback.
- Every supplied slice needs an unambiguous Parquet **base declaration** whose instant is completed. Base/log-only, file-group replacement or inferred missing bases are not supported. The module does not read or validate that base member.
- Basenames use strict file-ID / three-number write-token / numeric instant forms. Log names must match the declared base file ID and base instant. Numeric log versions are positive u32 with no leading-zero aliases; order is numeric version then literal write-token order. Thus 2 precedes 10. Gaps do not establish absence or complete history. Caller slice order is preserved; no filename maximum or implicit sorting occurs.
- Every log's frames must cover its exact original bytes, in ordinal/range order, with the original pointers, through full EOF. Empty logs, partial/omitted/reordered/foreign-frame coverage refuse. Source ordinals and file-group declarations must be unique; this is consistency checking, not a source witness.
- Only type 5, with exactly required instant/schema headers and no other semantic header, is supported. Avro/Delete/Command/Corrupted/HFile/CDC refuse **even when their instant would be pending/future**. No content-version integer is read: embedded Parquet has no Avro version/count envelope. Partial/position/block-identifier/compacted-block headers refuse.
- All frames must have numeric block instants strictly after their base instant and nondecreasing physical instant order within a slice. The latter is an explicit restricted profile, not a universal Hudi multi-writer rule. Pending data is counted separately, known future data is counted separately, and an unknown old instant with no completion evidence refuses. None becomes a candidate merely because its timestamp is below latest completed.
- At most one **candidate block per file group**. Candidate schema text must match literally across supplied groups. This is stricter than the eventual one-log-change-per-key profile. It does NOT prove distinct keys within that one block or across groups, nor parse/delete/default/evolution semantics.

## Bounds, work and storage

| Axis | Fixed ceiling; each public limit can only narrow, including zero |
| --- | --- |
| Timeline occurrences | 128 |
| Slices / logs / frames | 32 / 64 / 128, aggregate over the entire call |
| Original log bytes | 16 MiB aggregate |
| Declared text occurrences | 256 KiB aggregate (timeline, partition/basenames, header instant/schema) |
| One / aggregate header schema text | 32 KiB / 128 KiB |
| Logical work | 16 Mi units across validation/replay; checkpoints at most 1,024 charged units apart |
| Basename / partition / instant | 512 / 1,024 / 32 bytes; partition depth at most 8 |

The frozen framer's own per-file limits and original work remain a separately paid prerequisite. This module checks global counts before loops over the relevant nested slices. Bounded basename parsing prepays eight scans; partition scans four. String comparisons prepay the possible compared byte extent; all timeline/source/group and frame loops charge before their work. The Parquet envelope prepays its fixed reads. UTF-8 validation is reused from private frozen `Frame` constructors, not repeated or silently treated as schema parsing. Visitor/checkpoint work is caller-owned and excluded. The same meter remains live between the two passes; failure attempts and multiple calls still need caller-wide work aggregation.

`storage_quote` states zero requested heap bytes. Informative `size_of` extents describe only the returned Candidate/Stats types; they are **not** a quote or payment for actual stack/RSS, input backing capacity, caller frame/timeline arrays, callback/error storage, captured members or future checked readers. No allocation or reservation follows the quote.

## Primary-source basis

Immutable Rust reference: apache/hudi-rs `cc5365b59a4fc84051718fbb40abe2dd444ce0ba`.

- [Log names and v6 base association, lines35–133](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/mod.rs#L35-L133).
- [Completed minus retained pending-state filenames, lines138–156](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/mod.rs#L138-L156); [the exact pending-set regression, lines620–655](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/loader.rs#L620-L655).
- [Compaction completes as commit, lines90–95](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/mod.rs#L90-L95).
- [Positive completion gate and its stock unpopulated fallback, lines88–128](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/log_record_reader.rs#L88-L128); [future/pending gates, lines198–231](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/reader_v2/log_record_reader.rs#L198-L231). This module deliberately refuses unknown old completion rather than copying that fallback.
- [Embedded Parquet has its own member, lines491–518](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/content.rs#L491-L518), distinct from [Avro versions/counts, lines438–490](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/content.rs#L438-L490).
- Java legacy immutable reference `5b0d67bc79852b16eb8de12e74c8087abba13bb3`: [log comparator, lines219–244](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieLogFile.java#L219-L244); [scanner preCombine mode, lines438–442](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/HoodieMergedLogRecordScanner.java#L438-L442) plus [actual log-vs-log preCombine, lines35–53](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodiePreCombineAvroRecordMerger.java#L35-L53).

The module implements deliberately narrower declaration checks than those primary sources; it does not adopt their complete reader behavior or claim a new row oracle. The candidate source record is `checks/mor_foundation/SOURCE_PROVENANCE.json`.

## Exact fixture and test draft

The one binary is the 11,721-byte original `v6_nonpartitioned` log already inventoried by the frozen framer packet, hash `5840a5ae100345946fd66a5e3b276833831db602c3be740a017ecd5b84f806ba`. It is copied only after exact byte/hash verification, with original ASF license/notice and an exact ZIP-member inventory. The semantic test uses the six real timeline filenames and both real current base basenames from that same original ZIP. It checks borrowed original content/schema extents and the two positive completed instants despite retained pending-state filenames; it does not decode rows or claim the given declarations establish complete native history.

Twenty-one declaration tests cover that original input; completed/pending/future/unknown distinction; no-positive and duplicate timeline states; all unsupported timeline actions; numeric versions 2/10; multiple timeline-eligible candidate blocks (not row-key deduplication); exact source/frame/EOF consistency; unsupported future blocks/headers; required headers; envelope/content-version distinction; strict names/log-only/source duplicates; schema mismatch before first output; every limit exact/one-less; every reached cancellation checkpoint (including multi-quantum schema comparison); original owned errors/each visitor prefix; zero heap/first-reservation failure; aggregate limits across groups; duplicate groups/partition aliases; decreasing physical instant order; pending bases/empty logs. They passed in the integrated source-bound run linked above.

The main-based candidate includes both modules and reuses the existing single requested-Layout observer. `checks/cow_selection/verify_sources.py` checks every current Hudi/JSON/build input without historical fallback. `checks/mor_parquet/fixture.py verify --archive /path/to/v6_nonpartitioned.zip` performs the original bounded ZIP/member checks against exactly the recorded archive hash. Neither is Rust or native qualification. The unchanged original fixture checker is retained as `checks/mor_parquet/fixture.original.py`; only the active checker adds an explicit archive location option.

## Mandatory later stages

Before any MOR rows, a real caller must produce MOR `baseFile`/`logFiles` projections over the existing shared JSON grammar, correlate original metadata operations and file-group lineage, capture complete bounded data/active/archive namespaces, hold Required source members and original range/fence identities, and retain original C/P/W with caller-wide work across both framer and this module. Empty archive/absence is actual captured source evidence, not a public bool here.

A checked physical reader must validate the embedded subrange, all footer/pages/values and exact latest logical versus writer/physical schemas. It must enforce stored non-null record keys, partition identity, an explicitly supported payload/precombine/delete configuration, no hidden delete markers, and all log changes/keys before any Preview output. Duplicate keys within a block, repeated changes across blocks/groups and cross-group identities need real admission/refusal. The Java log-precombine versus final base/log merge distinction needs pinned, two-stage positive/negative oracles before broadening. Source/alias ownership, all original P/W requested Layouts, cancellation/unwind/final fences, same-Worker recovery/account-zero and native Snapshot/Query/Preview remain separate required gates. No return value here guarantees any of them.

The public `member_name` getter reuses the exact finite base/log grammar after
a512-byte UTF-8 bound. It returns borrowed ordinary declarations, with no heap,
I/O, source authority or proof token. The caller prepays at most eight bounded
name scans plus fixed work, and retains its aggregate count/work/namespace
limits. The two additional getter cases also passed in that run.


## Metadata-only mixed declarations: current uncompiled candidate

The current source adds `mor_parquet_declarations::metadata::{Input, Slice,
Log, Kind, Candidate, Stats, storage_quote, measure, visit}` over actual borrowed
`log_framing::ranges::OwnedMetadata`. One closed private Whole/Meta core handles
timeline, positive completion, names, ordering, aggregate bounds and selection.
The original Whole public types, errors, limits and measure/visit bodies remain
exact; its full-byte pointer/EOF and Parquet envelope checks remain in the Whole
adapter. The prior `2f6cc97b` result above belongs to that prior source. The shared
refactor, 14 new metadata cases, unchanged 23 Whole tests and additional cfg-test-
only pinned-original 23 tests are UNCOMPILED/UNRUN at the current combined source.

A metadata Log borrows actual owned prefix/trailer/header bytes. Its Candidate
contains ordinary source/frame ordinals, base/block instants, original captured
Instant/Schema HeaderViews and a declared content Range, never body bytes, Span
or Frame. `Stats::declared_log_extent_bytes` sums declared file extents, not
requested/delivered Metadata/Data. Actual I/O facts remain with the same range
Usage and SDK account. No whole-log buffer with missing or zero-filled bodies
is constructed. The semantic heap quote is zero and excludes the full retained
OwnedMetadata capacities, native Plan slots, callbacks/errors and original P/W.

Meta permits type 5 Parquet or type 1 dedicated Delete with only InstantTime and
Schema headers. Parquet requires nonempty Schema; Delete may omit it. A present
Delete Schema is a bounded original TABLE declaration, never the dedicated Avro
DeleteRecordList writer schema. Present eligible schema headers must agree
literally; absent Delete headers remain absent. At most one eligible candidate
per slice counts both kinds, so same-slice Data+Delete and all multiple eligible
blocks refuse. All inputs validate and the complete replay is prepaid before
the first visitor. Pending/future skips retain the same work meter; original
checkpoint/visitor E stops immediately without conversion.

Metadata selection does not validate content version, Kryo/Avro, PAR1/footer/
pages/values, keys, deletion or output rows. In particular an unread version-2
Delete body is indistinguishable here from version 3. The future real W caller
must repeat whole framing/profile/header/completion/schema/source correspondence,
then checked type-5 payload admission or dedicated type-1 V3 typed records before
merge/output. The old Whole API remains Parquet-only. Typed-empty planning need
not read Data; it also makes no claim that unread Data is valid.

The new cases use original log 09 (expected 14 callbacks / 2,985 metadata bytes,
Schema [59,2965), unread content [2973,11856)) and original Delete log 03 (table
Schema [34,863), Instant [871,888), unread content [896,1086)). Their original
fixtures/license/provenance are reused unchanged. Range calculations and direct
format/hash checks are source facts only; Rust, allocation/error-prefix execution
and native source/payment/row gates remain pending.
