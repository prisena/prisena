# ADR-0137: Build selected format worker cohorts before startup

> [!WARNING]
> **Superseded by
> [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).**
> The application now has one fixed Default Format Worker rather than
> selectable format/group builds. Closed source manifests, worktree-local
> cache separation, exact receipts/reports and atomic staging are retained and
> corrected for the complete application; the selection language, old numeric
> gates and compatibility profiles are retired. The body below records the
> implemented historical foundation.

- **Status:** Superseded by ADR-0144 on 2026-09-16. Historical status: accepted
  on 2026-09-14; build-plan/receipt/staging foundation
  implemented by #270 and the isolated format-neutral host target implemented
  by #272; production format migration pending.
- **Decision ticket:** [Lock selective development builds, branch compatibility,
  and measurable acceptance
  gates](https://github.com/prisena/prisena/issues/251)
- **Map:** [Chart independently built format plugins loaded at Prisena
  startup](https://github.com/prisena/prisena/issues/242)
- **Refines:** ADR-0134's fine Capability Selection, ADR-0135's one-frontend
  boundary, and ADR-0136's fixed startup inventory.
- **Preserves:** one root lock/toolchain policy, complete required Open capture,
  table-owned static children, exact startup/artifact identity, host source and
  publication authority, and restart-applied first-party selection.
- **Implemented in sequence by:** ADR-0138's shared foundations, eight Format
  Cutovers and final acceptance/retirement.

## Context

Runtime admission can reject an incorrect package, but it cannot remove code
already compiled into that package. The native experiments prove both sides of
the problem:

- worker-only changes can leave the host untouched;
- a neutral adapter seam can leave core and Tauri shell units Fresh;
- adding Paimon to the Parquet/CSV worker grows the normal worker graph from 249
  to 398 packages and one cold sample from 113.30 to 139.64 seconds;
- current production composition still rebuilds Paimon, core, Tauri and the
  executable for a private Paimon edit.

Therefore Capability Selection, native compilation, cache compatibility,
artifact assembly and startup admission must be separate named transitions.

## Decision

Add one build orchestrator that resolves an explicit Format Build Selection
into a deterministic Format Build Plan before Cargo, helper preparation or
startup inventory generation runs.

The native compilation unit remains coarse
`format × {inspect, query, generate}`. Fine Function IDs control frontend and
runtime availability inside compiled groups. A function may narrow a compiled
group but may never silently add another build group.

The planned selection syntax is repeatable
`--select FORMAT[:GROUP[,GROUP...]]`. Omitted groups mean `inspect,query`.
Development with no arguments defaults to `parquet:inspect,query`. Artifact
build and verification commands require an explicit selection, `--host-only`,
or `--all`.

The default packaging places every selected top-level format in one Worker
Group so one engine graph is linked. Worker grouping remains a packaging
choice outside format/function identity. Table formats include their mandatory
private child implementation without advertising those children as standalone
formats.

The host, frontend and workers use separate worktree-local caches. Host cache
identity is independent from selected formats. Worker caches are separated by
target, toolchain, profile, root lock, resolved package/feature topology, build
groups and grouping. Source revision stays outside the cache key so Cargo can
reuse artifacts across a branch switch in the same worktree.

A separate Format Build Receipt binds the current relevant source and dirty
inputs, locks, contracts, helper/frontend inputs and complete Build Plan to the
produced host, workers, package manifests, resources and startup inventory.
Private source edits reuse the cache but cannot activate a stale artifact.
Targets are never shared between worktrees, and targets are not keyed by Git
commit.

All selected crates use the root `Cargo.lock` and pinned
`rust-toolchain.toml`; the frontend uses the root `bun.lock`. The orchestrator
owns target-directory selection and records every allowlisted build override.
Its closed source manifest hashes tracked and untracked non-ignored regular
files under every resolved local input root plus explicitly declared build
inputs. Undeclared out-of-root inputs, symlinks and special files are rejected.

Build output is assembled into a new exact staging tree and atomically replaces
one fixed worktree-local active tree only after the receipt validates. Packaged
applications copy only that selected tree into Resources. Runtime environment
variables and renderer input never select a plugin directory.

Keep one frontend build. Private worker edits run neither host compilation nor
frontend compilation. Frontend changes rebuild the bundle once; shared process
contract changes may rebuild every affected participant and must change the
matching identity.

Prepare the ORC C++ helper only for `orc:generate` and the Hudi JVM/JAR only for
`hudi:generate`. Inspection/query and every other Generator group prepare
neither external helper.

## Verification

The canonical complete matrix contains:

1. host-only;
2. each of eight isolated `inspect,query` selections;
3. each of eight isolated `generate` selections;
4. grouped Parquet + CSV + Paimon;
5. all groups.

Every case proves selected closure, absence of unrelated compiler units,
selected-only resources, exact receipt/inventory/Hello, correct Ready and
notSelected projection, native format behavior, forged-call rejection before
I/O, and drained shutdown.

Leaf pull requests run their affected isolated profiles. Shared contract,
selection resolver, root lock, host dispatch/publication or capability-catalog
changes run the full matrix before merge. The matrix also runs daily on main
and before release; unknown ownership expands to the full matrix.

Performance acceptance uses three serial order-balanced pairs against an
`--all` control on the Apple M2 Max reference host, with exact toolchains,
cached downloads, absent compiler/generated outputs and no concurrent
benchmark. The implementation must satisfy both relative and absolute medians:

| Scenario | Relative | Absolute |
| --- | ---: | ---: |
| Parquet inspect/query cold | ≤70% of all | ≤180 s |
| Paimon inspect/query cold | ≤85% of all | ≤220 s |
| Private selected-format edit | ≤50% of paired all-format edit | ≤8 s |
| Format vertical edit with one frontend build | ≤50% of paired all-format edit | ≤15 s |
| Unchanged selected build | reported separately | ≤8 s |

No individual sample may exceed 120% of its absolute limit. Private edits also
require an unchanged host binary and no host/frontend compiler work. Shared
contract changes have correctness and identity gates rather than a misleading
private-edit speed gate.

If a representative selection misses either gate, it remains an explicit
`embeddedMigration` and the implementation returns for owner review. Static
Cargo features alone cannot silently replace the startup-loaded destination.

## Consequences

This favors predictable branch reuse over maximum cross-worktree sharing and
spends disk per selected worker topology. Root lock or toolchain changes may
choose a cold cache cohort intentionally. A fine presentation change may update
inventory without recompiling native code, while a shared contract change can
still be expensive.

The Build Plan must know the real table-child and Generator helper closures.
Paimon, Iceberg, Delta and Hudi cannot pretend their selected inspect group is a
small standalone parser. Runtime selection is never reported as a build saving.

The default Compatibility host still embeds every current implementation. #270 adds the
commands, deterministic plan, cache roles, source manifests, receipts, reports,
selected helper staging, and real test-worker proof. The production worker
operation primitive lands in #271; #272 adds the mutually exclusive
`selected-worker` host composition and exact host Cargo feature to each plan;
#273 connects and proves its shared lifecycle. Format adapters and the complete
matrix remain in #274 through #283. The detailed [selective
build contract](../research/FORMAT_PLUGIN_BUILDS.md) is the implementation acceptance
source.
