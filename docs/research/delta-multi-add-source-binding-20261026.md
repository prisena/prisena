# Delta multi-Add original-source handoff — source checkpoint

A subsequent [contiguous-JSON source checkpoint](delta-json-tail-source-binding-20261026.md)
extends private construction to the unchanged64-log ordinary leaf cap and real
original Add version/physical-line origins. That new source is uncompiled and
does not relabel this earlier V0-only report or its fixed source binding.

Base35dc969e2ce3a521b543ed9561ac8a1b42e5157d. This candidate is uncompiled;
no new Rust, Host, independent harness or native acceptance is claimed. The
pull-request record owns actual checks and final exact-source review.

The finite input is one genuine held Version0 JSON log (<=32KiB), no base
checkpoint,0..16 active Adds, one Protocol/Metadata, optional CommitInfo,
<=16 flat boolean/integer/long/string/binary fields and <=1 nullable String
partition. Existing path/source/NoDV/closed-schema guards stay in force.
Remaining DV, mapping, checkpoints, broader evolution/partition and native
adoption are separate work, not dropped from the approved read-only goal.

## Original input and identity

The existing leaf decodes each original log path once and holds the complete
Add closure. The constructor still uses that immutable original capture, exact
census and original Task/P/C. A shallow borrowed path/tags view checks the
original spelling against the leaf path using one allocation-free percent-byte
equality comparison. This is not path validation or another replay: malformed
escapes/UTF-8/path authority were already admitted by the unchanged leaf. The
fixed16-slot array rejects duplicate, absent and foreign Add paths, independent
of log versus leaf ordering. Tags missing/null,{},values and nullable values
remain identical to the official Action oracle. Escaped JSON paths may allocate
a Cow String; the sum of all decoded tokens is bounded by the held log length
and is a separate prior-C term. Existing parser Vec scratch stays separate.

Core creates compact IDs from its replay-selected list, not original log order
(scan/mod.rs replay_files/to_partitioned_file). The existing FileSource request
now lends that exact official list before it moves into the FSC. Native builds
an immutable inline [Option<held index>;16] in the already-prepaid actual
CheckedFileSource Arc, matching path/size and unique canonical decimal IDs.
No heap map, second path, bool certificate, credential, new Task or pool is
created. Every candidate FSC/open validates the original association; the helper
binds that actual held index and the original covered member. A foreign compact
String alone never selects a member. The batch token additionally requires its
same live original payment, dictionary-buffer identity, same source dictionary
value and sliced-row bound. Rebatch/copy refusal beneath Delta stays unchanged. The current native provider
reports all filters Unsupported and requires the fixed core NoPredicate family.
User WHERE clauses execute as engine residuals, so this caller does not exercise
replay subset pruning or compact-ID renumbering. The existing EmptyExec
identity admission stays restricted to the genuine original zero-Add seed;
no untested nonempty-seed empty-plan family is added.

## Source payment changes

| Actual request family | Original owner and bound |
| --- | --- |
| Typed Add/map/String/row Scalar and primitive/variable seed payload | Original C's unchanged seven-term source formula already has actual A and total input extents; direct wrapper admits the finite0..16 domain. |
| PercentEncode::to_string per Add | For A>1, sum of each selected min-cap8 old/new history <=16*A+12*sum(decoded path bytes); the one-Add branch keeps its prior envelope. |
| Escaped raw JSON path String | Separate C log-byte term; no term for a genuine no-Add recipe. |
| Canonical type/validation/5-Scalar cap4→8 | A separate paid row family for every original Add. |
| Arrow create_many fields, nested StructArray columns and two MapBuilder finishes | Exactly one complete seed batch if A>0, independently of its A-row payload; zero if A=0. |
| ScanFile visitor's raw partition map | A independent minimum HashMap bodies, plus original total key/value Strings; one aggregated map minimum cannot pay these. |
| Official temporary dictionary file_value before clone into PF | Native metadata P separately pays its real key DataType Box, ScalarValue Box and compact ID String; the existing term covers the clone and one-element Vec. |
| Debug-only file-group ownership check | A separate growing HashMap<String,usize> and two full original Path String requests per file; native debug quote includes it, release excludes the uncompiled block. |
| DF file planner/future/boxed stream/PF/morsel and queue backing | Native metadata P explicitly includes per-file control multiplicity and A-entry queue bounds. Legacy calculators are unchanged. |
| Native file source / immutable association | Actual typed Arc Layout, already prior-reserved on the original P; the new array has no secondary request. |
| Native terminal error | A separate actual FileErrorPayment Arc/first-error Box lease before each file's SDK/helper prefix, replacing one error owner shared by a multi-file opener. |
| Reader factory iterator, selected columns, compact ID / output buffers | Existing actual typed iterator + actual ID length debit the same original W; helper raw/scratch and every native forwarded/projected alias keep their original owners. |

The fixed P48MiB/native-prefix8MiB/per-sourceW96MiB/read4/8/12MiB ceilings,
helper64MiB local bound and sixteen real handoff caps are not increased. Every
actual reserve can refuse; ceilings do not replace missing terms. SDK stream
controls use the actual larger FileFactory closure Layout. The source-free
planning/result owner, one-use prepaid final future, stop/join/final Required,
first typed cause and last alias payment remain unchanged. No source file or
metadata is reopened to manufacture authority or cardinality.

## Written coverage, not executed evidence

Native units use real leaf replay and the independent official Action decoder
as an oracle for2/3/16 Adds in reversed log/path order, all five tags states,
missing/foreign/repeated paths, canonical0..15 IDs and malformed-ID refusal.
A separate arithmetic unit distinguishes A row families from one Arrow finish
and rejects seventeen Adds; these source units are not allocation qualification.

Two ordinary Host exact-child families create three actual Parquet files with
37/513/1025 distinct values and real37/128/257 Row Group geometry. The V0 paths
are percent-encoded and deliberately unsorted; partition values differ and Add
stats deliberately lie. Actual default8192/auto Query Jobs check complete
COUNT/SUM, an ordered window across files, repeated queries and each partition
filter and an all-rows-excluded residual COUNT0. These predicates exercise actual
engine filtering/partition values, not replay pruning/ID renumbering; the original
z,a,m log is also leaf-sorted before typed seed construction. They then mutate
only one real file,
require sourceChanged, restore identical bytes with a new real mtime, require
the old Session to remain stale, and recover only through a new Open/revision.
All results are acknowledged. A caller-paid observer borrows the actual current
query_job witness, aliases only its existing account and retains Task/result
Weak observations. Each completed set must reach reserved0/retired and both
Weak0; all held file descriptors must close while the Host stays alive. It
constructs no replacement account/Task and grants no authority. Both families
and every new unit are UNRUN.

Original archives/manifests/licenses, source allowlists, multipart213, global
Scalar<=8 predicate, accepted ADR bodies, dependency graph and old execution
records are preserved. Inventory/exact patch are regenerated from the immutable
published archive. Source/cohort, both independent core modes, actual normal/
test-support callers, strict/full application and fresh native adoption remain
real verification work. Production remains metadata-only with None profiles;
this source checkpoint does not qualify full P4, Some or Rows.
