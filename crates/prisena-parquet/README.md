# Parquet evidence and capture ownership

This shell-free leaf owns footer/schema/Row Group/Column Chunk/Page evidence,
bounded capture and read-only Parquet helpers. It knows no Connection, HDFS,
Host, vault, Job runtime or DataFusion Task owner. The native Parquet plugin
composes source authority and the original operation lifetime.

The ordinary Local/S3 capture route and `ParquetOpenBudget` remain unchanged.
`subject_retained_bytes` defaults to192MiB. Its existing retained-byte measure is
footer bytes plus serialized arena/path/control evidence for Session admission;
it is **not** a census of actual requested heap Layouts and cannot pay a new
source's materializer after construction. An original HDFS Job's128MiB resource
ceiling is separate: a192MiB semantic capture policy grants no extra resource
allowance, and an actual original-account refusal must remain a limit.

## Original-funded capture (candidate source integration)

The additive, default-off `funded-capture` feature exposes the source-neutral
`capture_funding::ParquetCaptureFunding` trait. Its native implementation must
use the actual original source/Open execution owner and authenticated disjoint
Format share. It supplies a move-only loan for each `reserve_working(Layout)`
and `reserve_retained(Layout)`, with `check_live` from that same original scope.
It creates no account, Task, CaptureRuntime, source grant, metadata admission or
new resource allowance. Query, Local, S3 and captured-copy owners are not
substitutes for a native HDFS Open owner.

The private allocation journal prepays named Vec/String requests and its own
loan-vector backing before construction. Growth keeps the old backing loan
until successful reallocation actually returns. Its bounded string writer cannot
grow beyond the prior-paid extent. The error constructor uses explicit field
order so actual values are destroyed before their original loans. The private
strong-Arc keeper uses `Arc::into_inner` on last Drop: actual Arc backing is freed
before the extracted value and its loans drop. No Weak or raw Arc is exported;
forgetting a returned keeper retains its actual value and original loans.
`capture_funding::capture_from_random_access` now connects them: prior-paid
footer working storage, same-footer inspection preflight, named metadata
constructor Layouts, Row Group/Column Chunk/Page arenas, Overview/schema labels
and the covered Subject. It creates no Task, runtime or account. The native
source/caller qualification and application registration remain separate gates.

The generic keeper is leaf-private. `FundedParquetSubject` exposes only borrowed
plain evidence and a schema-node view; it has no Deref, legacy-subject conversion,
raw metadata/Schema/Field Arc or reader getter. Its `page_warnings(row, column)`
borrows the exact already captured warning window from that same canonical
owner after source retirement. It does no source I/O, lazy fold, copy or new
debit against the expired Open. Native presentation pays its own current copies.
Existing raw
exports include `random_access_async_file_reader`'s metadata clones and
`parquet_arrow_schema`. Simply putting a loan beside the legacy Subject cannot
fund those last aliases. The native path needs an actual owning view/canonical
alias keeper through the final raw consumer; source stop, task completion and
Job acknowledgement do not prove value retirement.

The candidate materializer plan includes private SchemaElement scratch,
Type/descriptor Arcs and paths, Row Group/Column vectors, KV/owned text,
statistics/Bytes controls, histograms, Geo allocations and error/temporary
workspace before the fixed default-options constructor runs. Duplicate/unknown,
crypto, external-file and incoherent column-list profiles are refused by the
allocation-counter entrance. The decoder receives the SAME immutable footer.
Ordinary footer protocol counts, serialized bytes and post-construction
`ParquetMetaData::memory_size` remain insufficient as payment.

The error workspace is a conservative source-derived candidate upper:398114
bytes sum the inventoried selected59.3 constructor-source prefixes, rather than
a measured heap peak. The bound also accounts for up to3dynamic format fields,
UTF8 Debug escaping and selected String old/new reallocation overlap. This source
argument and the complete pin/feature/caller cohort require independent review
and binding before native adoption. No successful unit test alone qualifies it.

Every named arena Vec/String is admitted before allocation. Dynamic Vec growth
keeps the old backing paid until successful reallocation returns, then releases
that same old loan. The funded Page path moves the exact original immutable range `Bytes` into
its1MiB cache. Old and new original owners overlap only until replacement; no
`BytesMut` cache copy or continuation allocation occurs under its guarded64KiB
header policy. Header parser scratch is separately prior-paid. Source-read
counting runs inline in the already quoted capture future and creates no second
boxed future. The ordinary Local/S3 range and counting implementations are unchanged. Its warning set uses allocation-
free comparison and the unchanged16-warning bound. Optional Offset Index contents
are explicitly not captured by this candidate profile; declared locations and
Page row-range shortfalls remain visible evidence. Existing Local/S3 behavior
and their optional-index route are unchanged.

The native `hdfs-funded-capture` candidate maps to the actual sealed Runtime
HdfsExecutionHandle and owned HdfsControlLoan, with no Query/local/S3 account
substitute. Its helper verifies original input identity, consumes the SDK range
channel, uses only the original synchronous blocking producer, and checks real
Reader/Host completion and range-alias retirement before returning a snapshot.
This is a helper, not an admitted application Open entry. The existing native
Open caller still constructs Arrow schema/Document/Session through legacy APIs;
that additional prior-funded schema/raw-alias/current-result path, complete
task/queue/caller quote, schema-v12/backend registration and actual end-to-end
native acceptance remain unfinished. This feature grants no source authority or
positive qualification and does not enable HDFS file Open.

## Schema geometry prerequisite

`funded-capture` selects the admission leaf's additive `metadata-admission`
feature. `preflight_footer_schema` uses the existing Compact walker plus a fixed
33-frame tracker to check one coherent flattened schema, child sums/orphans,
non-root repetition, primitive child/type coherence and at most32 path levels.
It returns node/leaf/child-slot/name and leaf-path byte counts without allocating
heap. Semantic schema depth is independent of Compact wire depth.

This remains a prerequisite, not metadata materializer admission. The original
protocol-only and physical entry points use no schema tracker and retain their
existing behavior. See the [admission guide](../prisena-parquet-admission/README.md)
for its separate profiles, bounds, physical readers and source qualifications.

The separate inspection entrance narrows its64MiB footer,8192nonroot schema,
16384Row Group and262144Column Chunk ceilings to the actual existing Open
policy. Row/value counts remain declarations bounded by signed64-bit protocol,
not a new row materializer. The original neutral table profile remains256KiB/
32Row Groups/16384declared rows. Actual original128MiB resource refusal remains
independent from the192MiB semantic subject policy.

## Current-funded pure Quick Look

`FundedParquetSubject::funded_quick_look` is a named pure projection over the
capture's private Subject. It exports no raw Subject, metadata/Schema/Field Arc,
reader or generic materializer callback. The source-neutral
`QuickLookProjectionFunding` must be backed by the actual current projection
callback in the native caller; it creates no account or source grant. Leaf
rows/heads/cells/layout/notes are paid before the fixed ordinary constructor.
Wire filter/finish constructors are separately prepaid against that same current
payer before each phase. The opaque account keeps both journals through model
free, including the layout moved from the leaf; output encoding has an independent
current payment. This does not qualify an HDFS Source/profile or native Reader.

The named inventories bind to the selected Rust1.98.1 String/RawVec, stable-sort,
`str::to_lowercase`, Zip/SourceIter and SpecInPlaceCollect sources. Existing
same-item Vec backing is reused without a second payment; Sigma's contextual
lowercase changes text, while both forms have the same UTF-8 width. Matching
still invokes the unchanged ordinary method. Source allocator and exact ordinary
model oracles cover these components; actual caller/transport/source/native
qualification remains independent.
