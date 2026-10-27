# DuckDB P5 source candidate, 2026-10-27

This is a source checkpoint on the P4 metadata candidate, not row acceptance.
The plugin declaration remains Open + Metadata Preview. Preview, catalog hints
and Query provider modules are compiled only by tests; no production adapter
entry offers them yet. Default Parquet, the engine pins, source lease, native
dependency, confinement and wire shapes are unchanged.

## Source cohorts and stack integration

Historical source/metadata compilation and review below bind the final old
source checkpoint `03c94ec06647be6582de312b07328ca32651b4be`. The current stack
reapplies its complete binary net diff from old P4 `33ed2a43` onto rebased P4
`b99d10013f9dc0068a4c8b913792d0a7118da801`, which includes merged P3 and main's
Hudi metadata changes. All 35 non-Markdown P5 postimages remain byte-identical
to `03c94ec0`; current P4/native build inputs, Hudi compatibility fields and
all existing decision files are preserved. The obsolete callback intermediate
and its proposed ADR are not replayed.

The old source is retained on
`archive/duckdb-rows-pre-main777-20261027`; a complete binary patch and source
hash audit are local under `.scratch/p5-main777-collapse/`. This integration
runs only source, documentation-link and diff checks. It adds no fresh metadata
compiler, Cargo, C++, linked test, application or native qualification. All
remaining execution/adoption gates below still apply to the integrated stack.

## Implemented source

The leaf admits a whole stored base table only when every column has a supported
closed primitive type and no generated expression. Views, generated columns and
unsupported types are refused before native prepare. Ordinary persisted default
values are read without evaluating their default expression. A scan receives
only the Session's native table identity and literal column ordinals. Its fixed,
quoted private SELECT never receives user SQL, predicates or arbitrary paths.
Actual DataFusion projection reaches the leaf, including duplicate/reordered
ordinals and zero columns for COUNT. User SQL remains in shared DataFusion.

Each scan has its own connection, pending streaming result and generation-bound
weak interrupt handle. At most eight scan connections overlap per Database.
Native calls serialize only while they run; no database/native gate remains
held while returning batches or waiting for a consumer. Constructor handles are
written into owned cursor fields before post-call checkpoints, including unwind.
Cleanup destroys chunks/results/statements/connections before their original
source owner. Shared OFD exclusion remains with that original descriptor.

Managed batches use at most 8,192 rows, 1 MiB copied buffers per batch, 4 KiB per
selected cell and one cumulative 16 MiB leaf account per execution. Retained
aliases consume that same capacity. Buffer, Array and UTC timezone controls have
separate strong anchors; retirement checks last strong/weak ownership before
synchronous destruction and original ticket refund. Intrusive weak controls keep
their original node payment until physical last-weak deallocation. Opaque
Schema/Fields/RecordBatch and engine bookkeeping retain the documented framework
boundary; these quotes do not qualify complete native P/W, heap or RSS.

The provider composes the actual Query planning/working owners and the SDK
blocking producer. One original planning allowance covers finite declarations;
128 plan and 128 execution slots refuse before additional construction. Source
stop closes registration, interrupts exact scans and drains actual producers;
final Job and original-descriptor/native source witnesses remain independent of
value retirement. The 30-second scan bound is cooperative, not a hard native
call timeout or a physical-read-volume bound.

Open hints and provider admission share a pure whole-catalog preflight. All
eligible raw schema/table/column components, duplicates, 256 tables, 4,096 columns,
identifier bounds and both 1 MiB raw/encoded hint limits are checked before DTO
construction or Query planning admission. An unrepresentable complete catalog
is refused, never truncated into a false callable subset. The deterministic
first eligible relation is the default; an empty eligible catalog has none.

The selected-table Preview candidate seeks through bounded batches and encodes
only the requested 1–100 row window under the shared 2 MiB frame ceiling. It can
stop on the byte bound without materializing the whole request. Row total stays
unknown unless seeking actually reaches EOF; a past-EOF offset is clamped to
that observed total. The original leaf keeper contains a CaptureReservation,
not a manufactured Query W owner. A separate 32 MiB construction component
covers bounded frame/header overlap under the stated framework boundary. No
source buffer escapes this bytes-only operation; final source/Job fences can
discard a completely encoded frame.

## Canonical value ownership

[Accepted ADR-0222](https://github.com/prisena/prisena/blob/main/docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
and its implementation candidate
[#772](https://github.com/prisena/prisena/pull/772), inspected at
`7e33199cae98cce1378d653250506fdd95348d44`, supply the single
`RetainedValueOwner` / `retained_value_owner` interface. Query retention and
lifecycle sources preserve that interface. The Worker acquires it once and
keeps the same hold through a private closed continuation, so early planning
errors also destroy provider/runtime consumers before final value retirement.
No second public callback, extra allowance or source lifetime extension exists.

The DuckDB registry retains only original value/schema/payment state. Its final
Drop synchronously reaps source Buffer, Array, Field and timezone nodes. The
bounded administrative std Arc shell used by canonical type erasure is prepaid
before construction and has no production Weak/raw escape. Its final allocator
epilogue remains a framework boundary: dropping a lease inside an Arc payload
does not prove the outer Arc allocation has physically freed. The actual Job
zero check runs after the complete owner Drop returns. This source does not
claim full physical-root P/W admission.

An unexpected raw strong/weak alias or
other retirement refusal conservatively retains the **entire** value-only state,
including original planning and construction payments even for an empty schema.
The real Query account therefore stays nonzero and must fault/reap through the
existing runtime fence; a test observer must not create that fault itself.
The Preview's separate defensive refusal also keeps its original keeper and
publishes no frame; it claims no Query-account or process-reap mechanism.
Constructor failure has explicit temporary/provider-before-payment teardown
before a binding, guard or early owner can have been published.

The former callback draft [#782](https://github.com/prisena/prisena/pull/782)
is superseded as a source design. Its proposed ADR-0220 and callback verification
document are removed from this candidate. Their original branch/commit remains
recoverable; no accepted main decision body or number is changed.

## Verification completed and pending

Completed **without Cargo, C++ compilation, linking or test execution**:

- Matching cached-dependency metadata compilation of current Query, SDK, leaf,
  plugin and test sources, plus selected Parquet/Query Worker library and all
  test sources. Temporary stale SDK/Parquet crate-identity mismatches were
  resolved by compiling current source metadata into a separate ignored folder,
  never by changing Cargo fingerprints or substituting linked artifacts.
- Leaf source strict lint through `clippy-driver --emit=metadata -D warnings`,
  the exact pinned native source inventory, focused formatting/diff checks and
  independent Preview source review.
- New compiled test sources cover real native primitives/NULL/NUL/binary and
  temporal values, projections/zero columns, partial chunks, connection caps,
  exact interrupt generations, cancellation/error/panic cleanup, original inode
  behavior, actual post-confinement SCM rows, weak and UTC alias controls,
  projected DataFusion JOIN/LIMIT/empty/source-change behavior, complete hint
  bounds, five bounded Preview cases and actual Hosted canonical-owner wiring.
  These tests are **unexecuted** at this checkpoint.

The independent source review additionally corrected three retirement/order
edges and one constructor quote: the emergency source guard now drops after
settlement and before Results encoding; execution failure issues source stop
before diagnostic source verification; independently cloned schema UTC values
retain their own strong/weak anchor; repeated native projections use exact
FieldRef capacity instead of a fallible collection's geometric growth. The
new real execution-error/Hosted encoder-entry/native33-column regressions pass
metadata compilation only. They do not establish an executed red/green test or
reproduce a native C++ hang.

Required next: resolve/review Cargo.lock against the manifests, run actual locked
leaf/plugin/Worker tests and strict checks in the natural artifact cohort,
activate and generate complete adapter/declaration wiring, then perform shared
selection/workspace/Host/wire/frontend gates and a fresh confined matching
app/Worker Preview/Query/cancel/retained-Run/source-change/recovery/Quit workflow.
Native minimum-window and all appearances, FD/lock/scratch retirement, and final
independent review remain required. Historical P4 components and P3 native
Parquet results do not qualify this DuckDB row source.


## First executed component checkpoint

The preceding source-only checkpoint is historical. On 2026-10-27, clean
`0077af669b49ab921c745993cc9022f1cbc999a1`, lock SHA-256
`340c7e9d7f7c3bef22bfe79e9ddc63e5584b98ac5a82e348f94d0ed45f5e44e1`,
was compiled with Rust 1.98.1, macOS ARM, deployment minimum 26.0, debug info
and incremental compilation disabled, offline and one Cargo job. A natural
unified no-run build selected the leaf, DuckDB adapter, SDK, Query and selected
Parquet/DuckDB Worker test cohort. All five test executables linked; no new
DuckDB core C++ compilation occurred, and the core/owned bridge archive hashes
matched the [P4 native record](duckdb-metadata-native-verification-20261027.md).
This is a test-feature cohort, including SDK remote/test-support and existing
Worker dev-dependencies, rather than a claim about every production graph.

The actual leaf suite passed 56 tests, with one private subprocess entrypoint
ignored. The plugin attempt passed 18 and failed 12, with one helper ignored.
Its first failure was a test expecting `unsupportedRows` where the leaf's public
mapping correctly returned `duckdbRowsUnavailable`; the remaining eleven failed
to acquire the poisoned fixture lock. The batch stopped before SDK/Query
execution. The expectation is corrected without changing production semantics,
the fixture mutex or the no-read sentinel; a fresh complete run remains required.
Local evidence is `.scratch/p5-component-verification-0077af66/`.

The first build attempt had stopped safely on a resource-monitor assertion,
before the successful natural continuation. Apple's [vm_stat source](https://github.com/apple-oss-distributions/system_cmds/blob/main/vm_stat/vm_stat.c#L124-L129)
shows that its printed free count already excludes speculative pages. The
monitor now credits printed free plus inactive pages, preserving the previous
numeric estimate and all disk/memory thresholds. Its original helper, failed
attempt and corrected parser verification are retained separately; no historic
result is rewritten.

Later source adds explicit persisted C API float-bit comparison, typed Preview
integer/empty/NULL checks and provider/DataFusion-to-shared-IPC scalar checks.
Those new Rust tests have not executed at this checkpoint. The local IPC test
is not a Worker Query header or Submitted Job proof. The corresponding frontend
fix preserves `-0` text and original BigInt sort keys; three focused Bun suites
pass 28 tests and 168 assertions after their failing counterexamples were
observed. Full frontend checks, the new Rust cases, activation, actual Hosted
rows and the matched application workflow remain separate gates.
