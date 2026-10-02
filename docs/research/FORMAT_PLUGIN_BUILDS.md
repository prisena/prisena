# Selective Format Plugin development builds

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

> [!WARNING]
> **Archived and superseded on 2026-09-16 by
> [ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
> and [ADR-0146](../decisions/0146-own-generation-publication-and-helpers-in-the-worker.md).**
> Do not use the selection flags, migration state, selected-vs-all numeric gates
> or helper-selection rules below for new work. The current Application Build Plan
> packages each selected complete Parquet plugin independently and selected
> development formats in their aggregate Worker. ORC/Hudi helper closures are retired.
> Closed source manifests, worktree-local cache separation, reports and atomic
> staging survive through the phase-complete receipt design, implemented in
> [APPLICATION_BUILD_PLAN.md](APPLICATION_BUILD_PLAN.md). The Application
> Worker Cutover landed on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322): `compatibility-all`,
> `selected-worker`, the two cohorts and `embeddedMigration` no longer exist in
> the source tree, and the `bun run tauri` commands named below are gone with
> them. The body is historical implementation evidence for those reusable
> foundations.

Historical status: ADR-0137's build-planning, receipt, report, and staging foundation is
implemented by [#270](https://github.com/prisena/prisena/issues/270). The common
operation contract/runtime is implemented by #271, #272 adds the format-neutral
host graph, and #273 connects and proves its shared multi-owner lifecycle.
Production format adapters remain in the ordered migration.
[ADR-0137](../decisions-archive/0137-build-selected-format-worker-cohorts.md) records the
decision.
[ADR-0138](../decisions-archive/0138-migrate-formats-through-selected-worker-cohorts.md)
and the [migration handoff](FORMAT_PLUGIN_MIGRATION.md) order its implementation.

This contract makes a selected build mean one exact thing: compile the common
host and one frontend, compile only the requested native format build groups and
their true private closure, prepare only their helpers, assemble one exact
startup inventory, and prove the omitted groups did not enter the build.

## Selection surface

The implemented task-runner entry points are:

```bash
bun run prisena:plan -- --select paimon:inspect,query
bun run prisena:prepare -- --host-only
bun run prisena:verify -- --test-worker
bun run prisena:build -- --host-only --profile dev
bun run format-host:check
bun run prisena:dev -- --select parquet
bun run prisena:dev -- --select paimon:inspect,query
bun run prisena:build -- --select orc:generate
bun run prisena:build -- --all
```

Their argument contract is:

- `--select FORMAT[:GROUP[,GROUP...]]` is repeatable. The eight format names are
  `parquet`, `orc`, `avro`, `csv`, `paimon`, `iceberg`, `delta`, and `hudi`.
- The three group names are `inspect`, `query`, and `generate`. Omitting groups
  means `inspect,query` for that format.
- `--function FORMAT.FUNCTION` is repeatable and optionally narrows the fine
  Capability Selection inside compiled groups. With no `--function`, all public
  functions belonging to the selected groups are available.
- A fine function outside the resolved build groups is an error that names the
  missing group. It never expands native compilation silently.
- `--host-only` selects no format and exists for Workbench/shell development.
  It is mutually exclusive with `--select` and `--all`.
- `--all` selects every implemented group and is mutually exclusive with the
  other selection inputs.
- `--test-worker` selects the non-shipping lifecycle sidecar used to prove real
  build, admission, Hello, operation connection, publication, shutdown, and
  reap. `--compatibility-all`
  prepares the current static all-format oracle and delegates `dev` / `build`
  to the existing Tauri commands. Both are migration-only verification inputs.
- Unknown, duplicate, empty, case-folded, contradictory, or out-of-closure
  values fail before compilation.

The build-planning catalog contains ADR-0134's accepted function graph for all
eight formats, including table-owned child functions. The startup admission
catalog still contains only functions whose frontend/runtime provider has
landed. A format cutover must move its exact planned descriptors into that
runtime catalog before the format can become preparable; plan-only knowledge is
not runtime availability.

`prisena:dev` with no selection uses `parquet:inspect,query`. This gives routine
development a useful native target without pulling Generator or table-format
graphs. It prints the normalized selection before doing work.

`prisena:plan`, `prisena:prepare`, `prisena:build`, and `prisena:verify` have no
implicit selection. They require `--select`, `--host-only`, `--all`, or one of
the two migration-only profiles, so an artifact cannot be mistaken for a
complete build because a developer forgot a local default.

Before the first format cutover, all eight production selections can be
resolved and inspected with `prisena:plan`, but preparation or launch fails with
`formatNotMigrated`. `--all` likewise reports that no format has completed its
cutover. The runnable foundation profiles are `--host-only`, `--test-worker`,
and the unchanged Compatibility Cohort. For the first two, `dev` prepares the
exact active tree, starts the single Vite frontend, and runs the
`selected-worker` Tauri binary from the plan's isolated host target; `build`
builds that frontend and binary. They remain foundation applications until
#274 migrates Parquet. The preparation report is archived before this
launch/build step;
production cutovers add the paired application timing evidence required below.

Selection comes only from command arguments. No environment variable, tracked
configuration file, remembered UI setting, or ambient current directory may
add a format. The command writes its normalized Format Build Plan and Format
Build Receipt to the ignored report directory for inspection and reproduction.
Direct `bun run tauri` remains a low-level compatibility command and makes no
selective-build claim; official development, measurement and packaging use the
orchestrated entry points.

## Resolving the Format Build Plan

Resolution is deterministic and order-independent:

1. Parse the explicit Format Build Selection.
2. Add required coarse edges. `query` requires the matching `inspect` group;
   `generate` remains independent.
3. Expand each group into its private native implementation, engine, child
   readers or writers, and helper/resource roles.
4. Validate the optional fine Capability Selection and compute its public
   prerequisite closure.
5. Map the resolved groups into Worker Groups. The development default is one
   worker containing all selected top-level formats and one engine graph.
6. Emit a sorted plan containing requested and implied groups, reason chains,
   functions, local packages, external source identities, helpers, frontend
   contracts, worker grouping, and verification cases.

The implemented V1 plan exposes the one exact host Cargo feature
(`selected-worker` or `compatibility-all`) plus SHA-256 identities for the root Cargo lock,
toolchain file, Bun lock, package-manager declaration, landed runtime function
catalog, and complete planning catalog. The later worker cutovers add their
actual package topology behind the already-recorded group/features and closed
source roots; an unmigrated planned descriptor is never treated as a landed
runtime descriptor.

A grouping override is a packaging/research input, not part of the ordinary
developer selection. The format/function identities stay the same if packaging
later chooses several workers.

Selecting a table format includes its mandatory private child closure without
selecting the child as a standalone top-level format:

| Selected inspect group | Mandatory private child implementation |
| --- | --- |
| Paimon | Parquet, ORC, and Avro capture/readers |
| Iceberg | Parquet, ORC, and Avro admitted child outcomes/readers |
| Delta | Parquet Data/CDF members |
| Hudi | Parquet base files and Hudi-native log handling |

For example, `paimon:inspect,query` compiles its Parquet/ORC/Avro child
implementation inside the Paimon Worker Group. It does not advertise
`parquet.open`, `orc.open`, or `avro.open`; those require separate top-level
selections.

Generator closure stays independent:

| Selected generate group | Helper preparation |
| --- | --- |
| CSV, Avro, Parquet, Paimon, Iceberg, Delta | None |
| ORC | Native C++ ORC writer only |
| Hudi | Hudi JVM/JAR runtime only |

ORC generation never prepares the Hudi JVM, and Hudi generation never prepares
the ORC C++ writer. Inspection/query alone prepares neither helper.

## What remains shared

Every selected build includes:

- the native host, Window/Workspace/Session ownership, source authority,
  startup admission and worker supervision;
- common contract/model and host-side operation types required at the process
  seam; format capture remains inside selected worker closure;
- the first-party worker runtime for every nonempty selected worker plan (but
  not for `--host-only` source/cache closure);
- the single React/CodeMirror frontend build and its complete format
  registrations, gated by the admitted function snapshot;
- only the DataFusion/Arrow code required inside the resolved worker graph;
- the exact root Cargo/Bun locks and pinned source identities.

The completed migration must remove format leaf crates, format providers,
DataFusion execution, and Generator writers from the host dependency graph.
An `embeddedMigration` provider is truthful transition behavior but does not
count as a selective build.

A private worker implementation edit runs neither the host compiler nor the
frontend build. A format frontend/contract edit rebuilds the one frontend once.
A shared process-contract edit may rebuild the host and every affected worker;
that is expected compatibility work and is reported rather than disguised as a
private edit.

## Toolchain and lock policy

Every selected host and worker is a member of the root Cargo workspace and uses
the one root `Cargo.lock`. There is no per-format or per-selection lockfile.
The exact `rust-toolchain.toml` channel, workspace dependency pins and source
patches remain authoritative. The frontend uses the root `bun.lock` and the
`packageManager` version in `package.json`.

The normal development profile remains `debug = 1`; `--profile dev|release` is
the implemented profile selection. The foundation rejects ambient Cargo,
Rust/compiler, and CMake build overrides before planning, owns every target
directory, and records an empty environment-override allowlist. A later
explicit override surface must add its value to cache identity and reports
before it can be accepted. The low-level Compatibility Cohort commands keep
their existing Cargo environment behavior.

## Worktree-local cache and staging layout

All reusable output stays below the current worktree's ignored
`.scratch/format-build/` root:

```text
.scratch/format-build/
  host/<target>/<toolchain>/<profile>/<cargo-lock>/target/
  workers/<target>/<toolchain>/<profile>/<cache-cohort>/target/
  frontend/<bun-lock-and-package-manager>/<profile>/
  staging/active/
    receipt.json
    format-plugins/
    orc-generator/                 selected only for ORC generation
    generator-runtime/             selected only for Hudi generation
  receipts/<receipt-id>.json
  reports/<run-id>/
    plan.json
    source-manifest.json
    receipt.json
    report.json
```

The host target is independent of Format Build Selection. Each worker target is
keyed by its Format Build Cache Cohort: exact target platform, Rust toolchain,
Cargo profile, root lock identity, resolved local packages/features, build
groups, and worker grouping. Source revision is deliberately absent, allowing
Cargo to reuse the same selected graph when the same worktree switches branch.

Targets are never shared between worktrees. The previous rlib validation found
that reusing one target across different checkout paths could expose stale local
crate metadata. A Git-commit-keyed target is also rejected because it would turn
every branch switch into a cold build.

The Format Build Receipt separately hashes the current relevant source closure,
root manifests and locks, toolchain, frontend contract inputs, helper inputs,
resolved plan, produced executables/resources, package manifests, and startup
inventory. Private source changes therefore reuse the Cargo cache but cannot
reuse a stale worker artifact.

The source-input manifest is canonical and closed. It includes root build
configuration and orchestration, every resolved local package/path dependency,
selected vendored inputs, declared helper inputs, and the frontend contract
inputs used by the plan. Within those roots it enumerates tracked plus untracked
non-ignored regular files, recording normalized relative path, executable mode,
size and SHA-256 in sorted order. Generated targets, reports and ignored caches
are excluded; symlinks, special files and undeclared out-of-root inputs are
rejected. A build script must declare every additional input it reads.

The orchestrator streams a complete new staging tree and atomically exchanges
it with `staging/active/` only after every selected artifact, helper copy,
receipt, and startup inventory validates. An unbundled development host reads
the fixed `staging/active/format-plugins/` path selected by build configuration.
The receipt covers every sibling resource in the active tree and binds the
canonical worktree identity, so copying a valid tree from another worktree is
rejected. Runtime environment variables and renderer input never choose a
plugin directory.

The selected packaged path added later in the migration must copy only the
active `format-plugins/` tree and any selected helper sibling into their
matching `Contents/Resources/` destinations. Unselected executables, helpers,
empty directories, earlier receipts, and cache files are forbidden by the
exact-tree verifier.

## Branch and compatibility rules

Switching branches in the same worktree reuses compatible host/worker/frontend
caches, then recomputes the plan and receipt before launch:

- a private format source change rebuilds only that selected worker and its
  new manifest/inventory; the host output must stay Fresh and byte-identical;
- an irrelevant unselected format change performs no native work for the
  current selection;
- a root lock, toolchain, target, profile, feature topology, or worker-group
  change selects a different cache cohort;
- a startup/operation contract change rebuilds the affected host and workers
  and changes the exact Contract Identity;
- a fine function selection change may regenerate inventory/staging without
  recompiling a group whose native code is already present;
- dirty and untracked relevant source is included in the receipt's source
  manifest even though it is not part of the cache path.

No artifact is accepted merely because Cargo reports it Fresh. Before
development launch or packaging, the current plan must have one complete
matching receipt and the startup host must independently validate the resulting
inventory, package tree, Artifact identities, and worker Hello. Missing,
cross-branch, partial, mixed-contract, or extra output blocks launch.

## Correctness matrix

Selection must reduce work without allowing excluded formats to rot.

Every pull request runs common host/contract/frontend checks plus each affected
selected profile. A change to shared contracts, build-plan resolution, root
locks, host dispatch, publication, or capability metadata runs the complete
matrix before merge. A private format change runs its isolated inspect/query
profile and, when applicable, its generate-only profile.

The complete matrix is:

1. one `--host-only` build;
2. eight isolated `FORMAT:inspect,query` builds;
3. eight isolated `FORMAT:generate` builds;
4. one grouped `parquet + csv + paimon` worker build;
5. one `--all` build.

Each case verifies:

- exact requested/implied group and fine-function closure;
- expected local/external package identities and absence of unrelated format
  compiler units;
- exact worker grouping, manifests, helper/resource tree, receipt, inventory,
  startup Ready snapshot, and notSelected functions;
- selected format Open/retained projection/Query or Generator native fixture
  behavior;
- rejection of forged calls to excluded functions before source/output I/O;
- clean worker shutdown and host-owned lifecycle publication.

The complete matrix may be sharded. It runs before merge for shared changes,
daily on the protected main branch, and before release. A leaf-only pull request
may use affected-profile selection, but a green recent complete matrix is still
required for release. Unknown change ownership expands to the complete matrix
rather than guessing a smaller set.

## Performance acceptance

Performance gates use the existing measurement harness and compare a selected
build with an `--all` control from the same source on the reference Apple M2 Max
(12 logical CPUs, 96 GiB), macOS and exact repository toolchains.

Cold trials use non-existent Cargo target and generated-output directories,
cached dependency/Bun/helper input downloads, no compiler artifacts, and no
concurrent benchmark build. Helper outputs begin absent and only selected
helpers may be materialized. Run three serial paired trials with alternating
selected/control order. Report every sample; gate on medians and reject any
sample more than 20% above its absolute limit.

The first production-shaped implementation must meet both columns:

| Scenario | Relative gate against paired `--all` median | M2 Max absolute median |
| --- | ---: | ---: |
| `parquet:inspect,query` cold build | at most 70% | at most 180 s |
| `paimon:inspect,query` cold build | at most 85% | at most 220 s |
| private selected-format implementation edit | at most 50% of paired `--all` edit | at most 8 s |
| format vertical edit with one frontend rebuild and no shared-contract change | at most 50% of paired `--all` edit | at most 15 s |
| unchanged selected build | secondary observation | at most 8 s |

The private-edit gate additionally requires zero host/frontend compiler work,
all host units Fresh, and an unchanged host binary hash. The vertical-edit gate
allows one frontend build but no host rebuild. A shared-contract change has no
speed gate; it must rebuild every affected identity and pass the complete
correctness matrix.

The absolute cold limits are anchored by the 258.94-second materialized-resource
all-format application, the 113.30-second Parquet/CSV worker, and the
139.64-second Paimon worker observations. The edit limits are anchored by the
30.42-second historical Paimon branch transition, the 9.25-second current
full-application private edit, and the 4.30/3.11-second worker/static-adapter
experiments. These inputs are single historical samples; acceptance requires
the new paired three-trial cohort above.

Every successful preparation writes a bounded run report retaining the complete
plan, source manifest and receipt, commands, environment allowlist,
selection/closure, target roles, cache state, wall/CPU/RSS, Cargo units, Fresh
flags and Cargo-reported compiled-unit durations, artifact hashes, helper work,
and frontend work. A foundation run
records frontend work honestly as `notRun`; the existing measurement harness
adds full application/frontend timing when a production-shaped selected build
exists. Unit durations may overlap and include linking; they are never summed
into wall time or relabeled as linker-only measurements.

If either representative selected build misses its relative or absolute gate,
the migration does not claim selective-build success. Keep the affected format
as an explicit `embeddedMigration`, report the failed cohort, and revisit host
dependencies, worker grouping, frontend hooks, or the gate with the owner. A
static feature-only fallback cannot silently replace the accepted startup-loaded
destination.

## Current boundary

Prisena now has strict selection parsing, deterministic coarse/private closure,
worktree-local cache roles, closed tracked-plus-dirty source manifests, exact
worktree-bound receipts, selected helper preparation, streamed atomic staging,
complete preparation reports, and a real admitted/reaped test worker. The
Compatibility Cohort remains the default static application. #272 adds a
separately compiled `selected-worker` host, generic operation/lifecycle
commands, one-frontend private-payload adapter, and an executable dependency
gate that rejects format leaves, providers, DataFusion, Query, Generator, and
the worker runtime from the host graph. Host-only selected frontend/application
launch is implemented. Startup-to-Workbench worker connection and the shared
multi-owner lifecycle are implemented by #273. Production format workers, the
complete matrix, and numeric gates remain in #274 through #283. This foundation
still makes no production selective-build claim.
