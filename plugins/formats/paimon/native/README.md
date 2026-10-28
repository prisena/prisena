# Local Paimon inspection and finite logical Preview/Query

This adapter uses the generic plugin path and one selected Worker. Its metadata
Open and retained Inspection Document are implemented; the latest published
metadata acceptance is tracked in the [Paimon plan](../../../../docs/PAIMON_PLUGIN_PLAN.md).
The append Query implementation has component/source-constructor qualification
and actual in-process Host tests, recorded in the
[component verification](../../../../docs/research/paimon-append-query-component-verification-20261026.md).
The later [exact-source native record](../../../../docs/research/paimon-append-query-native-acceptance-20261027.md)
passes spawned confinement and paired native Query at `ed2a1203`.
Normal `create()` now implements the finite PK Query route described below.
The [current verification](../../../../docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
composes14 Rust gates at `78af00ae`/`ade0edb7`, current wire checks and a fresh
ordinary no-test-support Worker with2 Paimon/7 shared confined checks. The
ordinary declaration then had four capabilities and five Functions, including
`paimon.preview` with the512 MiB local operational profile. Since 2026-10-28 a
sixth, `paimon.physical`, draws a held data file's Parquet footer pages; its
[footer ledger](FOOTER_INSPECTION.md) owns its funding and checks. A
row-admitted Query also registers `snapshots`, `schemas`, `manifests` and
`files` beside `data` (`src/metadata_tables.rs`, ADR-0234), paid on the
Query's exact P; the [plan](../../../../docs/PAIMON_PLUGIN_PLAN.md#sql-metadata-tables--2026-10-28)
states their columns and bill. The
[4719 finite native record](../../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
closes the listed P4/P5/P6 Preview/Query/backend/lifecycle scope. Earlier append
acceptance stays bound to `ed2a1203`; unlisted profiles and release remain separate.
At the historical tested `171b9dab` checkpoint, Preview had no declaration and
every local LiveRead profile was None; its native88/89 and Worker42 results
remain historical rather than verification of the current ordinary route.

## Source and Session

Recognition requires a literal `schema` directory. Open receives the native
table-root descriptor and uses only SDK `TableInputCapture` descendant access.
The display path is a label and Revision component, never a reopen authority.
All held files are regular, no-follow members of that delivered root.

A complete immediate Snapshot listing selects the largest admitted Snapshot ID;
`LATEST` is a bounded Discovery hint. The selected Snapshot's exact Schema is
captured before referenced manifest lists and all their manifest bodies. Base
and delta entries reconcile together; changelog records remain a separate
validated collection. Index-manifest declarations and every referenced file
Schema are captured too. List sizes and actual ADD/DELETE counts must agree.
Repeated manifest aliases refuse, including empty bodies across lists. A table
without a Snapshot has its own exact latest-Schema recipe and no invented ID0.
Malformed selected metadata never falls back to an older recipe.

Statistics side dependencies and nonempty manifest-list sidecar declarations
are explicitly unsupported in this slice. Metadata declarations alone, including data-file auxiliary/external paths,
partition/key BinaryRows and DV/index bodies, confer no row-read authority.
The separately bounded append and PK admissions hold only their complete
selected data/DV members under that same original capture.
Metadata count declarations never become measured logical row totals.

Discovery observations are verified at capture completion. All Required
members are verified again after covered Session preparation, immediately
before the final seal/publication. The Session retains the fixed witnesses and
metadata, with no Open Job context or deadline. Later projections perform no
source I/O. Revision hashes stable required paths/roles, exact source bytes and
witnesses; hint presence/content and unrelated new schemas do not advance it.

## Bounds and original payment

| Axis | Ceiling |
| --- | --- |
| Directory listings / raw entries per listing / aggregate raw entries | 3 / 1,024 / 2,048 |
| Held members (metadata and admitted data) / descriptors including directory allowance | 128 / 133 |
| One metadata source / aggregate original metadata | 1 MiB / 8 MiB |
| One JSON document / aggregate JSON | 64 KiB / 256 KiB |
| Captured schemas / manifest bodies / all normalized metadata records | 16 / 96 / 16,384 |
| One OCF member's decoded bytes / capture-wide decoded bytes | 4 MiB / 16 MiB |
| Neutral OCF schema document / encoded string, metadata key and generated path | 32 KiB / 2 KiB |
| Semantic retained quote / current construction scratch | 32 MiB / 32 MiB |
| Document construction working allowance | 8 MiB |
| Session retention | At most 64 MiB, narrowed by frozen policy and process headroom |
| Table/Outline window / source byte window | 100 items / 8 KiB |
| Original-source continuous hexadecimal / encoded decoded-field projection | 16 KiB / 256 KiB |

The [leaf guide](../../../../crates/prisena-paimon/README.md) owns the nested
JSON/Avro/normalization/reconciliation limits. The caller's remaining decoded
allowance also caps the native Zstd destination before decompression. Static
codec source, flags, C stack, bounded work and runtime assumptions are qualified
by the [codec record](../../../../docs/research/paimon-zstd-native-qualification-20261026.md);
a component certificate does not qualify an arbitrary Worker artifact.

The original Open prepays 64 MiB before semantic construction. A runtime Layout
gate checks the current Rust storage assumptions. Every normalized visitor
copy consumes a conservative cumulative quote before allocation; JSON candidates
fit the separately derived scratch compartment. Descriptor/native-listing
scratch has its own original reservation. SDK storage independently pays source
bytes, witnesses, handles and Arc payload/control blocks.

The preceding neutral OCF phase has its own constructor bound, independent of
its final retained cap. At the maximum raw JSON facts, the current cohort's
Value tree, complete graph, named/set indexes, paths/namespaces, graph growth,
Header and error owners total **28,869,084 bytes**, below the 32 MiB scratch
compartment. The 2 KiB string/path limit bounds generated names before retained
checks; references do not expand definitions. Its 8 MiB lexical key preflight
drains before those constructors, and Datum/Zstd buffers begin afterward.
Runtime Layout checks include the neutral graph node. These finite bounds use
the pinned Rust/serde/IndexMap cohort, including map/set node and old/new
allocation terms, rather than inferring a construction peak from retained size.

The final audit independently walks actual Vec/String capacities, nested
statistics/types/indexes and conservative hidden map/number allowances. It adds
Session/overview strings and covered-store bookkeeping, transfers retained
ownership while the original working reservation still lives, checks Required
sources, seals once and publishes once. These are accounting/requested-storage
bounds, not allocator/RSS or whole-process stack limits. Metadata capture alone grants no Query P/W or row
authority; append admission and Query retain the independent original payments
described below.

The optional `test-support` factory adds only a caller-owned fault observer
after covered preparation. Actual submitted Jobs still provide source/Job
authority; the observer mints neither and never enters the retained Session.
The separate native-access observer factory samples original source gates and
native open/list checkpoints for real kernel FD and failure tests. It captures
no source/Job/Task/runtime owner; its storage is caller-paid. The existing
listing-only SDK helper keeps its original behavior. Only the test factory's
source-access wrapper retains this observation callback. The normal generated
factory has no observer.

## Fixed source and row admission

Open discovers a current Snapshot, captures its exact referenced schemas and
complete bounded metadata closure, and retains one covered Session. Retained
Document pages use captured evidence. Append row admission additionally observes
all selected data members through the original descriptor-relative
`TableInputCapture`, without reading data payloads. Every member ID and witness
comes from that original capture. There is no path-based provider or directory
scan. The SDK's shared 128-member and 133-descriptor ceilings remain unchanged.

`append_sources` derives a finite recipe from complete captured manifests and
selected schema. Known unsupported profiles or capacity shortfalls preserve
metadata with an explicit row-refusal warning. After the first data-member
observation starts, an error aborts Open; a partially captured data closure never
silently becomes metadata-only success. The original 64 MiB semantic Open
prepayment remains live after decoder scratch drains and covers the bounded
leaf recipe and native binding construction. Retained audit counts actual
Vec/String capacities and validates SDK-minted IDs, exact witnesses, entry
identities, declarations and the new append Revision domain.

The initial Query profile requires ordinary append with explicit
`file.format=parquet` and `file.compression=uncompressed` writer-option declarations,
fixed supported bucket/options and unchanged selected data schema. These options
are not physical-byte evidence: the shared checked helper independently validates
selected chunks and admits its bounded UNCOMPRESSED/SNAPPY subset. Other selected
codecs refuse before decoding. Scoped native append acceptance is recorded
above; other codec/type profiles remain unqualified.
It has at most 16 active data files and 32 flat Boolean, Int32, Int64 or UTF-8
columns. Nullability and Parquet field IDs must agree with the exact selected
Paimon schema. Duplicate rows remain duplicates. No-Snapshot empty tables have
a valid zero-file recipe. Primary-key rows, row kinds, deletes, deletion vectors,
changelog input, schema evolution and other options remain row refusals.
An all-partition schema is explicitly refused by Query because this helper
requires a nonempty physical projection.

Partition paths and BinaryRow values use the pure bounded partition protocol.
Read columns are mapped by field ID rather than physical position. Partition
columns are removed from the physical projection, then injected from manifest
BinaryRow values, following the pinned official Java reader. Stored Parquet
partition-column values are not authoritative. SQL has no implied row order.

## Actual Query ownership

`append_read::bind` receives the retained covered Session and the real
`QueryTableRequest`. Original planning P is admitted from that request's actual
Task/pool before schema, source control and provider construction. The provider
retains a Weak Task identity and a prepaid schema owner; it owns no strong Task
or runtime. Each fresh scan checks that exact Task identity and resource context
and receives original execution W from the SDK's funded blocking source.

One partition scans the frozen file list sequentially. Source ranges use only
held SDK member IDs and the original QueryTableReads. NoStats and residual
filters prevent metadata statistics or pre-scan filtering from changing the
answer. COUNT still executes a real nonempty physical projection. Complete EOF
checks actual decoded row counts against declarations; LIMIT does not turn a
partial scan into Complete evidence.

| Axis | Bound |
| --- | --- |
| Files / logical columns | 16 / 32 |
| Emitted batch rows | 256 |
| File extent | 64 GiB |
| Individual range / chunk | 64 KiB / 8 MiB |
| Requested physical bytes / range requests per file | 32 MiB / 1024 |
| Shared metadata / data / combined delivered-read ceilings | 512 MiB / 512 MiB / 1 GiB |
| Checked physical helper joint working storage | 64 MiB |
| Callback storage allowance | 64 KiB + 4 KiB |
| Partition constant array storage / parsing temporary | 8 MiB / 16 KiB |

These limits compose with the helper's independent footer, page, scalar, row
and work bounds; see its [guide](../../../../crates/prisena-parquet-admission/README.md).
They are source/working ceilings, not measured reads or RSS. `planning_bytes`
and `working_bytes` quote selected native controls and simultaneously live
storage. Their component tests are not by themselves complete native allocator
qualification or a production Preview profile.

`append_arrays` forwards every raw Arrow value, offset and null Buffer alias
with the original physical lease and wrapper W. Slices and empty buffers keep
payment. Source drain, last alias drop and actual Job account-zero are separate
observations. ReadScope links are Weak; an independent payment covers the Weak
allocation until its last drop without retaining source authority. The result
schema owner remains paid through the shared consuming encoder, including
empty results and encoding failure/unwind.

Settlement stops and joins the producer, waits for table activity, verifies the
original Required sources and checks Job completion before successful Results.
Changed sources discard Results. Cancellation preserves the existing original
Job failure; the same retained Session can recover when its source is intact.

## Finite primary-key Query source

This normal-entry implementation has current source-labelled Rust/ordinary
results and [finite native acceptance at4719](../../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md).
The selector uses only the captured selected Schema's PK presence: no PK keeps the append classifier; PK uses the finite classifier and
never retries a refusal through append. Unknown profiles remain inspectable
metadata. Invalid/changed or partly observed sources abort instead of publishing
a partial member set. The legacy Rust test factory adds a caller-paid scalar
observer to this same route; it grants no profile, Task, source or payment.

MOR requires `bucket=1`, `file.format=parquet`,
`file.compression=uncompressed`, `write-only=true` and
`merge-engine=deduplicate`. Its only optional option pair is one BIGINT
`sequence.field` plus explicit `sequence.field.sort-order=ascending|descending`.
Typed partition constants come from manifest BinaryRows and merge separately by
typed group. The current physical gate still requires stored original partition
fields; omitted stored partitions are unsupported. Selected columns are flat
BOOLEAN/INT/BIGINT/STRING, with one non-null INT key after partition-key trimming.
A NULL user-sequence value refuses Query.

Every file binds its captured ORIGINAL Schema by ID. Existing field-ID planning
admits only identity/rename/reorder/drop, INT-to-BIGINT, the sufficient missing-ID
nullable rule and partition constants. A missing physical column declared by
that original Schema is not a nullable missing-ID mapping. Ordinary original
ID/name/type/nullability and all three hidden key/sequence/RowKind fields are
validated exactly; there is no name fallback or general schema-history claim.
All four physical RowKinds and signed internal sequence participate before SQL.

The standard-DV branch instead requires the exact seven-option profile:
`bucket=1`, `deletion-vectors.enabled=true`, `file.compression=uncompressed`,
`file.format=parquet`, `lookup-compact=radical`, `lookup-wait=true` and
`merge-engine=deduplicate`. It is unpartitioned, uses internal sequence only,
requires same-original-Schema files and refuses every active L0. Other merge
engines, bucket modes, options, logical types, casts and DV encodings refuse.

| PK axis | Current finite ceiling |
| --- | --- |
| Selected data files / logical columns | 16 / 32 |
| Physical fields | Exact original logical fields + three hidden fields, at most35 |
| Original logical field name | 255 B |
| Physical field name | 260 B; the hidden key name adds `_KEY_` to the original key name |
| Relative data path | 4 KiB |
| Raw physical versions across all files in one scan | 16,384, including versions later masked/retracted |
| Original-source / normalized logical value bytes | 16 MiB each; separate counters |
| One row / one string | 2 MiB / 64 KiB |
| Execution work across mapping, copy, all groups, merge and output | 192 Mi steps per scan; never reset per file/group |
| Logical output batch | At most256 rows |
| DV payloads / ranges / selected frame | 16 / 16 / 65,559 B |
| DV row-ID domain | Actual per-file EOF, within16,384 rows |

Logical value bytes count NULL as zero, BOOLEAN as one byte, INT as four,
BIGINT as eight and STRING by its UTF-8 byte length. These counters do not
measure container capacity, offsets/null buffers, controls, requested Layout or
allocator/RSS usage; original P/W separately covers those actual requests.

All metadata, checked Parquet footer/page/codec, read-byte and file-extent limits
also apply. The original128 held-member/133 input-FD budget includes metadata,
data and DV together; the listed maxima are not independent extra headroom.
The table compression option does not widen the checked physical codec profile.
The pure recipe's128 Mi work cap and original-Open compatibility/grouping192 Mi
cap remain separate bounded phases; `working_storage_bytes()` and the original
Open account prepay their actual declared requests, not an arbitrary RSS margin.

Each fresh scan reads/validates every selected physical file through actual EOF,
reads every DV payload version byte (also for an empty payload), and validates
selected prefix/body/CRC/Bitmap32/cardinality against that EOF. KnownAbsent,
complete empty index, empty payload and known-unmapped range remain distinct.
Only after DV and complete merge does the cache expose logical rows to SQL
filter/projection/LIMIT. COUNT runs the real source; there is no Stats answer.
A late physical/DV/schema/source failure discards the whole result.

Original planning P and execution W come from the actual central Task/pool.
Cache/state/decoder/output/error constructors and raw value/null/offset/slice
aliases retain their original leases; the value-only schema owner survives the
shared encoder, including empty/failure/unwind. No readable source, Job, Task or
runtime enters durable values. Stop/drain/table activity, original Required
final verification, completion and actual account-zero remain separate gates.
Source-derived quotes and source code are not allocator/backend/native proof.

### Historical shared-source checkpoint at171b9dab

The following results and pending gates describe that earlier checkpoint;
the latest ordinary results are recorded in the current verification above.

Frontend build/tests and plugin checks pass on the current shared-source
integration checkpoint. At `171b9dab`, standalone native units pass88 default/89
test-support, both all-target strict modes pass, and the complete in-process
Paimon Worker namespace passes42 with2 ignored/138 filtered. These remain separate
from a fresh ordinary no-test-support Worker binary and native qualification.
Native89 and Worker24 are predecessor private-frozen component results. The predecessor's frozen PK validation tree passed 163 no-default and 183
metadata-zstd leaf units plus both all-target Clippy modes with warnings denied.
Those current leaf-source results qualify its leaf component, not this changed
normal entry; the pure #806 cohort keeps its independent binding.
Fresh ordinary Worker, actual confined Worker and paired App Query/FD/cancel/
recovery/Quit plus append/Parquet regressions remain required. The
[source-bound record](../../../../docs/research/paimon-production-pk-query-verification-20261027.md)
keeps those statuses separate. The current local merge integrates shared
#798/#802 and the Paimon caller updates: shared payload conversion, absent or
explicitly refused unaudited QueryCatalog, and `bind_current_source` before
Query binding. The matcher compares the fresh grant with the original reference,
form, selected metadata and held root-FD device/inode; it creates no FD or credit.
Current Job/Task/account and final Required fences remain independent duties.
That shared-interface adaptation alone supplies no Paimon catalog or local
row capability. The later ordinary Preview wiring and its current Rust/confined
results and later finite paired-native acceptance are described below.

## Verification and remaining gates

The following results belong to the earlier append sources/cohorts. Their MOR/DV
refusal observations describe those earlier entry points, not the implemented
normal PK route above. They do not qualify this branch's changed ordinary build.

The exact command logs, source hashes, actual compiler artifacts and external
lock-record comparisons are retained in these execution records:

- `/private/tmp/prisena-paimon-query-only-bef__krm/results.json`: native package
  53 default / 54 test-support tests and strict checks, before the expanded
  qualification below.
- `/private/tmp/prisena-paimon-query-host-validation-20261026-bzqfqz0h/summary.json`:
  9 actual Query tests, 14 selected Paimon Host tests plus 2 explicit ignores,
  and 48 full selected Worker tests plus 8 explicit ignores; strict Clippy,
  formatting and diff checks. All 718 external lock records are unchanged.

Actual Host tests cover official append/empty/partitioned fixtures, reordered
field IDs, extrema/null/duplicates, manifest partition authority, fresh scans,
COUNT/filter/LIMIT/self-join, both metrics modes, held-batch cancellation and
recovery, post-EOF source change, replacement/link refusal and MOR/DV refusal.
They observe central Task/runtime/pool retirement, source P/W return and real
terminal Job account-zero. The conformance test retains exact callable-operation
coverage and now executes `paimon.query` against its real semantic fixture.

The expanded source/constructor qualification passes 56/57 native tests and
both strict modes, 51 selected Worker tests (8 explicit ignores), 10 SDK source
fences and the old native listing caller. Fresh scoped requested-Layout and
actual kernel FD witnesses, owning physical-error/account-zero recovery and
precise measurement limits are recorded in the component verification above.

The later `ed2a1203` source runs the ignored confined Query test explicitly and
passes actual source-bound paired native Open/Query, plan/profile, cancellation/
recovery, source-change refusal, last-Run FD release and Quit during execution.
Its separate record binds the actual Host/Worker/C cohort. Release distribution,
blocked-I/O cancellation, Preview, PK/MOR/DV and admitted evolution remain
separate or unfinished gates. Historical metadata acceptance is not row
acceptance. No browser mock is used to claim native integration.


## Historical private Preview actual-Job source checkpoint

The following paragraphs describe the fixed `851fa46b` predecessor, not the
ordinary wiring candidate below. Its results do not transfer to changed sources.

A `test-support`-only Rust factory/manifest adds one Preview LiveRead to the
same generated Paimon wrapper, ordinary Open/classifier and funded Query source.
The ordinary declaration and `create` still expose no Preview/Some profile.
Caller-paid Weak Task/pool and actual account observations grant no issuer or
source authority. The Host tests submit real Open/Preview Jobs, decode RowsFrame,
claim/ack, check real source-account retirement and encoded-memory release, and
release real held descriptors. No member ID, context, Task or ledger is invented.
Their1GiB/active1, one-thread/partition, batch256 profile is a test strategy only;
it selects no production M/K and proves no allocator/backend bound.

The pure schema/window encoding quote and allocation-free scope bind now happen
before source execution. EOF supplies measured logical total, then checks the
completed quote fits that frozen source price before real original-W admission.
Both append and PK reuse the original ReadScope/Fn4 and full EOF/Required gates;
PK DV/mapping/merge completes before any logical output. Durable encoded bytes
remain on the actual nominal result receiver, separate from original source P/W.

All new code/tests are UNCOMPILED/UNRUN. The private static manifest is not a
shipping declaration and does not qualify ordinary Preview, Rows, Native/App,
M/K, requested Layout or the selected backend. Current-source unit/strict,
actual-Job success/failure/cancel/ownership, closed Worker and native Preview
acceptance plus a reviewed production profile/declaration remain required.
The later private `e27d15cc` actual results and the narrow `8ca9ccc` test repair
are recorded separately in the [production verification record](../../../../docs/research/paimon-production-pk-query-verification-20261027.md#private-preview-current-job-checkpoint--2026-10-27);
its private policy does not qualify the ordinary candidate.


## Qualified finite local Preview operational profile

The ordinary declaration selects `paimon.preview` as LiveRead and the
same compiled callback/source as Query. The held-footer read
(`paimon.physical`) uses the same profile; it is not part of this
qualification. Rust-only test observations use the
ordinary generated manifest/factory; no alternate profile, source or issuer is
selected. The finite operational resource ceiling is 512 MiB with one active local
Preview, one executor thread/partition and batch256, without spill. This is an
operational admission policy, not measured usage or a requested-Layout proof.
The source-derived overlapping P/W/collector/encoding quote, paid-family
disposition, actual System/std-lock/C26 cohort, ordinary confined and paired
native checks qualify this finite local profile at4719. The framework setup,
original Open/Session bill and durable result receiver remain their existing
responsibilities;512 MiB is not a whole-process or allocator-overhead/RSS bound.
ADR-0214 and the plan own this per-plugin operational adoption; ADR-0206's
historical Proposed body/status remain unchanged.

Only genuine retained row admission with 1–16 Boolean/INT/BIGINT/STRING columns
and nonempty names ≤255 UTF-8 bytes without control characters offers a standard
Rows action, with at least one non-partition physical column. All-partition
schemas keep metadata and do not advertise Rows, including genuine no-Snapshot
empty tables. Query's 32-column profile grants no Preview widening; unsupported
schemas remain inspectable metadata and retain their separate Query admission.
Open still reports logical row count as unmeasured. Preview reads complete source
EOF and all PK merge/DV semantics before window encoding, preserves original
P/W through last raw aliases, verifies Required/quiescence and returns only the
nominal encoded owner. Runtime join/account-zero and durable payload claim/ack
remain independent actual-Job gates. The [finite native record](../../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
binds the exact4719 App/Worker and completed local scope. It excludes unlisted
profiles, RSS, blocked-I/O/CPU-decoder/GUI Preview-cancel and OS26 runtime claims.
