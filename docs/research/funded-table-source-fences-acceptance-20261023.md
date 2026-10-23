# Funded table source fences: scoped acceptance — 2026-10-23

[PR #711](https://github.com/prisena/prisena/pull/711) begins from merged #710
`22d6b47bfd625d4030bac8b1fc28a5873b3935e9`.
[ADR-0201](../decisions/0201-fence-query-table-source-activity-before-final-verification.md)
records the optional SDK mechanism. Source `e927d2947c93decba2202319876002d3c43ede8a`
completes this P4d-2b prerequisite, not native funded-provider/table rows or
[the full migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## One source and one lifecycle

The original held-input verification body now has private legacy/Query policies.
Required/Discovery selection, witnesses and legacy ordering remain intact. One
inline original-input AtomicBool/CAS slot covers all legacy and Query verifiers;
independent P scopes cannot multiply its same four-temporary-FD headroom. Busy
refuses before another listing. The existing original Open storage/audit covers
the inline field; it adds no heap/native lock/descriptor allowance.

Query verification prepays original-P listing/scratch/error overlap. A bounded
whole listing or held-member witness pair is one current-Job request: attempt
before it, completion inside/after it, including after synchronous stop. It
claims neither per-syscall expiry nor invented Metadata/Data payload bytes.
Inputs/current Job are borrowed; scope identity does not loan naked Open
metadata/FD ownership. The real caller still owes original covered Session
retention through each scheduled/read-capable hold.

Move-only activity registers before scheduling and drops after actual queued/
running cleanup. The opt-in funded table helper uses the existing factory,
producer/queue/send loop and original P/W layouts; its inactive declaration
cannot keep an active guard until plan Drop. Idempotent synchronous stop closes
registration/wakes checkpoints independently of asynchronous wait or Runtime
join. Poisoned SourceDrain stop still closes/wakes before returning its existing
error, never claims a poisoned drain succeeded. Unique close/wait/final tokens
require actual activities gone, tickets settled and no original error/fault,
then verify Required input with the current Job. The final success token owns
identity/observations only. Escaped views cannot start late work.

Safe Bytes/Arrow/error aliases retain original P/W after source quiescence.
They must still release before actual adapter return/Job account-zero/terminal.
A real negative receipt escape correctly fenced the Worker; corrected public
probes inspect paid aliases while the Job runs, then release their last owners.
No framework/account rule was weakened. Genuine source/Job/producer errors keep
their typed leased causes; cooperative close uses original prepaid signal Arc
identity, not text matching. Error/value owners contain no read-capable input,
scope or Runtime back-reference.

## Storage and native mechanism evidence

Selected Rust1.98.1/macOS64/Tokio1.53.1 source recipes remain explicit. Shared216
+ Arc header16 + three64-byte native Mutex boxes =424 actual requested/peak
bytes; one-less original P refuses before constructors. Activities/view clones
and unique tokens are inline values/Arc clones, not new capacity ledgers.
Exact listing fixture P4,266,676 consists of existing P controls175 + Shared424
+ owning-error overlap504 + listing/scratch4,265,573. One-less refuses before
listing/allocation. Actual fixture peak654 is not the bound's derivation. The
existing conservative64KiB native DIR term stays separate from Rust requested-
Layout evidence; no libc allocator/RSS/TaskCell-deallocation claim is made.

SDK tests cover actual one-slot blocking queues and funded execute, dropped
awaiters, zero late queued factory/I/O, running held-read cleanup, stop/poison,
settled/abandoned tickets, unique final tokens, Required mutation, Discovery
append, mixed slot contention and paid raw Bytes/Arrow/error last aliases.
Their private Job/syscall fixtures remain explicitly scripted.

Four separate public native mechanism tests reuse the existing Host/runtime/
descriptor harness. Synthetic complete Open+Query declarations receive real
TableRoot authority, current Jobs and actual local+Worker accounts. They end
as fixed failed probes, publishing no fake row Results. Native cancel/release,
Required absence/change, post-publication Discovery changes and terminal account
fences are real. The test adapter retains its original Session admission through
cleanup; it selects no production SessionStore lifetime policy.

The test-support-only observer requires actual submitted Job/source, wraps only
the unchanged NativeAccess checkpoint, returns unit and preserves both original
gates. Original Open prepays its wrapper; observer controls are separately owned.
Fixed-stack Darwin proc_pidinfo/F_GETPATH/fstat instrumentation opens no FD.
One Required namespace's actual root+member baseline2 reaches checkpoint peak5
then2 for success/mutation, and peak3 then2 on panic. Independent P and mixed
legacy attempts create zero second-listing callbacks/new FDs while busy; slot
reuse after complete/error/panic succeeds. The allowance remains conservative
+4, not an invented observation of four temporaries or continuous global peak.

## Executed checks and source identity

All12 authored files match frozen v20 manifest SHA
`05efd6d215d2efc9fd88336fead91a26078c4a049d569aa0a17da2568c5fe9f7` after safe
rebase from #709 onto #710. Source archive/stash preserves the pre-rebase stage.
No dependency/lock, wire/schema, permission, capability or production ceiling
changes. Ordinary profiles, Rust1.98.1, jobs1, locked/offline; no RUSTFLAGS,
profile/cache-key trick or new lint suppression.

- Pre-rebase SDK112 and strict SDK/test-support pass; selected Worker52 passed,
  16 existing ignored (68 total), plus strict selected Worker/fmt/diff. Root
  rebased workspace:1,478 passed/24 ignored, with feature-unified SDK114;
  strict workspace, complete Worker selections/strict/graph, Host, wire,
  registration and fmt/diff pass. New named source-fence tests actually run.
- Frontend2,395, build/typecheck/import/no-recordings and selected bundles pass.
- Inventoried Delta provider source/cohort and its checked60/baseline31 + both
  strict modes pass. Its existing own-normal target was reused in clean WT1
  detached at exact e927d294, with every SDK/manifest byte matching the PR. The
  separate19-file future-context source stage was archived/stashed first and
  restored byte-for-byte afterwards; no cold duplicate target or target override.

Preserved RED includes initial lifetime/catalog/assembly issues, terminal-sandbox
extension denial (then normal native execution outside it), an old-read latch
regression, one lint, the actual receipt escape and actual post-stop pread
completion race. Read/list race fixes and poison-stop regressions pass without
removing old assertions. Mutation/format rounds are labeled separately from
source-equal test rounds. Existing macOS compact-unwind/upstream provider and
frontend chunk advisories remain disclosed and unsuppressed.

Independent initial Standards and Spec report0 actionable findings each. Local
evidence: `/tmp/prisena-table-source-fences-validation/`,
`/tmp/prisena-source-fences-rebase-710/` and
`/tmp/prisena-source-fences-workspace-gates/`. The latter retains exact commands,
source pre/post hashes and actual exits; source-only review is not an executed
check. Final publication-documentation review follows separately.

## Fresh affected native regression

Clean e927d294, Parquet/ORC/Avro/Delta selection, Query, Parquet Generate and
Query test controls. All four format Workers start; performance status line off.
`bun run app:build --debug --bundles app` takes218.42s using existing release-
Worker/debug-Host policy and ordinary shared target. No bundle is replaced
while the UI runs.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101446072 | ffe21f8baed9fa76c516ac48cd8be0dc3a927e6189eb43b6b04c35d505b50da4 |
| Worker | 167035344 | 1308ae1a2a69deb55b714f24be8c0ff516a60ab5dace2a561e3ab7dfe6fdc3b4 |

ORC Open retains4 rows/two Stripes; actual Query4/10, Run
`job-handle-3ef0efce29a1abe88c043a163e6994dc25a8`, Plan4/Profile214 on6 operators.
Avro Open retains3 records/two Blocks; actual3/6/−6, Run
`job-handle-0ec1cc1505f5b85eb3933c1fdb10a2faf9dc`, Plan4/Profile223 on7.
Parquet Preview0–49 of6,000 and COUNT6,000 pass, Run
`job-handle-f4f42a1ac692a622b4d0b3d7d73705a83437`, Plan4/Profile255 on6. Actual
three-source self cross join is Running then Canceled at the next observation
after native Cancel;9.18s is total Run time, not cancellation-drain duration.
Same Session recovery Run `job-handle-be3242fdd04b8da39a2483bae1eea825a553`
returns6,000.

Delta opens V9/active2/checkpoint8/action records8/members2. Sidecar is2 rows,
1 batch,1 Row Group,12 Column Chunks,22 Pages; native PAR1 and16384 bytes
`6b 70 6f 69 6e 74` match actual fixture reads. Same Host80638/ORC80699/Avro80715/
Parquet80738/Delta80764 source FD counts [0,1,1,1,4] become [0,1,1,1,0] after all
four File Tabs close; retained recovery Run still shows6,000/Profile. Closing
all five terminal Runs makes every source FD0 on the same PIDs. Native Quit
reports App quit(-10005); independent inventory is then empty, with no shell
status inferred. Both binary hashes and all8 unchanged fixture hashes match;
accepted pair archived `/tmp/prisena-source-fences-accepted-binaries/` and exact
build/input/byte/process/final records `/tmp/prisena-source-fences-native-*.json`.

This is affected existing-caller regression, not native funded-table adoption.
No new appearance behavior or unrun theme/minimum-window acceptance is claimed.
Original Session admission, actual pre-provider Query context, Preview resource
policy, complete metadata/DV/provider/normalizer admission, production ceilings,
Delta Preview/SQL, Iceberg and P7/P8 remain required. This is not goal completion.
