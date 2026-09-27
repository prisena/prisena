# ADR-0148: Select first-party format capabilities at application build time

> [!WARNING]
> **Superseded by [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** build-time selection keeps only the build configuration file mapped to Cargo features and Vite defines; the plan/receipt/cache mechanics and the V1 format roster are removed. The body below is preserved verbatim as the historical record and is not a current instruction.

> **Composition follow-up accepted in
> [ADR-0150](0150-assemble-complete-format-frontend-modules-at-build-time.md),
> 2026-09-21:** source declarations will generate complete frontend/native
> composition and allowed format rosters. A newly admitted format may omit
> public Query when it has no implementation. That design is not implemented;
> the current build-selection grammar and original decision body remain.

> **Partially superseded by [ADR-0149](0149-focus-the-default-product-on-parquet.md)
> on 2026-09-21:** the default product now selects Parquet inspection, Query,
> and Parquet generation. Other formats are under development. The selection
> mechanism and the original decision body below are retained.

- **Status:** Accepted and implemented for the build composition on 2026-09-20 after the owner's live choices in [Define build-time format selection and optional Rust capabilities](https://github.com/prisena/prisena/issues/347). Native/release acceptance remains separate.
- **Map:** [Simplify Rust built-in plugins with configurable build-time capabilities](https://github.com/prisena/prisena/issues/346).
- **Partially supersedes:** ADR-0144's fixed all-format/all-capability product composition, test-only status of the eight format features, and lack of a build composition input. The engine-free Host, one first-party Worker, exact admission, cache/source/receipt proof, atomic staging and no in-process fallback remain. ADR-0145's distinction between compiled frontend registration, verified native availability and source applicability remains.

## Context

The application cutover made one Rust Default Format Worker the owner of all eight inspection adapters, DataFusion Query and six Rust generators. Its build plan still compiles the full package: `all-formats`, every managed Function, a complete frontend bundle and one fixed startup inventory. The existing eight adapter features are only used for isolated tests. Six adapter features also bring their writer dependencies, so a user cannot compile inspection without generation.

The managed Function Catalog can remain the complete product vocabulary while one built Worker declares a verified subset. A table adapter uses private Parquet/ORC/Avro readers for member evidence even when those file formats are not public standalone Inspection Targets. DataFusion also serves internal qualification paths, including Delta Open; removing the public SQL Function does not prove an engine-free binary.

The owner chose first-party Rust plugins, one Host plus one Worker, build-time selection of format and major capabilities, Query-off semantics that hide public SQL while allowing internal DataFusion, and per-format selection of the six supported Rust generators.

## Decision

Accept one explicit, versioned repository-local application build configuration. It contains a nonempty set of public inspection format IDs drawn from the eight managed formats, one global Query boolean, and a set of Generate format IDs drawn from the six existing Rust writers. The default tracked configuration reproduces the supported application after ADR-0147: eight Inspection formats, Query enabled, and six Generate formats. The build entry points may select a different non-ignored configuration under `build-configs/` by explicit path; runtime Settings, environment discovery, the renderer and a plugin directory cannot select product capabilities.

The configuration grammar is closed. Unknown fields, unknown or duplicate IDs, an empty inspection set, ORC/Hudi generation, generation for an unselected inspection format, unsafe or ignored/out-of-tree configuration paths, and any unresolved dependency closure fail before compilation. Non-ignored untracked files at the permitted path are accepted and hashed by the source manifest. Normalize accepted lists to a canonical sorted set. Derive Cargo features, public Functions, build groups, Worker declarations, frontend registration, recognition and resources from that one resolved selection. Do not silently add a public format because a table adapter privately needs its file reader.

For each selected format, include its Inspection owner and honest format-native Open, retained structure, Preview/Introspect and nested child implementation. A selected table format may privately compile its required file readers without publishing their standalone recognizers, Open functions, menus or target modules. Enabling Query declares the matching public Query Function for every selected inspection format; disabling it declares none and removes the public SQL/Run actions from that build. DataFusion may remain compiled when private Open, provider qualification or generated-output validation needs it. Do not claim binary engine pruning from a Query-off config.

For each ID in the Generate set, include that format's Rust writer closure and matching public Generate operation and frontend choice. The other selected inspection formats expose no Generate action. Writer dependencies remain private: selecting Delta generation may compile a Parquet writer without enabling standalone Parquet generation or inspection.

Keep the managed Function Catalog as a full, versioned contract universe. The built Worker and fixed inventory report exactly the selected subset, and startup admission verifies that declaration against the catalog and exact package bytes. The frontend is compiled from the same resolved selection and strictly cross-checks its selected registrations against the verified inventory. Missing at build time is distinct from a compiled Function whose Worker is temporarily unavailable. Neither case creates a fallback provider.

The Application Build Plan binds the configuration path, content identity and normalized selection to its source manifest, cache topology, staged package, frontend build and phase-complete receipts. A config switch cannot reuse a stale Worker, frontend or helper resource tree. Preparation and application assembly serialize mutation of shared active paths or use equally exact immutable generation ownership. Verification re-resolves the same configuration and rejects a mismatch. The host remains free of engine/format/generator dependencies.

## Consequences

A reduced build can omit standalone Inspection adapters and unselected Rust writers from the Worker dependency graph and package. Full frontend code pruning requires all format import roots, decoders, editor routes, menus, Browser Mock branches and Generator presentation to follow the same selected composition; hiding buttons alone is insufficient evidence. The smallest honest proof is a reduced app receipt plus a bundle-content and native callability check, not a Cargo check or Browser Mock alone.

The first implementation excluded unselected standalone frontend format modules and major Generator UI/Mock modules from a reduced bundle, and gated all public Open, Query and Generate entry points. [Issue #354](https://github.com/prisena/prisena/issues/354) then removed the remaining Delta/Hudi/Iceberg decoder, Browser Mock fixture and view import roots from Paimon-only Inspect and Generate bundles. Shared dispatch now branches on compile-time selection while Paimon's Parquet/ORC/Avro child projections remain. A Rollup rendered-module audit verifies those named roots are absent; it does not attribute individual bytes within still-shared source modules, and no runtime Function or standalone Open target is granted by a private child dependency.

Public Query can be disabled without changing the internal engine dependency cohort or the read-only SQL policy for enabled builds. The source, Session, Job, cancellation/drain, output authority, bounded evidence and revision rules of every retained format are unchanged.

No runtime install/hot load, third-party plugin API, per-format process, universal format DTO, static Host fallback, migration cohort or dependency version change follows from this decision. Signing, notarization and remote-release acceptance remain separate.

## Module ownership and dependency direction

The existing crate boundaries remain useful because each hides a different kind of change. Configuration does not warrant another public plugin crate or a runtime registration layer. The intended source layout is:

```text
build-configs/*.json                         public build composition input
crates/prisena-format-plugin-build/           strict selection, closure, plan, cache, receipt, staging
crates/prisena-format-plugin-contract/        complete managed Function and wire vocabulary
crates/prisena-format-plugin-host/            verified inventory, recognition, availability, supervision
crates/prisena-core/                          engine-free Workbench, authority, discovery, generic Jobs
src-tauri/                                    native Window and OS adapters
crates/prisena-format-worker-runtime/         shared private Job and Session mechanics
crates/prisena-default-worker/                selected adapter, source, catalog and operation composition
crates/prisena-{format}/                       format-native readers, arenas, providers and evidence
crates/prisena-query/                          public SQL execution implementation when selected
crates/prisena-generator/                      shared TPC-H data and six format writer implementations
src/formats/frontend/                          selected format-native presentation and decoders
src/workbench/, src/api/                       shared UI state and generic native/Mock transport
```

The build orchestrator reads the configuration and passes resolved features to Cargo and the corresponding normalized selection to Vite. Neither the Host nor an individual format adapter reads the configuration file. At runtime the Host trusts only the verified package inventory and Worker declaration; local and remote recognition are projections of those admitted contributions. Format leaves continue to own revision, containment and evidence rules; the Worker may share private source transport, budget and error mechanics, but those helpers cannot become a universal format DTO. The frontend owns target-specific presentation while Workbench owns Tabs, Routes, and common capability-state handling.

Keep `model`, `capture`, the eight format leaves, `query`, `generator`, contract, host, runtime, Worker and build orchestrator as separate modules. Remove retired helper-only ORC/Hudi generator paths and avoid creating new public crates for repeated adapter plumbing; consolidate such routines privately when a concrete repeated change requires it. This keeps adding a format local to its leaf, Worker adapter, catalog contribution and frontend module, while a shared transport policy changes the private source support and the bounded host authority seam.

## Alternatives and revisit

A global Generate on/off switch was rejected because the owner chose per-format control and the six writer closures already differ. Automatically exposing table child formats was rejected because private evidence dependencies do not grant independent target ownership. Treating Query-off as removal of DataFusion was rejected because current Open and qualification paths need the engine; such a guarantee would require a separate dependency and correctness decision.

Revisit the public selection grammar when a new Rust writer or external engine is accepted, or when measured build complexity shows that a smaller set of supported presets is needed. Any guarantee that Query-off removes DataFusion requires independent proof for every Open, table provider and generated-output readback path.
