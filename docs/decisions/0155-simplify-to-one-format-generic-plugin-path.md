> **Partial process-model refinement, 2026-10-27:** [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md) selects an additional Host-supervised per-Job HDFS Reader role of the same Worker binary. Clause 2's ordinary one-Format-Worker-per-plugin model, generic format path and build identity remain; Reader implementation/native qualification are pending. The complete earlier file below is preserved verbatim.

# ADR-0155: Simplify to one format-generic plugin path, a single Worker binary and build-identity admission

> **Scope update, 2026-10-21:** [ADR-0184](0184-reintroduce-orc-and-avro-through-generic-plugins.md)
> authorizes new local read-only ORC and Avro development plugins through this
> generic path. It supersedes their continued exclusion only; the V1 removal,
> architecture and historical body below remain unchanged.

> **Scope update, 2026-10-22:** [ADR-0188](0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)
> authorizes new local read-only Delta Lake and Iceberg development plugins
> through the same generic path. The original body remains unchanged.

> **Scope update, 2026-10-26:** [ADR-0214](0214-reintroduce-local-read-only-paimon-plugin.md)
> authorizes a new local read-only Paimon development plugin. This changes
> Paimon's continued exclusion only; the original body remains unchanged.

- **Status:** Accepted on 2026-09-26 by the repository owner after the
  architecture review recorded in the [simplification plan](../SIMPLIFICATION_PLAN.md).
  Execution is staged; each phase records its completion in that plan. This is
  a source-tree decision, not a release, signing or distribution acceptance.
- **Date:** 2026-09-26
- **Decision owners:** Repository owner
- **Supersedes:** ADR-0144 (Application Build Plan, receipts, atomic staging),
  ADR-0148 (build-time selection mechanics; the build configuration file itself
  remains), ADR-0150 (V1 development-format assembly), ADR-0151 (per-plugin
  packages and package admission; one process per plugin remains) and ADR-0154
  (three contract identities; the typed authoring SDK remains).
- **Retires by removal:** the development integrations of ORC, Avro, CSV,
  Paimon, Iceberg, Delta Lake and Hudi and their adoption decisions ADR-0022,
  ADR-0066, ADR-0082, ADR-0083, ADR-0084, ADR-0085, ADR-0086 and ADR-0090. Their
  source is preserved on the Git branch `archive/v1-formats-20260926`.
- **Unchanged:** ADR-0147 (no non-Rust ORC/Hudi generation), ADR-0149 (Parquet
  is the default product), ADR-0152 (credential vault) and ADR-0153
  (Workbench-owned plugin state slots).

## Context

A quantified review of the tree on 2026-09-26 found that development had become
heavy for reasons unrelated to the plugin direction itself:

- The V2 "complete plugin" path admitted only Parquet. The manifest validator,
  the assets generator, the Worker crate's compile-time topology check, the
  frontend declaration types, the registration adapter and the Vite
  configuration all hard-coded `formatId = parquet` / `targetKind = parquetFile`.
  A new format therefore had to take the V1 route: contract enum and catalog
  edits, exhaustive matches in host and core, Worker `lib.rs`/catalog wiring,
  recognizers, gate scripts, five unions in `src/types.ts`, the API facade,
  hand-written decoders, Browser Mock fixtures, i18n, icons and branches in
  about 29 shared frontend files.
- The process boundary between Host and Worker carried opaque bytes, but the
  frontend had no format boundary: `src/types.ts` (4k lines, 378 types), the
  decoders (8k lines), the Workspace reducer and Session I/O hooks, and the mock
  fixtures each knew every format. Every DTO existed five times: Rust struct,
  `wire-contract.json`, TypeScript type, TypeScript decoder and mock fixture.
- Query was not a shared service. Each Worker binary linked its own DataFusion,
  each adapter built its `TableProvider` inline in its Query handler, results
  were stringified JSON rows, and the SDK made Run presentation per plugin even
  though the result envelope was format-neutral.
- One Open passed through about twelve representations; Session identity lived
  in six registries; 13 of 64 Tauri commands had no caller; Job progress was
  polled every 150 ms through JSON embedded in JSON.
- The receipt machinery (build crate 5.7k lines, host admission stack 6k lines,
  about 25 digest kinds) was consumed only by the build tool. The running
  application never read a receipt; runtime admission trusted `inventory.json`
  and re-hashed a 275 MB Worker binary twice per session and once per Retry, yet
  could not detect a stale but self-consistent package. Nothing automated ran
  `prisena:verify`. An unchanged `bun run dev` paid about 15 s of fixed cost.
  Each plugin had its own Cargo target (3.1 GB) and its own DataFusion compile.
  Six shared frontend files were embedded into the Rust startup contract, so
  editing them recompiled Host and Worker and invalidated the staged package.
- Governance had outgrown the product: 154 decision records in 59 days, and the
  three most-edited files in the last 60 days were documents. Six documents
  each listed the plugin set.

The product is a single-developer, single-trusted-user, statically compiled,
unsigned, undistributed macOS application. It does not need distribution-grade
package verification, and it does need cheap new formats.

## Decision

1. **One plugin path.** The V2 typed plugin path is generalized to any format.
   `plugins/formats/<id>/plugin.json` declares `id`, `formatId`, `targetKind`,
   capabilities, Functions and the frontend/native entry points; nothing else in
   the repository enumerates formats. The V1 development-format integrations are
   removed entirely: adapters, sources, frontend modules, components, Workbench
   state, decoders, fixtures, i18n, icons, manifests, build configurations,
   tests, tracked fixtures and the six leaf crates whose only consumers were
   those integrations, together with their vendored and Git-pinned dependencies.
   `prisena-parquet`, `prisena-csv` and `prisena-capture` stay: Parquet is the
   product and CSV is the first format to be re-added through the generic path
   as the extension proof.
2. **One Worker binary, one process per plugin.** All selected plugins are
   compiled into the single `prisena-default-worker` binary through Cargo
   features. The Host spawns one process per plugin with `--plugin <id>`; the
   process model, inherited-stream gRPC lanes, epochs and fencing of ADR-0133,
   ADR-0142 and ADR-0151 remain. There is no per-plugin package, target
   directory or artifact tree.
3. **Build identity replaces receipts.** The contract crate computes one
   deterministic build identity from its own sources at compile time. Host and
   Worker embed it and exchange it, together with the protocol version, the
   plugin id and the Worker's operation catalog, in the existing Hello. A
   mismatch fences the Worker with an actionable error. The Host locates the
   Worker binary beside its own executable. `ApplicationBuildReceiptV4`, the
   source manifest, atomic staging, double admission, `inventory.json`, package
   manifests, on-disk operation catalogs, per-file hashing, the 30-second
   verification deadline, the worktree-path binding, the three contract
   identities (`frontend.parquet.v2` fingerprint, `.schema2` wire profiles and
   receipts) and the `prisena-format-plugin-build` crate are removed.
   `bun run dev` and `bun run build` use the Tauri CLI; a small script builds
   the Worker binary for the selected configuration and stages it as a Tauri
   sidecar. Freshness between Host and Worker is Cargo's job in one workspace.
4. **Query is a runtime service.** A plugin supplies a DataFusion
   `TableProvider` for a Session. The Worker runtime owns the `SessionContext`,
   the read-only SQL guard, execution bounds, cancellation and result encoding.
   Tabular results (Query results, Preview rows and other row pages) travel as
   Arrow IPC bytes. The frontend has one Arrow-backed virtualized grid and one
   shared Run presentation; plugins do not define private Run result types.
5. **Generic presentation first.** Structure and metadata are published as a
   format-neutral Inspection Document: an outline tree plus pages of typed
   blocks (key-value grid, table, tree, code, badges, warnings, matrix). The
   Workbench has one renderer. A plugin may register a custom block renderer by
   block kind when a view earns it; it never adds per-format Workbench state.
6. **One source of truth for types.** Wire types are defined once in Rust with
   `serde` and `schemars`; TypeScript types and boundary validators are
   generated. Hand-written decoders, `wire-contract.json` and Browser Mock
   fixture code are deleted; the Browser Mock replays recorded Worker responses.
7. **Transport.** Job progress and streaming results use Tauri Channels; binary
   payloads use raw IPC responses. The 150 ms polling loop and JSON-in-JSON
   encoding are removed. The Host↔Worker gRPC lanes are unchanged and pass Arrow
   bytes through.
8. **Governance.** One build identity replaces all contract fingerprints. The
   five `FORMAT_PLUGIN_*.md` documents collapse into one plugin guide plus the
   architecture page; archived planning inputs leave `docs/`. New decision
   records are reserved for irreversible choices: dependency pins, security
   boundaries and product scope. Acceptance evidence binds to Git commits, not
   receipts.

## Consequences

- Adding a format becomes: one Rust adapter implementing the plugin trait, one
  `plugin.json`, optional frontend blocks. No shared frontend or Host file
  changes. CSV is the proof and must land with zero hand-written shared edits.
- Roughly 40k lines of frontend and 20k lines of Rust infrastructure and format
  integration leave the tree in stages. The workspace no longer compiles
  Paimon, Iceberg, Delta, Hudi, ORC or Avro dependencies.
- `bun run dev` starts with Cargo's freshness check instead of a fixed
  15-second preparation. A cold build compiles DataFusion once.
- Protection that is lost: detection of a stale-but-self-consistent package
  tree by a manual verify step, byte-level hashing of the Worker binary before
  spawn, and receipt-bound acceptance documents. None of these protected against
  a threat this product faces today; code signing and notarization remain the
  correct tools for tamper resistance and are unchanged as separate gates.
- The earlier native acceptance reports remain historical evidence for their
  recorded builds. Behavior that they covered must be re-checked natively after
  each phase that changes bridge or backend behavior.
- Documents that described V1 formats, receipts, staging and the three
  identities are rewritten in the phase that removes the behavior; superseded
  decision records receive a status preface linking here and keep their bodies.

## Alternatives considered

- **Keep V1 beside V2 until every format is migrated.** Rejected: two
  generations doubled every shared change and the V2 path could not accept a
  non-Parquet format anyway. Removing first and re-adding through the generic
  path is cheaper and leaves no half-migrated state.
- **Keep a reduced receipt.** Rejected by the owner: in a single-workspace
  static build, Cargo freshness plus a build-identity Hello cover the one real
  hazard, mixed Host/Worker binaries. A reduced inventory without hashing was
  offered and declined.
- **Keep one binary per plugin.** Rejected: N DataFusion compiles and N target
  directories for no isolation gain; process isolation does not require
  separate executables.
- **A new v3 runtime.** Rejected: the supervision, lane, authority, Job and
  cancellation code is accepted natively; only the contract layer, admission and
  the frontend change.

## Revisit

- If Prisena gains signed distribution or third-party plugins, revisit package
  verification and sandboxing at that boundary, using code signing rather than
  in-process hashing.
- If a format needs presentation the Document blocks cannot express, add a
  block kind or a registered custom renderer; do not reintroduce per-format
  Workbench state, decoders or fixtures.
- If a second Worker binary is ever needed (for example a different engine
  cohort), revisit the single-binary rule with a measured reason.
