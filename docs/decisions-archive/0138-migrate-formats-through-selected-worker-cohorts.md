# ADR-0138: Migrate formats through selected worker cohorts

> [!WARNING]
> **Superseded by
> [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).**
> The replacement builds all eight adapters into one Default Format Worker and
> performs one Application Worker Cutover after its complete gates pass. It
> has no Compatibility/Selected Worker cohorts, per-format product cutovers,
> `embeddedMigration` provider or compiled fallback. The body below preserves
> the completed foundation and unimplemented historical migration sequence.

- **Status:** Superseded by ADR-0144 on 2026-09-16. Historical status: accepted
  migration sequence on 2026-09-14; all four shared
  foundations implemented by #270 through #273, format cutovers pending.
- **Decision ticket:** [Decide the migration sequence and supersede static
  format composition for implementation
  handoff](https://github.com/prisena/prisena/issues/252)
- **Map:** [Chart independently built format plugins loaded at Prisena
  startup](https://github.com/prisena/prisena/issues/242)
- **Build contract:** ADR-0137 and the
  [selective build contract](../research/FORMAT_PLUGIN_BUILDS.md)
- **Implementation tracker:** [Implement startup-selected native Format Worker
  cohorts](https://github.com/prisena/prisena/issues/269)
- **Schedules partial supersession of:** ADR-0039, ADR-0070, ADR-0082, and the
  global Generator composition in ADR-0091/0089/0093.
- **Preserves:** format-native evidence, complete Open capture, exact revisions,
  one provider per format/process, static table children, host source/output and
  publication authority, read-only Query, one frontend, Generator Activity/Tab,
  root lock/toolchain pins, and existing remote/distribution limits.

## Context

The repository now has measured worker and static-adapter evidence, fine
Capability Selection, one-frontend registration, fixed startup admission and
numeric selected-build gates. The remaining risk is migration itself: changing
all eight formats in one branch would remove the existing oracle, hide which
format caused a regression and make rollback depend on a mixed half-migrated
state.

The current static application also cannot serve as a fallback inside a worker
process. ADR-0136 permits one provider per format and treats a failed selected
worker as an epoch failure. Local-only or inspect-only switching would regress
existing contained-remote and Generator behavior.

## Decision

Maintain two build cohorts during migration:

- the **Compatibility Cohort**, the unchanged static all-format application and
  parity/rollback oracle; and
- the **Selected Worker Cohort**, a format-neutral host plus only formats whose
  complete worker migration has passed.

One process never mixes providers for one format. An unmigrated format is
unavailable in the Selected Worker Cohort rather than falling back to static
code. The Compatibility Cohort remains the existing all-format product/bundle
default until all formats and final acceptance pass. After Parquet cuts over,
ADR-0137's `prisena:dev` becomes the opt-in selected-development path.

Existing `bun run tauri dev/build` remain the Compatibility Cohort commands.
The new `bun run prisena:*` commands build the Selected Worker Cohort, where
`--all` means every format migrated at that source revision. Retirement makes
the selected orchestrator the ordinary entry point and all then means all eight.

First implement four shared foundations: ADR-0137 build planning/staging, the
complete operation contract and worker runtime, a format-neutral
Workbench/generic Tauri dispatch, and a multi-Window/Session candidate,
Query/Generator and failure-lifecycle proof.

Then perform one complete Format Cutover at a time:

1. Parquet
2. CSV
3. Avro OCF
4. ORC
5. Paimon
6. Iceberg
7. Delta Lake
8. Hudi

The order starts with the strongest fd/Query evidence, proves a small second
format and two remaining file structures, then uses those private child
implementations for Paimon. It preserves ADR-0082's Iceberg → Delta → Hudi
relative order and leaves the JVM-backed/highest-risk format last.

A Format Cutover includes every currently implemented capability for that
format: local and contained-remote Open, complete retained structure,
Preview/Introspect, Query and same-execution Run evidence, independent member
Open/Open Latest where applicable, Generator/options/helper/output publication,
frontend functions, multi-owner lifecycle and worker failure. It activates one
worker provider only after automated, native debug-bundle, remote/Silo and
selected-build gates pass.

Parquet and Paimon must meet ADR-0137's three-pair cold/edit numbers before
their cutovers merge. Other formats record the same metrics and must not make a
selected build slower than the Compatibility Cohort.

Each format PR lands in the Selected Worker Cohort while leaving the
Compatibility Cohort available as a separately built oracle. Rollback reverts
the whole format PR and rebuilds its receipt. There is no runtime fallback or
reuse of stale worker/session handles.

After all eight cutovers, run the complete all-format correctness, native,
remote, lifecycle, copied-resource and performance acceptance. Only then merge
**Static Composition Retirement**: switch the default build, remove the
Compatibility Cohort, every `embeddedMigration` provider, host format/engine/
writer dependencies, per-format Tauri dispatch and unconditional helper
preparation. Rollback of retirement is an exact source/artifact revert followed
by restart.

## Target boundary

`prisena-core` becomes the format-neutral Workbench host.
`prisena-format-plugin-contract` owns the exact common startup and operation
contract. `prisena-format-plugin-host` owns build receipts, workers, ports,
accounting and candidate publication. A new
`prisena-format-worker-runtime` owns common worker mechanics; existing format
crates provide native adapters selected into one worker binary.

The host stores common ownership and opaque worker handles, not concrete format
arenas or DataFusion providers. Generic Tauri operation dispatch forwards
bounded format-private payloads; strict format decoders stay in the one
frontend bundle. `prisena-generator` common code becomes optional to generate
groups and writer/helper dependencies move into the owning format adapters.

One transitional `compatibility-all` Cargo feature retains the current concrete
kernel and command facade only for the Compatibility Cohort. Selected builds
disable it; retirement deletes it. No per-format static feature matrix is
accepted as a substitute for workers.

No universal Structure DTO, Rust ABI/FFI, third-party SDK, runtime plugin
installation or cross-worker child inspection is introduced.

## Supersession

Until Static Composition Retirement, ADR-0039, ADR-0070 and ADR-0082 remain the
implemented Compatibility Cohort. At retirement:

- ADR-0039's root workspace/lock, shell-free leaf ownership and dependency pins
  remain; its complete `prisena-core` composition and concrete Tauri evidence
  dependency are superseded.
- ADR-0070's Session lifecycle, source-neutral leaves and format-native
  structures remain; its closed static host unions/commands and prohibition on
  startup registration are superseded.
- ADR-0082's sibling table semantics, exact accounts, static private children
  and Iceberg/Delta/Hudi relative order remain; its `prisena-core` top-level
  composition and closed dispatch are superseded.
- ADR-0091/0089/0092/0093 keep Generator UX, options, output authority,
  cancellation/publication and helper semantics; the all-writer graph and
  global helper preparation are superseded by selected worker ownership.
- ADR-0135 keeps one frontend and format-native modules; remaining legacy
  operation switches are removed.
- ADR-0136 remains startup authority after its temporary
  `embeddedMigration` kind has no entries.

Historical bodies are not rewritten. The retirement PR updates their status
and cross-reference lines with the exact implemented scope.

## Acceptance and handoff

The detailed [migration contract](../research/FORMAT_PLUGIN_MIGRATION.md) owns the target
module graph, shared foundations, per-format parity, native/remote requirements,
retirement checks, documentation ownership and strict implementation issue
chain.

Every implementation item has one issue, branch and PR, based on current
`main` after its predecessor merges. Browser Mock is supplementary; a Format
Cutover requires native macOS behavior. Signed/notarized distribution and
remote release acceptance remain separate product gates.
