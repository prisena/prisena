# Bounded v6 MOR deltacommit JSON declarations — source packet

This pure module extends the independent main foundation at `55442f01`.
Its nineteen new Rust cases pass in the integrated Hudi151 / JSON21 run
and strict all-target Clippy at `2f6cc97b`; see [the source-bound qualification](../../docs/research/hudi-mor-foundation-verification-20261027.md).
That `2f6cc97b` result remains a pure-leaf checkpoint. Current native `mor_plan`
uses `commit_mor::decode` on the actual captured completed JSON and
`metadata::visit` on its admitted metadata ranges under original P. The module
itself adds no filesystem/source right, independent payment, dependency/lock or
row authority. The integrated delivery at `83ae34f3` retains source752c's Rust/Worker qualification: 2945 workspace tests (32 ignored), strict and the official gate covering 38 Worker selections plus isolated SDK/native/generator checks (command aggregate 4779 passed; 398 ignored). The752c matched native workflow retains its own source label. The83 frontend role fix separately passes focused97/full2422 tests, build/selection and BrowserMock appearance checks; BrowserMock DuckDB+Parquet actual Source region is-data, Light/Dark/System and400x270, scoped presentation only; viewport/System restored; tab and owned server closed. [The source record](../../docs/research/hudi-cow-mor-integration-verification-20261028.md) keeps the213/94 failures and observations under their original labels. This accepts the finite declared v6 COW/MOR subset only; no broader profile, remote/write/Generate or arbitrary alias authority follows.


## Primary shape and semantic boundaries

The ten exact original v6 MOR archives at apache/hudi-rs
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba` contain seventeen completed
`.deltacommit` JSON payloads (the empty archive contains none). They have thirty
write stats: twenty-two ordinary base writes and eight log writes, with eleven
`logFiles` references. All seventeen declare `compacted:false`; observed
operations are `UPSERT`, `INSERT`, `UPSERT_PREPPED`, and `DELETE_PREPPED`.
No observed count or stat is a row oracle.

The original delta stats declare `path` relative to the partition map key, while
`baseFile` and `logFiles` are basenames. The rollback sample's `logFiles` order is
2,1,3; it remains exactly that order. The field is not sorted, and its last entry
or numeric maximum does not establish a current slice, absence, complete history,
committedness or snapshot. This module processes one payload only.

Pinned Java reference `5b0d67bc79852b16eb8de12e74c8087abba13bb3`:

- [HoodieDeltaWriteStat.java, 35–41](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieDeltaWriteStat.java#L35-L41) declares integer `logVersion`, long `logOffset`, nullable `baseFile`, and an initially empty `logFiles` list. Missing fields are not reconstructed from Java defaults.
- [HoodieWriteStat.java, 36–57](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieWriteStat.java#L36-L57) names the literal `"null"` commit sentinel, relative write path and previous commit.
- [HoodieAppendHandle.java, 169–204](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-client/hudi-client-common/src/main/java/org/apache/hudi/io/HoodieAppendHandle.java#L169-L204) uses `baseFile:""` when no base exists, takes basenames from the current declared slice, and assigns `prevCommit=baseInstantTime`; [361–369](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-client/hudi-client-common/src/main/java/org/apache/hudi/io/HoodieAppendHandle.java#L361-L369) assigns path/version/offset and write-result size, with same-log byte accumulation at [394–399](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-client/hudi-client-common/src/main/java/org/apache/hudi/io/HoodieAppendHandle.java#L394-L399). Thus `fileSizeInBytes` is not asserted to be a current whole-log FD extent.
- [HoodieCommitMetadata.java, 54–74](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieCommitMetadata.java#L54-L74) owns the partition map, compacted flag, operation and extra metadata; [246–275](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/HoodieCommitMetadata.java#L246-L275) reads base/log declarations by partition/fileId. Its DOM is not adopted here.
- [Rust builder, 86–165](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/builder.rs#L86-L165) separately treats a log path with empty/missing baseFile and warns that write-stat size for a log does not describe the base. Its provider/source selection is not adopted.

The immutable Java references above are bound by URL, Git blob and SHA256 in
`checks/mor_foundation/PRIMARY_REFERENCES.json`; Java sources are not build inputs. Fixture tools first
verify each exact original bounded ZIP hash, then copy only the seventeen JSON
members with original license/notice. No base/log data members are copied.

## Interface and reused seam

`commit::mor::{storage_quote,decode}` uses the existing neutral JSON grammar,
Index and commit `Meter`/field/text/path/array helpers. `commit::indexed` is a small
private extraction of the **unchanged** existing COW admission sequence: initial
checkpoint, caller instant check, allocation-free JSON measure, exact index
Layout cap, then the same index constructor and shared aggregate work. The source
verifier expands the new COW call back into its old body and compares it byte for
byte, apart from the local `mut` binding. COW signatures/contracts, stat parser,
all existing COW tests and checkpoint/work/error order otherwise stay unchanged.
The v6 basename grammar is reused from the existing MOR foundation, with only
crate-private visibility changes to its two parser functions/types/fields.

`decode(bytes, instant, Limits, checkpoint)` is explicitly for one caller-declared
completed v6/layout1 deltacommit. The caller must establish that identity; the
bytes do not encode it. It returns ordinary ordered `WriteStat`, a flat arena of
`LogReference`, root operation/compacted/schema declarations, unadmitted semantic
fields, original Index and actual bounded construction statistics. No caller
quote or previously measured result is accepted as a constructor/proof input.

Every optional projected field uses `Declaration::{Absent,Null{source},Value}`.
`SourceSpan` retains original JSON kind and byte range. JSON null, missing text,
empty baseFile and literal string `"null"` remain distinct. The latter is a
previous-commit sentinel on ordinary base writes, not a JSON null or row fact.
Numeric fileSize/logOffset/logVersion values retain their exact number spans and
are called **declared**, never observed. The schema is only the original outer
string token, not a log header, parsed Avro/logical/physical schema or a row token.
It is never normalized or treated as compatible because it exists.

`schema_json` projects the nested `extraMetadata.schema` field only. Missing,
JSON-null or empty-object `extraMetadata` has no schema field and therefore
projects `Declaration::Absent` with no schema span. The original Index retains
the enclosing field's missing/null/object state and its exact source token;
that parent is not relabelled as schema evidence. Only explicit
`extraMetadata.schema:null` projects `Declaration::Null`, pointing at that actual
child null token. An explicit empty schema string remains `Value` with its own
quoted-string range. No additional parent DTO or schema interpretation is added.

Only literal safe partition-relative paths and the existing finite basename
profile are projected. Partition/path/fileId/previous/base/log/version conflicts,
unsafe or escaped traversal/URI/absolute paths, wrong types and duplicate decoded
keys/ref names refuse with original offsets. Log paths require a nonempty
`logFiles` array containing their written basename exactly once, an explicit
positive matching version, common fileId/base instant, and no future base instant
relative to the caller's commit ID. Optional numeric prevCommit on a log must
match that base instant; an unsupported sentinel there refuses explicitly.
Missing/null/empty baseFile remains a log-only declaration, requiring later Rows
refusal or independent qualification. Base paths continue through the old COW
stat validator and refuse non-null MOR members/numerics in this initial profile.

Unknown root/stat fields and extraMetadata other than schema remain explicit
`UnadmittedField` spans, with one operation-scoped declaration exception: the
optional `_hoodie.spark.sql.writes.prepped` marker must be the decoded JSON string
`"true"` under the already supported `UPSERT_PREPPED` or `DELETE_PREPPED` operation.
Other types/values or operations remain unadmitted. This is the original Spark
writer's prepped-input provenance, not record-location, row or deletion authority
([pinned DataSourceOptions.scala, lines322–325](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-spark-datasource/hudi-spark-common/src/main/scala/org/apache/hudi/DataSourceOptions.scala#L322-L325)).
Only a Log stat under `DELETE_PREPPED` may declare a nonzero `numDeletes`, using the
same strict unsigned `u64` number-token grammar as other projected unsigned
values. Its exact token stays solely in the original Index; it does not assert
an observed row/delete count or replace actual W Delete-block/body validation.
The original writer independently performs deletes after reading the prepped flag
([pinned HoodieSparkSqlWriter.scala, lines362–398](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-spark-datasource/hudi-spark-common/src/main/scala/org/apache/hudi/HoodieSparkSqlWriter.scala#L362-L398)).
Both exceptions use the same metered projection passes and prior full replay
payment; duplicate decoded fields still fail in the original JSON grammar.
Non-null CDC/temp/previous-base controls, nonzero or nonnumeric other
error/compaction-related counters, nonzero delete counts for any other operation
or Base stat, unknown/missing operations, and true/missing/null compacted
values remain unadmitted. Known numeric/time/runtime metrics otherwise remain
opaque original Index fields, never statistics or row counts. The four operation
spellings remain declarations, not permission to apply their row/delete semantics.
The original native snapshot oracles remain UPSERT updates and DELETE_PREPPED
deletes; this marker rule adds no native UPSERT_PREPPED acceptance claim.
No consumer may bypass semantic/body admission using an empty unadmitted list.

## Fixed limits and constructor ownership

All public limits only narrow, including zero. Existing commit/JSON limits are
reused: source1 MiB; depth32; nodes32768; JSON items per container8192 and total32768;
number lexeme64 bytes; JSON work32 Mi and cumulative construction work64 Mi;
partitions256; stats1024; total requested heap Layout4 MiB; path4096, ID256 and
operation128 decoded bytes. Partition is additionally1024 decoded bytes/depth8;
every base/log basename512 decoded bytes. Aggregate/per-stat log refs4096/128;
unadmitted fields4096. Aggregate limits never reset per stat or partition.

For schema text, `commit.json.max_string_bytes` caps the original **encoded
contents** of each JSON string at256 KiB (excluding its two quotes), and
`commit.schema_bytes` separately caps decoded UTF-8 at256 KiB. Aggregate encoded
string contents have the original1 MiB cap. These are outer JSON bounds, not
inner Avro expansion, semantic node or compatibility bounds.

The prior quote sums checked Rust array Layouts for the original index, stats,
log refs and unadmitted spans, using at most min(source bytes, each fixed count).
It is a component upper bound, not original C/P/W, allocator/RSS, caller input,
callback/E or source backing capacity admission. Decode measures semantic counts
before all three typed Vec reservations, admits exact requested families against
the same4 MiB cap, and preadmits the complete measured replay plus classification
appends before constructing them. Each family reserves once; guarded pushes never
grow. The original JSON index keeps its one existing exact reservation.

Work includes the prior JSON measurement, the Index's two grammar passes, header
projection, semantic measurement and replay under the **same** existing commit
meter. All scalar/helper scans/comparisons are prepaid; interruption preserves
original E through either existing Error::Interrupted or Json::Interrupted paths.
No extra parser, DOM, map, owned string, visitor, sort, historical reduction or
materializer is constructed. Failed allocation/cancellation prefixes use the
same prior families and drop partial typed output. Caller-wide source/file work
and original payment remain separate; a returned work count is not a token.

## Tests and remaining qualification

Nineteen passing unit tests cover the17 original JSON payloads; source/order/ranges;
missing/null/empty/sentinel distinctions; declared numerics and overflow; encoded
versus decoded schema limits; unknown/control spans; escaped unsafe/contradictory
references; duplicate keys and refs; exact/one-less count/storage/work limits;
aggregate limits; every reached checkpoint with original owned E; each real
reservation failure and original requested-Layout observer; base validation and
unchanged COW scope. No production code invokes a JVM/Avro decoder or reads files.

The source-bound qualification above includes existing COW/JSON/Hudi tests
and strict checks. Before native adoption, compose one coherent MOR
stage with real bounded source/history/Required capture, operation/profile and
schema admission, checked physical subranges, key/merge/delete rules, original
C/P/W/alias/cancel/drain/final fences and native Preview/Query. This packet alone
grants none of that authority and does not complete H4 or the H0–H6 goal.
