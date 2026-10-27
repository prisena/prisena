# DuckDB P5 source candidate, 2026-10-27

The current scoped automated checkpoint at clean `fe0bce50` passes 321 tests,
zero failed and four ignored, plus five-package all-target strict. This includes
actual in-process Open/catalog hints/Preview/Query and neutral value-lifecycle
Jobs. It is not full native row or development acceptance: paired application,
workspace/feature matrix, current platform/release, recordings and P6 gates
remain pending. Earlier cohort results and genuine nonpasses below keep their
original source identities. Default Parquet, engine pins, source lease, native
dependency, confinement and wire shapes are unchanged.

## Historical source cohorts and stack integration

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

## Historical source-only verification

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

At that source-only checkpoint, required next steps were lock review, actual
component/Worker tests and strict checks, activation/generation, shared automated
gates and a fresh matching confined Preview/Query application workflow. The
later executed and declared checkpoints below supersede only their stated
parts; strict/full-selection/actual Hosted and application rows remain pending.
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
the fixture mutex or the no-read sentinel. The later successful component run
below supersedes this failed attempt only for its exact executed scope.
Local evidence is `.scratch/p5-component-verification-0077af66/`.

The first build attempt had stopped safely on a resource-monitor assertion,
before the successful natural continuation. Apple's [vm_stat source](https://github.com/apple-oss-distributions/system_cmds/blob/main/vm_stat/vm_stat.c#L124-L129)
shows that its printed free count already excludes speculative pages. The
monitor now credits printed free plus inactive pages, preserving the previous
numeric estimate and all disk/memory thresholds. Its original helper, failed
attempt and corrected parser verification are retained separately; no historic
result is rewritten.

Later source added explicit persisted C API float-bit comparison, typed Preview
integer/empty/NULL checks and provider/DataFusion-to-shared-IPC scalar checks.
Those new Rust tests were still unexecuted at the preceding checkpoint; they
are included in the later `005e7bb8` component run. The local IPC test
is not a Worker Query header or Submitted Job proof. The corresponding frontend
fix preserves `-0` text and original BigInt sort keys; three focused Bun suites
pass 28 tests and 168 assertions after their failing counterexamples were
observed. Full frontend checks, activation, actual Hosted rows and the matched
application workflow remained separate gates at that point.


## Successful pre-activation component checkpoint

Clean `005e7bb81719c5dbf753452fea9fcecb54ad7424`, with the same lock hash above,
passed the actual leaf 57/one ignored, plugin 32/one ignored, SDK 139 and Query
75/two ignored: **303 passed, zero failed, four ignored**. Its natural unified
test build linked all five package executables, including the selected
Parquet/DuckDB Worker, but the Worker executable was not run. The new scalar
cases were included. Rust 1.98.1, ARM, minimum macOS 26.0, debug-info zero,
incremental zero, offline and one Cargo job remain source-bound. No new bundled
core C++ compilation occurred. Core, autoregistration and owned bridge archives
rehashed to the recorded P4 artifacts; no fingerprint or artifact substitution
was used. The exact feature union, archive/test hashes, logs and retained
nonpasses are local under `.scratch/p5-component-verification-005e7bb8/`.

At that same clean test-only source, `bun run build` with the DuckDB development
selection passed in 18.429 seconds. This is frontend build evidence, not a
submitted DuckDB row Job or native application workflow. Neither run qualifies
strict checks, neutral/Hosted Worker execution, the full feature matrix,
current Intel/release/native GUI or full native C++ heap/RSS/read-volume bounds.

## Historical declared source activation and remaining gates

The later working candidate enables `dataPreview` and `query`, selects
`schemaQualified`, exposes real adapter entrypoints and publishes `Some` catalog
hints, including an explicitly empty eligible catalog. It uses the existing
Query feature selection, same typed Host lease and shared Query runtime; it
adds no DuckDB SQL, write operation, wire mirror or source-parent authority.
Complete whole-base-table preflight precedes hint ownership and provider
construction. The whole table must have supported columns and no generated
column, even when a Query projects fewer columns. Unsupported relations and
views remain metadata without false callable hints.

At the initial declaration checkpoint, callable Open/hints/Preview/Query and
real Hosted row tests had not executed. The later activated attempt is recorded
below. The first activated frontend run reported 2,427 passed/five failed. A default-environment diagnostic of three suites then reported
100 passed/two failed: Vite's default-selection check recovered, but two real
`dataFile` semantic-role collisions remained. They were retained as real
failures rather than classified as environment-only. Two other declaration assertions
still described the old metadata-only stage. Synchronizing only those two test
files then passed 13 tests/88 assertions, preserving the lease, no-writer,
Query feature and default-Parquet constraints. That result does not fix or
qualify the separate semantic-role failures. The icon-role correction then
reproduced both an original failing metric case and a new two-manifest order
regression before changing production behavior. After the fix, the same three
default-environment suites passed 103 tests/4,364 assertions. Target-file
inference now fills an unassigned role; explicit structural levels preserve
their existing palette precedence. No mark drawing or Color Owner changed.
Evidence is local under `.scratch/p5-document-icon-fix/` and the separate
`.scratch/p5-frontend-declaration-sync-005/`. These nonpasses and scoped fixes
remain preserved. The later complete frontend checkpoint below supersedes
these frontend nonpasses for its exact source postimages; neither the older
`005e7bb8` build nor the diagnostic passes qualify actual native row Jobs.

### Activated frontend postimage checkpoint

On the working activation/generic-Open/icon-role source postimages based on
`005e7bb8`, the default environment (`PRISENA_BUILD_CONFIG` unset) passes the
complete Bun suite: **2,433 passed, zero failed, 37,822 assertions across 212
files**, in 45.57 seconds. `bun run build` with
`build-configs/duckdb-development.json` passes in 17.62 seconds, including
TypeScript, plugin-import boundaries, Vite and the no-recordings check (nine
dist files; the existing large-chunk advisory remains). Default-environment
`format-plugins:check` also passes all 15 generated outputs. No source changed
between the completed fixes and this checkpoint. This is current frontend and
generated-declaration consistency evidence, not Rust Job or native execution.

The local evidence directory is
`.scratch/p5-activated-frontend-precommit-005-v2/`; its `status.json` SHA-256 is
`a22d3a3222c088e69b2382df3acb2413fb5123ff6bcc7ecd3a2006f70b5e8b09`.
The logs bind the exact successful commands:

| Local log | Gate | SHA-256 |
| --- | --- | --- |
| `0.log` | Full default-environment Bun suite | `59eedc7a29e4e02c091f07cb307f91e546e281bbf5c0468604fe899655944480` |
| `1.log` | DuckDB-development frontend build | `bc8048439d6d735fa3a480bcc00392c59c66e5a7474915f17484d3ff89a8bd9d` |
| `2.log` | Generated plugin consistency | `3c52fec0f6def8e244056aa04835f306234c98caed3e4dddf4e0dfc4c4b4e35e` |

The documentation audit at `.scratch/p5-declared-docs/source-identity.json`
preserves all 7,458 non-Markdown source postimages except the four explicitly
attributed icon/declaration-test changes, whose final hashes are separately
recorded. No further non-Markdown source change accompanies this documentation
checkpoint.

Remaining gates include locked actual entrypoint/Hosted tests with original
TaskContext/funding and source/value cleanup, strict checks, remaining shared
selection/workspace/Host/wire checks, and a fresh confined matching app/Worker
Preview/multi-table Query/cancel/retained-Run/source-change/recovery/Quit workflow.
Minimum-window/all appearances, FD/OFD/scratch retirement and independent final
review remain required. Native C++ heap/RSS, decompression and physical read
volume stay explicitly outside managed Rust/Arrow quotes. ADR-0218 remains
Proposed; P4's scoped `b99d1001` metadata acceptance remains historical evidence,
not P5 row or complete resource acceptance.

## First activated Rust and Hosted checkpoint

At `ab88b6990c05abac145504e7611078d15761eb3f`, the locked natural unified
five-package test build passes in 45.16 seconds. The four component executables
then pass **304 tests, zero failed, four ignored**: leaf 57/one ignored,
plugin 33/one ignored, SDK 139 and Query 75/two ignored. The activated production
adapter no longer emits the three formerly dormant-provider warnings. The
existing linker compact-unwind advisory and dependency future-compatibility
notice remain; neither is suppressed.

The actual Worker lists exactly the expected ten DuckDB Hosted and seven
neutral lifecycle tests. Its ten-test DuckDB execution ends **five passed,
five failed**: all five metadata/Open/lease cases pass. The first row case reaches
the actual post-execution source guard, cancels, and correctly ends Canceled;
its assertion incorrectly requires no result at all. ADR-0181 instead permits
an evidence-only result with empty Results and no result coverage. That panic
poisons the shared test mutex, so the remaining four row cases fail at mutex
acquisition. They are not four independent runtime failures. The mutation
branch is not reached by that attempt.

The test correction requires the precise interrupted-Run contract: an available
reference with zero encoded Results bytes, a fetched empty Results object,
absent result coverage, Partial Run Evidence, each chunk read once in ordinal
order, and one acknowledgement. Terminal states, sourceChanged, real account-zero,
same-Worker recovery and source FD/OFD assertions remain. No production code is
changed by that correction. A direct sourceChanged error is distinct from an
actually revoked source, which retains no evidence.

The first failure stops the batch; neutral lifecycle execution and strict
checks have not run. The owned Hosted process group 15642 is empty. Original
nonpass logs and component evidence remain under
`.scratch/p5-actual-*-*ab88b699-activated.json` and
`.scratch/p5-worker-lists-ab88/`. The corrected test still requires execution;
this checkpoint does not establish complete native rows or task completion.

## Activated Hosted continuation at 3029f367

At `3029f36785e6506d1ceb5bbb2db12906eaf8265d`, the natural unified test build
passes in 34.77 seconds. All four component executable SHA-256 values and feature
sets equal the actual `ab88b699` 304-pass/four-ignored baseline exactly; their
results are reused by that byte comparison, not relabelled as new executions.
The new Worker lists the six original filters and the exact narrow regression.
The cancellation/source-change test then passes both branches as one narrow
test in 0.95 seconds, including its stronger evidence-only claim assertions.

The complete ten-test DuckDB Hosted run subsequently ends **eight passed,
two failed** in 2.92 seconds. In addition to the five metadata cases, actual
cancellation/source-change/recovery, native quoted three-table Query with
NULL/defaults/detached result bytes, and selected Preview offsets/EOF/invalid
windows pass. The bounds test reaches public settings construction and refuses
`resultCellCharacters = 4`: the published valid range begins at 64. Its panic
poisons the shared test mutex, so the final escaped-buffer test does not execute.
This is a second test-input defect; production limits are unchanged.

The correction uses the legal 64-character floor and `repeat(label,100)` to
produce actual values longer than it. It retains the same two-row limit,
three-row total, two truncated retained cells, exact 64-character prefixes and
one-MiB frame cap. The separate six-column/65,536-character frame-byte case is
unchanged. This correction still needs execution. The batch stops before the
neutral tests and strict checks; Hosted process group 54100 is confirmed empty.
The natural build, exact component comparison, seven real Worker listings and
both execution logs remain in `.scratch/p5-actual-*-*3029f367*.json`,
`.scratch/p5-component-artifact-comparison-3029.json` and
`.scratch/p5-worker-lists-3029/`. No confined or GUI row acceptance is inferred.

## Complete in-process row Hosted checkpoint at da842d26

At `da842d265757143903d654897d7eaaf97d993250`, the natural five-package test
build and exact four-component hash/feature comparison pass again, without
core C++ compilation. The actual original-buffer escape case passes alone in
0.29 seconds: it requires a direct `StreamingTableExec` child, keeps the native
Buffer's original payment, observes the actual runtime account fence and
checks source FD/OFD retirement. The test-only transparent wrapper declines
input repartitioning and preserves ordering so an optimizer-inserted engine
copy cannot be mistaken for the source's original allocation. The earlier e1
success/escaped-buffer/zero-credit observation did not establish original
allocation identity and is not a native accounting defect finding.

The same executable then passes **all ten DuckDB Hosted tests**. This closes
the in-process actual Open/catalog-hints/Preview/multi-table Query, read-only
refusal, row/cell/frame bounds, cancellation/source-change/recovery,
detached-byte and original-native-alias/account cases at that source. It does
not establish confinement, GUI/Tab ownership, native heap/RSS or Intel runtime.
The actual statuses/logs are preserved under
`.scratch/p5-actual-*-*da842d26*.json`; earlier failed attempts are unchanged.

The following neutral phase passes its first two canonical scope tests, then
aborts in the synthetic Hosted value-retirement fixture. That fixture spawns
an async canary on the actual single-thread Query runtime during synchronous
binding, then waits five seconds before binding returns; the runtime is not
driven until binding completes. The canary times out and a destructor's test
assertion produces a second panic. This is a test startup cycle, not evidence
of a production Query deadlock. The correction keeps the same runtime, canary,
five-second bound, original P/W and all retirement assertions, but waits in
the SDK's actual blocking source factory after async execution starts. That
correction still needs a real run. Strict checks have not started. Groups
87835, 88055 and 88083 are confirmed empty and the batch is returned.

## Neutral lifecycle continuation at 38fcb9a3

At `38fcb9a39d3bada5cfefa49ce730d7b01e599a4e`, the natural five-package test
build and four exact component hash/feature comparisons pass. DuckDB metadata
and row test modules are byte-identical to `da842d26`, whose ten actual Hosted
passes remain qualified there; this test-only neutral change does not relabel
them as a new execution. The two corrected Hosted retirement tests pass in their
narrow run. The full five-filter neutral phase then passes **all seven tests**
with counts 2, 2, 1, 1 and 1. The original canary/runtime, TaskContext, P/W,
source, encoding, last-alias and real account-fault assertions remain intact.
No extra Query threads, timeout increase or production scheduling change is used.

The following five-package all-target Clippy stops with its reported
`vec_init_then_push` error at `query_catalog.rs:234`: an exactly one-element
hint path was built with capacity one followed by push. The correction uses
`vec![column.name().to_owned()]`. The original preflight quote already covers
the same one String slot and UTF-8 bytes; construction's prior reservation,
raw/encoded one-MiB limits, complete catalog, validation and engine/source
policies are unchanged. No warning is suppressed or budget enlarged. This
small production expression change still requires affected hint tests and a
successful complete strict run. Existing failed strict output is preserved;
it does not predict whether a later complete run has other findings.

Exact execution status/logs remain under
`.scratch/p5-actual-*-*38fcb9a3*.json` and the bounded continuation record
`.scratch/p5-38fc-continuation-results.json`. Strict group 25506 ends with code
101 and no survivors; the resource slot is returned. Native app/Worker rows,
remaining matrices, recordings and platform qualifications remain separate.


## Scoped automated completion at fe0bce50

At clean `fe0bce50cf08904f629ace297b56fa480f1bf40d`, one locked natural
five-package ARM test cohort completes all scoped stages: all-target strict
with warnings denied (42.89 seconds), natural no-run build, four **fresh**
component executions, six exact Worker listings, complete DuckDB Hosted10 and
all seven unique neutral lifecycle cases. The exact test counts are:

| Executed suite | Passed | Failed | Ignored |
| --- | ---: | ---: | ---: |
| Native-feature DuckDB leaf | 57 | 0 | 1 |
| DuckDB adapter | 33 | 0 | 1 |
| SDK with remote/test-support | 139 | 0 | 0 |
| Shared Query | 75 | 0 | 2 |
| Actual DuckDB in-process Hosted | 10 | 0 | 0 |
| Neutral lifecycle, five filters | 7 | 0 | 0 |
| Total | **321** | **0** | **4** |

The narrow neutral2 belongs to the full neutral7; it is not added again.
Unlike earlier byte-reuse checkpoints, this run actually executes all four
component suites after the singleton-vector constructor change. It closes
that affected hint-construction check and the successful complete strict run.
Eight unchanged vendored Delta warnings, the proc-macro future-compatibility
notice and the build's existing compact-unwind advisory remain preserved;
no lint suppression, timeout increase or budget expansion is introduced.

The test cohort uses Rust1.98.1, `aarch64-apple-darwin`, explicit minimum macOS
26.0, debug information/incremental disabled, offline and one Cargo job. It
selects the five packages `prisena-duckdb`, `prisena-plugin-duckdb`,
`prisena-plugin-sdk`, `prisena-query` and `prisena-default-worker`, with native
DuckDB, SDK remote/test-support and Worker Parquet/DuckDB/query/generate/test-
controls. Actual compiler units keep only sys bundled/capi-v1/cc. The natural
link records select the unchanged core/autoregistration and owned-bridge
archives below; no bundled-core C++ invocation is observed and their inventories
remain unchanged. This is the selected test/feature cohort, not every shipping
selection or a new release build.

| Artifact | SHA-256 |
| --- | --- |
| Native core archive | `ab801aeea65ce431f60c883cfa6cf4cf7a77befdfea37c3814ac337c05bd9eae` |
| Static autoregistration archive | `a99dc5a16f508a1465e334a2d26cf721060f32969afff233f63d8b55ba5063c9` |
| Owned bridge archive | `fa8ead67063821d771009c1dd57e3c8ad0181414b97726b4aaf9bdf9b1026066` |
| Natural Worker test executable | `83c917de38885ea5db79f6c16430cf7ec8c55cb9bdb16486bdcc0e8cebd158f9` |
| Natural adapter test executable | `68651d4e739d6604f36bed3a078403301011c4e7cd4b940fa57a271f989d7edc` |
| Natural leaf test executable | `12c8a39eecef87079b8a9dba209c3871b26eac85acb4a07c2f0f0a4c8881738d` |
| Natural SDK test executable | `9d7a64acc1088e4e18135c9f398859376a2e8baeda6d4a95def4a588924b458d` |
| Natural Query test executable | `fc8db9cd4b7c2486b319ae9d6686e5f935c111093f52a26c969816747db3d42d` |

The immutable stage status/log copies and their individual hashes are local
under `.scratch/p5-final-verification-fe0/`. Original summary
`.scratch/p5-fe0-full-results.json` has SHA-256
`01513bf74a5a6217c4674c1420b5e3dd77779b63f379dc59f1ef2a1f02b566fe`.
Stage status hashes bind every terminal command:

| Stage status | SHA-256 |
| --- | --- |
| Strict | `5cf1092997c7b23b1d36ab8c25f804db7ef22d46a16a4d06e5809a28307714b0` |
| Natural build | `37ebf50de047903367af3dc98317872fa6140db9d70b30b75ce539845c0ea36e` |
| Fresh components | `12771cc5180e996771545fec77060967b2b1f703add85f4c189eef4c32cfd342` |
| DuckDB Hosted10 | `d1cb6ea2a3f344e318b686a4255b6b5b47f7ad12c9406fbfde1ccb274b8b0b07` |
| Neutral7 | `fd104bf47acdabed1332c25cb561588749d34cd416feb712b0c3abc282eeb2dd` |

Root's terminal `ps` verification observes no survivors in all twelve owned
process groups; `.scratch/p5-fe0-pg-return.json` has SHA-256
`0bea6457af53801089cf679434553ac32b2abdf7ab86e90043bcf7425abc4c91`.
The slot is returned. Earlier failed runs remain genuine historical nonpasses
and are not overwritten by this successful checkpoint.

This completes **scoped automated** validation of the candidate's entrypoints,
source/value lifetimes and failure paths. It does not complete the workspace/
Worker feature matrix, current P5 Intel/runtime or release cohorts, recordings,
paired confined/native row workflow or P6 acceptance. P4's `b99d1001` native
metadata remains separate. Native C++ heap/RSS/read volume is still unqualified;
ADR-0218 remains Proposed and Parquet remains the only default product.


## Later scoped development closeout

The final Rows functionality/policy change binds `cf2f1997b94702d893e80ba73150305c37620d65` after its
remaining actual gates. [The consolidated record](duckdb-local-readonly-development-verification-20261027.md)
separates actual `5f7b5c47` signed ARM rows, integrated `cf2f1997` workspace and
frontend results, final matrix/strict/signed/helper receipts and all historical
nonpasses below. Earlier fe0/component/Hosted results keep their source labels.
ADR-0218 is a local native C++ coverage exception, not native memory admission;
managed/source/alias/Job account-zero requirements remain unchanged. Separate
P6 recording consumers carry no production or native authority.
