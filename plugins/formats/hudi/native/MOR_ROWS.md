# Finite MOR snapshot producer — current source candidate

`row_source/mor_scan.rs` implements the W producer over the actual installed
`mor_plan::Plan`, same TaskContext, QueryWorkingOwner and SDK held-member range
facades. The common Query/Preview factory and original-row module are now
integrated source. The historical components03 checkpoint recorded868/0 across
five libraries, including native-plugin211/helper195, with all-target strict03.
The integrated delivery at `83ae34f3` retains source752c's Rust/Worker qualification: 2945 workspace tests (32 ignored), strict and the official gate covering 38 Worker selections plus isolated SDK/native/generator checks (command aggregate 4779 passed; 398 ignored). The752c matched native workflow retains its own source label. The83 frontend role fix separately passes focused97/full2422 tests, build/selection and BrowserMock appearance checks; BrowserMock DuckDB+Parquet actual Source region is-data, Light/Dark/System and400x270, scoped presentation only; viewport/System restored; tab and owned server closed. [The source record](../../../../docs/research/hudi-cow-mor-integration-verification-20261028.md) keeps the213/94 failures and observations under their original labels. This accepts the finite declared v6 COW/MOR subset only; no broader profile, remote/write/Generate or arbitrary alias authority follows.


`start(scope, values, batch_rows, checkpoint, original_w, &actual_task)` verifies
the same actual Task and SDK execution lineage, then creates a paid iterator.
The iterator keeps only a Weak<TaskContext>, no strong runtime/Task. Operational
ReadAllocation/Control stay in the running producer and never enter row owners.
Root's shared Guard still owns stop/drain, blocking final Required verification,
IPC/value retention and actual final account-zero. No raw path, stock reader,
private executor, source grant, new pool or independent allowance is introduced.

## No prefix rows before the complete merge

1. All log extents are actual installed observed member lengths: at most64 logs,
   8MiB each/16MiB total. Each complete Vec is reserved from original W before
   allocation. Only successful exact SDK Data reads, in <=64KiB requests, fill
   it. A failed/partial read never supplies a Whole Frame. SDK bytes/error
   accounting remains authoritative and is not reset or inferred from extents.
2. The whole framer revalidates every byte extent through EOF. Every frame,
   header/value range, kind, captured prefix and footer/trailer byte is compared
   with that SAME original P OwnedMetadata. Eligible block locations, partition/
   group source association and original schema/instant ranges must match Plan.
   Each eligible operation/kind pair is checked through Plan's closed matrix,
   and its original completed JSON member must still correspond to that actual
   instant in the captured canonical timeline and retained metadata. This
   rebinds the exact frozen P completion/skip decisions; it does not run a
   second timeline/JSON parser or treat metadata as delivered body bytes.
3. Only type5/type1 with the closed header profile survives, including future/
   pending blocks. Every type5 gets the complete PAR1 envelope check. Every type1
   gets the actual Delete3 datum validation, including noneligible blocks; only
   Plan-eligible events can affect output. Null/empty identities and Null typed
   ordering refuse. Integer0 remains distinct from genuine Long0. Other block
   kinds, unknown content versions/Kryo and unsupported wrappers refuse.
4. Every base and eligible type5 content is freshly prepared with actual held
   ranges, explicit Hudi GZIP/type/footer options and ALL physical leaves. No
   projection can bypass full schema/topology/pages/value checks. Complete
   physical readers must reach EOF. Actual decoded rows/batches are bounded
   globally; schema must equal original P Values. The reviewed alias bridge
   attaches each original PhysicalBatchLease and real W before storage. Returned
   batches reuse the same original P SchemaRef; bare schema ownership still
   requires the canonical retained-value-owner contract.
5. Only after all sources/body/checked data succeed, one input-wide identity
   visit uses the installed profile (longField or ts as actual Int64). Typed
   Delete refs borrow the genuine whole-log buffers. One `visit_changes` validates
   all base/log keys, duplicate changes, partition/file-group conflicts and full
   replay before any selected address escapes. Log block/record order is kept.
   A sole eligible dedicated Delete suppresses matching BASE, with no fake
   ordering or deleted boolean. Unknown-key deletes emit no row. All borrowed
   refs and whole logs die before moving the owning Snapshot out of the stack.
6. Output addresses point only to surviving original data `(batch,row)`. The
   separate reviewed `original_row::slice` preserves every column/type/null/value
   and original buffers, attaching exact additional S+B from the same W. There
   is no take, value reconstruction, row synthesis, pre-merge filter or SQL
   projection. Each output has one row and fits every positive requested batch
   size. SQL filters/projection run after this complete selection.

## Exact controls and finite budget composition

`working_control_quote()` uses the ACTUAL `Layout<MorBatches>`, distinct
`Layout<MorPaidError>`, all fixed-capacity staging/retained Vec element types
(including Frame, borrowed identity, address, batch-declaration and leaf slots),
and the published SDK execution-control quote. Native slots/error are reserved
before their actual constructors. The SDK driver term is included once in policy
and is not reserved a second time by the native iterator. Each Vec reserves once,
requires exact actual capacity and refuses growth. Raw log bytes have separate
original W subdivisions. Every source callback overlap uses the actual published
`QueryTableReads::read_storage_bytes(64KiB)` constructor quote.

`working_budget()` composes that exact control quote with16MiB whole logs,
64MiB helper component,8MiB aggregate input alias-constructor upper,8MiB single
output constructor ceiling, one actual callback upper and the public
zero-length read quote as a conservative cached-first-failure upper. The latter
includes an unused zero-buffer owner and is not an invented private failure
Layout. SDK first-failure clones retain the same original grant. This is an explicit
finite GLOBAL W policy ceiling; its addends are not independently guaranteed
live partitions. All real reserves use the SAME original W and enforce sum(live)
with the actual Task pool. Retained physical leases across files may exhaust it.
No promise is made that every component's maximum cross-product can succeed.

The input alias bound debits each complete immutable quote cumulatively: all
input batches coexist. Output8MiB is a PER-ROW S+B refusal, not a cumulative
output-byte cap or a claim that live output ownership is separately limited to
8MiB. Every outstanding row/alias/error consumes its real original W; output
requests are finite through <=4096 selected rows and one shared graph-work
ledger. A slow consumer can cause a normal original-W refusal. Native Boxed
errors use their own actual large Layout; OriginalRow's inline error retains
its own S+B through cause Drop, before the Box payment. Actual checkpoint/source
E is preserved; no output prefix is published if build fails.

One execution's conservative SDK ceilings are exposed separately:

- Metadata <=64 actual physical preparations times `(512KiB footer +12)`.
- Data <=64 times the published32MiB range requested-byte cap, plus16MiB whole
  logs. This intentionally charges the range total as a conservative Data upper;
  it is not a fabricated delivered count.
- Total is the checked sum. Root combines planning/final verification and the
  approved number of scans (e.g. ordinary self-join) into one query-wide SDK
  policy; each file does not get a new query allowance.

Limits are call-wide: <=32 groups,64 logs,128 frames,128 checked batches,4096
actual Data+Delete records,2MiB identity text,256B keys/1024B partitions. Delete
array blocks/text/records/work narrow against remaining global values. Framer
work, frame binding/copy work, bridge/output graph work and input aliases have
shared remaining ledgers. Identity and selector each run once over full input,
under their finite original limits. Failure stops this execution.

The range helper currently exposes no narrowed caller-wide preparation/reader
Work argument. Before each physical source, this producer conservatively debits
BOTH public64Mi work maxima from a finite at-most64-source ledger. That is a
logical-work admission upper, not measured CPU, RSS, elapsed time or successful
rows. Source byte counters are actual SDK facts; timeout/cancel stays the actual
Query/receiver contract. The helper does not publicly expose footer row counts
here; actual decoded totals refuse before native collection/alias publication,
without turning footer declarations into record admission.

## Draft tests and remaining acceptance

The tests reuse original update bases/log and three exact original trips bases
bound by `checks/mor_identity/TRIPS_BASES_PROVENANCE.json`, plus original leaf
03/09 logs. Published Parquet reads are trusted fixture ORACLES only, never a
production fallback. The native final address mapper is checked against original
SQL: physical8→snapshot5 (E/F/G/I/J), full six-field typed user rows, base-only8,
filter-after-delete4→1 for san_francisco, and the independent Alice update/filter
counterexample. Late duplicate/cross-group/foreign-delete addresses, malformed
whole metadata/body/trailer, exact work/control facts, original checkpoint/error
and first fallible native allocation are drafted. Startup close races retain
the actual receiver's original Shared cause before native admission errors.

One test uses a genuinely SDK-minted original W, actual checked owned helper,
reviewed alias bridge and original-row slice over exact trusted bytes; it retains
an empty raw-buffer alias past reader/producer/task Drop and checks final pool
settlement at its last Drop. Its source is explicitly an in-memory component
fixture, not the real native held-source/Some path. No synthetic ledger or fixture
allowance qualifies the production policy. Existing original-row Layout/each
fallible-prefix/retainer/P tests remain required at the combined source.

The original acceptance checklist requires actual source-bound Rust format/test/strict and full
checked-helper modes, all original error/allocator prefixes, actual generated
factory Some Preview/SQL/full-row oracles, no-data typed-empty, COUNT/full-footer
physical corruption, late fail/no-prefix, cancellation and recovery, source
mutation/final Required/FD cleanup, retained last-alias P/W, real account-zero,
blocking/source retirement and spawned Worker termination. These acceptance
gates have source213 scoped Worker/native observations and a narrower94 delta;
current finite source752c runtime and83 frontend/BrowserMock presentation qualification are
recorded separately. Earlier component results
retain their narrower source scope.

A source-review correction preserves leaf policy/compatibility failure classes:
framing/Delete/identity/selection limits remain budget refusals, unsupported
formats/payload wrappers remain unsupported, and genuinely invalid bytes/identity
remain malformed/schema failures. Original-row errors expose only a borrowed
private kind plus static axis, preserving their S+B/payment and original E.
No dynamic cause or permit is extracted. The new enum/actual-zero-work mapping
regressions are included in coherent native-plugin211/0. Later source213
actual Some/account tests pass. Source94 keeps its native delta and failed
strict result. The later source752c runtime and83 frontend/BrowserMock appearance
qualify the finite combined delivery, with distinct original source labels.

The existing spawned COW row harness now registers the ignored child
`hudi_mor_spawned_factory_reads_updates_deletes_full_rows_and_recovers`. It uses
actual generated Open/Preview/Query after Worker confinement with two exact
original ZIPs and their complete 51-member table inventories. Its independent
rowset precedes any natural-order Preview comparison; COUNT/full typed rows,
Alice/filter and typed Delete 8→5, corrupt base/opaque log data, source change,
external hold cancellation/recovery, same-PID FD retirement and correlated
Shutdown/reap are source assertions. Original COW helper bodies remain exact.
A fresh matched Host/Worker feature/build selection, query-test-controls and
`PRISENA_SMOKE_WORKER` plus `PRISENA_HUDI_UPSTREAM_ROOT` are required. This gate
passes1/0 at source213 with the matched selected Worker and independently
checked update/delete/full-row oracles. The actual Some callback gate separately
checks account/Task/pool retirement. Separate source213 App lifecycle and94
native-delta evidence is recorded; neither the component nor spawned checks
alone qualify a combined delivery; source752c actual gates and83
frontend/BrowserMock appearance provide the separate recorded finite qualification.
