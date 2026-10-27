# Retained Query value ownership: component verification

The shared Query/SDK/Worker prerequisite in
[ADR-0222](../decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
keeps an original admitted value-only hold through retained rows, an empty typed
schema, trimming and Results IPC encoding or failure. Source stop, actual drain,
Required final verification, original Task/payment and terminal account-zero
remain separate and retain their order. No production guard opts into Some in
this change; existing production callers retain the default None behavior.

## Source binding and review

The original canonical change was committed as
`5175c35b46cd7003425073a0d6cf5058fe832961` and published in draft
[#772](https://github.com/prisena/prisena/pull/772). The unified follow-up integrates
published main `2e3697e8e4d78b6420736991531e7c71b2be5e03` and only the two
independent fixes from Paimon source `66ed076e3aeaec9575eeb8b50a739ea46edb7144`:
`QueryTableRequest.task_context` borrows `&Arc<TaskContext>` for exact Weak Task
identity (the existing ADR-0202 contract), and settlement establishes its source
hold before its planned-attempt local so first-stop unwind releases schema/context
aliases before the source's original payment. No second owner type, result hook,
late transfer or outer Results wrapper is introduced. The sole interface remains
`RetainedValueOwner` / `retained_value_owner` / ADR-0222, acquired before planning
and stored in RetainedRows through actual consumption.
The SDK adapter re-exports the identical Query type, with compile-time assignments
and TypeId/Arc identity checks; there is no wrapper, extra allocation or marker.

All original #772 code/error/writer/drop-order regressions remain. Meaningful
66ed transport/source tests are adapted to this early sole hook, including empty
and zero-column shapes, real failure/encoding, Task/runtime retirement, Collect/Off
first-stop panic and a trusted buffer-attached W/last-slice case. The obsolete
second-wrapper test-helper rejection is not an interface requirement here:
`into_output` transfers RetainedRows with its canonical owner intact. The fixture's
finite P/W allowances and custom attached buffer do not qualify a native reader,
whole constructor/allocator envelope or arbitrary escaped bare Arrow/schema alias.

The before-fix Collect/Off regressions both actually failed (0 passed, 2 failed,
exit 101) after detecting schema payment released before planned aliases. The two
ordered locals repair that same source; the initial all-features Query kernel
run passed 25/0. The final combined-source gates below passed.
Original scoped logs and RED source are retained outside the repository.

The published decision bodies are unchanged; ADR-0219 remains reserved for P3,
ADR-0222 is now centrally published by [#783](https://github.com/prisena/prisena/pull/783),
and ADR-0223 is reserved for Paimon signed INT8 [#780](https://github.com/prisena/prisena/pull/780).
At that checkpoint, ADR-0224 was next unreserved; later main publishes HDFS
ADR-0224–0228. No Hudi/JSON runtime or engine pin changes in the Query component.
Main's Paimon addition changes only the leaf verification's Cargo.lock input:
its CURRENT source record is copied byte-identically from the coordinating
`4fc02769` source, SHA256
`65dde967e0e998e75d50726ddf14a3da68ea4ebb68de0a9d49c2f95ade0f7c70`.
The CURRENT verifier passes all 66; no historical fallback or weaker guard is used.

The later documentation-only forward merge incorporates published main
`15c40d08269d2a141cb38794db149a01b486b794`, including the HDFS policies and
canonical Query decision identity. Every one of its 173 decision-directory
files stays exact. The canonical ADR-0222 adds an identity preface over the
entire original 5,477-byte accepted body from `989a7836`, preserving its
provisional heading; original body SHA-256
`ae235494b5e41ff316517461c197b7348074e124ef274e44ece117563d368ab5`.
The old provisional Query ADR-0220 filename is removed from this branch;
HDFS ADR-0220/0221 remain unchanged. Query/SDK/Worker runtime and test logic
stay exact to the qualified `989a7836` source; the SDK's sole difference is
its ADR number in one Rustdoc comment. The gate totals below remain actual
results at that original source, supported by this explicit equivalence proof.
No new engine, application or native acceptance is claimed by the identity merge.

## Actual component gates at 989a7836

All commands used locked/offline Cargo, jobs2, dev/test debug0 and incremental0.

| Gate | Actual result |
| --- | --- |
| `cargo test -p prisena-query --lib` | 75 passed, 0 failed, 2 ignored |
| `cargo test -p prisena-plugin-sdk --all-features --lib` | 138 passed, 0 failed |
| Worker `--all-features --lib query_engine::tests` | 25 passed, 0 failed |
| Worker `--all-features --lib query_preparation_tests` | 6 passed, 0 failed |
| Worker `--all-features --lib query_shutdown_tests` | 2 passed, 0 failed |
| Worker `--all-features --lib query_resource_tests` | 1 passed, 0 failed |
| Query/SDK/Worker `--all-features --all-targets` Clippy, `-D warnings` | Passed |
| Hudi CURRENT source guard, exact repaired record | 66 inputs passed |
| Inherited plugin registration, Rust schemas/TS wire validators and engine-free Host graphs | Passed |
| Rust format, local links and diff checks | Passed |

Worker commands explicitly enable all features, including Query/preparation and
the source test controls. Tests cover retained clone/slice, trim-to-empty,
empty schema, actual IPC schema/batch/finish writer failures, frame refusal,
planning/execution/final-fence failure, interrupted drains, and plan/value/payment
Drop order. A real never-polled preparation regression first failed; grouping
DataFrame before owner in one private future input repaired it. Original callback
and source error semantics are preserved.

A shared target reused other worktrees' local SDK/Host artifacts despite Git
source guards; those earlier runs are retained as observations and do not qualify
this source. The final target is dedicated to this worktree. Before its fresh
unification cohort all 38 current metadata-selected source==None packages within
this repository were cleaned again, including workspace and vendored path
patches; immutable external registry/Git caches were retained. The subsequent
RED, repair and final runs use only that isolated target. Compiler artifact
manifest/source paths are checked: 320 artifact events contain 96 distinct
compiled units, and every Fresh reuse follows an observed local rebuild. All 92
reached depfiles resolve their 482 local source inputs inside this worktree, with
no foreign worktree or primary-checkout paths.
An initial strict run rejected round-trip variable names in the new type-identity
test (`almost_swapped`); renaming the final binding repaired that test only. The
full SDK suite and strict checks then passed. Query/Worker production and test
logic remained unchanged by this identifier correction. Existing dependency,
linker and future-compatibility warnings remain in logs; affected strict checks
exited 0. No artifact, log or target directory is committed.

Main's standalone-lease admission, SDK manifest field, checked descriptor delivery
and generated declaration/wire fields are inherited from published 3b216dc4 and
remain governed by [ADR-0217](../decisions/0217-admit-declared-standalone-file-read-leases.md).
All eight current plugin declarations omit its policy. Registration, schema/validator and
Host-graph checks above validate that inherited composition; they are not fresh
native lease acceptance. This retained-value API adds no declaration or wire
field and grants no additional source scope.

## Accepted metadata main integration

The next forward merge incorporates accepted main
`4ba666f055c4be41321dc9b07d97349639033490` and its raw Hudi metadata
implementation/acceptance from [#764](https://github.com/prisena/prisena/pull/764).
All Query/SDK/Worker value-owner implementation and test bytes remain exact to
`ce0f604558cf2206e12ac4ff76152461f207880c`; the Hudi capture/Document/Host and
recorded-presentation additions are inherited from that accepted main. All 173
published decision files and canonical navigation remain unchanged. This merge
adds no Query production Some profile or row authority.

Before this integration, full locked workspace tests at `ce0f6045` passed
1,865 tests with 28 ignored, and strict workspace/all-target Clippy passed.
Its Worker matrix completed 438 tests with 8 ignored and no test failure before
a pre-launch disk-floor stop (exit 95), followed by a coordinated heavy-build
hold. The complete matrix is **PENDING**, and those earlier results remain bound
to `ce0f6045`. Resumed validation must cover the new combined source; this merge
does not relabel the earlier component, workspace or metadata native results as
acceptance of the combined Query API/artifact cohort.

That historical ce0 matrix remains pending at its own source. The later
[`7393e45b` record](query-retained-value-native-verification-20261027.md) completes
the newly combined application checklist without relabelling that earlier run.

## Later application qualification and remaining row acceptance

The separate #766 native observations, including three-way count parity, bind
that external historical source and are not qualification for this unified code.
Its reported 38.73-second Query cancellation/Worker-recycle behavior and a
separate public-Host cancellation still pending at 10 seconds (healthy baseline
about 1 second) remain unresolved separately tracked Paimon observations. This
change neither attributes nor claims to fix them.

At frozen `7393e45b`, the fresh combined-source workspace (1,891/0/28 ignored),
strict workspace/all-targets, generated/closed-Worker checks and complete official
96-command Worker checklist are qualified. The new matched Hudi+Parquet App
completes scoped existing-None Parquet Query/cancel/recovery/retained-Run and Hudi
active-metadata native acceptance, including same-process source-FD release and
normal Quit. The [2026-10-27 application/native record](query-retained-value-native-verification-20261027.md)
binds exact source/artifacts, actual93 matrix commands plus three explicit
covered components, the real App-cache failure/repair and all exclusions. Earlier
ce0/7e and external Paimon results retain their original labels; no native Some
profile or Hudi row authority is introduced.

This original value hold does not attach original W to arbitrary escaped bare Arrow/SchemaRef
aliases or fund a physical reader. Public raw extraction needs independent
covering owners. Original C/P/W construction/overlap, complete actual source and
history closure, held member/revision identity, schema/physical readers, provider
adoption and native COW/MOR rows remain required separate work. This prerequisite
adds no source, Preview or row authority.

## Shared runtime included on published main (2026-10-27)

Main `af712b469b763b896303e42b5f8ae354402acc3f`
([#738](https://github.com/prisena/prisena/pull/738)) incorporates the complete
shared retained-value, actual Task Arc and first-stop unwind changes from #772.
The seven unchanged Rust files are byte-identical to #772 source `12537ef3`;
the other five retain those changes while adding ordinary Query Job identity,
a borrowed IPC sink and extra tests. All20 added #772 test functions, including
the original eight lifecycle regressions and later guard-last/catalog cases,
are preserved. #772 can therefore be retained as history and superseded for
runtime delivery; this is a source-inclusion conclusion, not a new test run.

The None-profile statements and automated/native results above retain their
original source/artifact labels. The later125 first two checks actually passed
13 tests and strict Clippy; its remaining17 combined commands were not run.
Neither these records nor main's separate qualification are relabelled as those
unrun commands. Main's new Delta/Iceberg Some bindings and sink/account additions
retain their own source-bound gates; this record admits no Hudi physical W,
Some profile, Preview or COW/MOR rows.
