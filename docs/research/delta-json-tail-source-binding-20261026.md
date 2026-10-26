# Delta contiguous JSON source binding — source implementation, acceptance pending

Base `08ec33c07b296afa11705553fd9ff605d4929196`. This new source checkpoint is
UNCOMPILED/UNRUN. It extends the private checked constructor used by the genuine
ordinary Query test assembly; the product factory still selects metadata-only
source policy and every declared live row profile stays None. Prior V0 proof,
constructor/cohort/native records retain their original source/scope bindings.
No new dependency, pin, allowlist, source/remote permission or row activation
is supplied. Full P4, checkpoints, DV, mapping and schema evolution remain work.

## Source contract and current state

The ordinary leaf's existing max_commits is64. The new private profile admits
1..64 contiguous JSON commits0..=selected Version (therefore Version0..63),
no base checkpoint,32KiB aggregate raw logs,8KiB schemaString,0..16 final active
Adds,1..16 flat scalar fields and at most one nullable String partition. The
legacy generic128-member calculator and all leaf/source limits are unchanged.
The64 bound is a finite implementation slice, not completed support for all
daily tables. Long/checkpoint-dependent histories remain unadmitted here.

Before C, borrowed checks verify exact complete-JSON coverage/tail, ascending
history/captured log identities, canonical20-digit JSON names, actual per-log
and aggregate action census, and original active Add provenance. V0 supplies
one Protocol/Metadata. Later Add/Remove/optional CommitInfo and same-Protocol/
same-schemaString+table-ID+partition-list Metadata updates are admitted. Every
recorded schema/protocol change must equal the current value. Current Metadata
name/description/time and selected Version remain source values. Txn/CDC/domain,
DV (including captured replay's DV flag), mapping/evolution remain outside the
profile. No new semantic replay or arbitrary public DTO is a source grant.

The existing leaf already reconciles every original Add/Remove. The official
seed receives exactly the final active inventory plus current Protocol/Metadata.
All required logs, including Remove-only/final-no-Add logs, remain genuine held
source members. Only final active data members acquire row source roles; an
old removed file may be absent. Source revisions, actual current Job/Task,
original Session admission and final Required fences remain unchanged.

## Original Add, original tags, physical line

Each active Add carries Json{version,line} and added_version from real leaf
replay. Physical NDJSON line numbers are one-based and include blank lines.
The constructor independently verifies every original held log's captured bytes
and witness, then lends a borrowed log-by-index callback. For each final Add,
it selects that original version and physical line, parses only a shallow
borrowed path/tags-presence view and compares BOTH the raw logical identity
and once-decoded held path. It does not use the last log or only a matching path
from a different Version. A Remove/re-add of the same path thus keeps the new
Add's own tags declaration; missing/null remains None and{} stays Some(empty).
Actual tag/null values remain the immutable leaf values and match the original
official Action decoder oracle. Unknown fields/CommitInfo are IgnoredAny;
there is no Action/CommitInfo tree materialization in the native constructor.

A V0 conversion-unit wrapper remains test-only and compares supplied bytes to
the actual captured original before lending them; it cannot use an alternate
raw payload to manufacture a tags census. The normal private constructor lends
only held members and rechecks the same borrowed profile before original C.

## Actual selected recipe and source-derived invoice

The original constructor P precedes every input/URL/recipe/provider copy. The
native build creates one exact-capacity Vec of N ParsedLogPaths, with each
member's original path, witness length and checked mtime. It duplicates only
that Vec's true latest member for latest_commit_file and passes the real leaf
Version to LogSegment and Snapshot. The existing official core reparses the
same members and validates contiguity/identity again. No log is reopened, no
FileIO/default Engine/runtime is created and no fake Query Task pays this work.
Current source checkpoints stay original-paid and sequential, including each
native member/provenance step; their SDK Required work keeps its separate
actual held-input-derived source payment and original first-error owner.

ReconciledInputLayout now derives N recipe members, sum of actual relative
path lengths and aggregate original JSON bytes. Active Add/current Metadata
string/map dimensions remain actual retained values. Only the two existing
ADDED/allowlisted native layout files change. The public seven-term constructor
body and legacy metadata calculators remain unchanged; global Scalar<=8 stays
false. The new source terms are explicit:

| Request family | Original C term |
| --- | --- |
| Native original commit Vec and core listed clone |2 exact N*Layout<ParsedLogPath> |
| Native member URL serialization |N independent selected Vec growth histories |
| Member URL String clones |2N+3: native latest1, core listed N+1, reparse FileMeta N+1 |
| Filename+extension String payload sets |3N+3: original N, latest1, listed N+1, reparse N+1 |
| Parsed suffix Vecs |2N+1 independent selected min-cap histories |
| Root/log-root/table identity work |Existing canonical root, two log-root serializations, core log-root clone and two root clones, unchanged |
| Selected original Add-line parser scratch |For A>0,16*A+4*aggregate log bytes bounds separate min-cap8/geometric request histories; selected original lines are disjoint and their lengths sum no higher than captured bytes |
| Escaped original path Cow Strings |Separate aggregate original log-byte bound; zero when A=0 |

For N=1, recipe arithmetic reduces to the earlier5 URL clones/6 filename sets/
3 suffix Vecs/2 one-member Vecs. This coincidence is not full qualification;
the actual locked native call tree and artifacts still require independent
source/requested-Layout/C gates. First native/SDK/kernel recipe/provenance
errors retain the original payment; the static first-error string maximum and
actual Box families remain separately paid. No term borrows unused URL/Vec
capacity or uses a fixture cap as a constructor allowance.

Native per-file FileBindings, actual original compact-ID association, per-file
first-error owners, Arrow seed/batch/partition copies and forwarded buffer alias
payments are unchanged. Core filters remain NoPredicate/Unsupported; SQL WHERE
is an engine residual. No pruning/subset/renumber claim is made. EmptyExec still
requires the genuine original zero-Add seed, including a real Version>0 whose
last original Remove emptied the table. Operational P48MiB/native-prefix8MiB/
per-sourceW96MiB/read4/8/12MiB/helper64MiB caps do not increase or replace bills;
actual capacity and repeated Required work can still refuse.

## Prepared tests and explicit non-results

Six new conversion/source-arithmetic functions use real bounded leaf replay
and an independent official Action decoder: V0→V1 Add→V2 Remove with a current
Metadata name update; an earlier Add selected by true physical line after blank
lines; Remove/re-add with all None/null/empty/value/nullable tags states; final
CommitInfo-only logs preserving multiple older Add origins; genuine empty
Version>0;64 logs and exact32KiB/one-more/gap bounds; foreign held bytes/origins/
paths and schema/protocol drift; N-derived recipe and separate parser scratch.
Fixtures/oracles are caller-owned. These units are not source/row authority or
total-C allocation observations.

Three real ordinary Host child families write actual Parquet files with37/513/
1025 independent row values and37/128/257 Row Group geometry, using the existing
generated wrapper and actual submitted Query witness/Task/account. They open
real V0, append V1 Add/current Metadata, append V2 Remove, verify repeated COUNT/
SUM and cross-file ordered windows, and keep older fixed Snapshots unchanged
when newer discovery appears. Only the relevant final active files are held;
a removed data file can be deleted without changing the current Snapshot.
Engine-residual filtering is labeled as such and false Add Stats cannot answer
COUNT. Every Result is acknowledged. Each of3 required logs and2 final active
files is independently changed, must cause sourceChanged, stays stale after
same-byte restoration/new mtime, then recovers only via new Open/revision.
A missing middle log refuses instead of selecting an older readable Version.
Actual source FDs, original account reservation/retirement and Task/result Weak
owners must drain while Host remains live.

All9 new Rust test functions are UNCOMPILED/UNRUN at this source checkpoint.
No source/cohort/locked independent/strict/native result is relabelled. Exact
archive/inventory/source gates, independent default/checked modes and strict,
actual native caller C/P/W/error/alias qualification, full repository/selection/
wire/registration/regression and fresh paired confined/native acceptance remain
required before row adoption. This packet is one finite source implementation
within the approved read-only migration, not completed Delta P4 or P8.


## Locked-kernel recipe diagnostic clarification

The actual application lock selects `buoyant_kernel0.28.1` (registry checksum
`6605210c22aaa8b9c5496548a860f43e6d0d27f8c153837d5e27739b4664c524`).
Its `validate_end_version` constructs `Error::generic("No files in log segment")`
eagerly through `ok_or`, even for a genuine successful recipe. Native and the
core revalidation each request that23-byte String. The same recipe-family
component now states its source bound explicitly as `max(47,2*23)=47`: the
47-byte non-commit failure occurs before the eager-success branch, while the
actual held contiguous JSON family reaches the latter twice and cannot become
a non-commit member during core revalidation. The actual Error Box has its
separate existing Layout term. No constructor amount, policy limit or legacy
calculator changes; unrelated spare capacity supplies no part of this bound.

An initial independent N-tail source review consulted the wrong cached kernel
version. Its original report is preserved; a new audit reread the actual locked
0.28.1 path/LogSegment/list files against their immutable archive. The N-member
Vec/URL/filename/suffix counts are unchanged. Its newer latest/CRC validation
adds no successful request for this genuine latest=last and CRC=None family.
This clarification supplies source attribution, not compiler, C/P/W or native
acceptance. All new test functions still await actual execution.


## Follow-up source repair: DataFusion native recipe gate

Independent review found one missed native guard in the original d524 source:
`native_layout_datafusion::native_components` still required exactly one recipe
member. Real multi-log Query planning reaches that getter through
`metadata_planning_parts_for` / `prepay_metadata_scan`, so the earlier tail
source could be refused before the official scan even though the direct and
foreign constructor guards already admitted1..64. The original packet and its
unrun-test status remain historical; no successful runtime claim is retagged.

The narrow follow-up changes this third existing added source file to the SAME
1..64 native range, with0/65 refused. Its DF component formula contains no
recipe-member term and is unchanged; no per-log cost is moved into another fee.
The separate direct C/foreign P/log source invoices still cover their real N
requests. `components_with_classes` and the legacy public `datafusion_components`
interface/guard remain byte-identical. No dependency, pin, manifest, source
allowlist, source authority, policy or ordinary Rows activation changes.

One direct public-getter regression is written for the native Mac ARM cohort:
1/2/64 all return the same six DF source components, and0/65 reject. This tests
the exact previously missed entry, not a surrogate boolean. It constructs no
provider/source/Task. The regression, real ordinary multi-log Host cases and
compiler/artifact/runtime/native gates remain UNRUN for this source repair.
