# ADR-0007: Preserve native Plan Artifacts and derive versioned projections

> [!NOTE]
> **Engine-routing follow-up:**
> [ADR-0143](0143-route-query-by-target-kind-and-capability.md) preserves this
> record's native evidence and same-execution rules while adding independent
> Run engine provenance and explicit metrics-only/unavailable Plan outcomes.
> It adds no native EngineAdapter trait and does not require future engines
> to imitate DataFusion phases. The new routing/evidence work is unimplemented;
> the original decision body remains unchanged.

- **Status:** Accepted
- **Date:** 2026-07-30
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0002's initial deferral of graph-shaped Plan
  evidence

## Context

Prisena needs a graphical plan view and richer runtime profile without turning
DataFusion display text into invented structure. Future execution engines may
expose different native phases, payload media, node kinds, and metric semantics;
forcing them into universal logical, physical, and metrics tabs would discard
evidence. At the same time, the current product has one real engine and no Run
history, persistence, or second production adapter that would justify a generic
engine interface or a separate artifact-reading protocol.

The implementation must also preserve an existing evidence invariant: terminal
metrics come from the exact physical-plan instance that was fully executed and
drained, not from a separately rebuilt plan.

## Decision

- Treat each engine-native representation captured at one native Plan Phase as
  an immutable, authoritative Plan Artifact belonging to one Execution Run.
- Retain an Artifact's native payload and label its availability and
  completeness explicitly. Presentation never reconstructs authoritative
  evidence from a graph or parsed display text.
- Generate replaceable, schema-versioned Plan Projections from typed native
  planning and execution objects. Projection node references are scoped to one
  Artifact and Projection version; they do not assert identity across phases,
  Runs, or engines.
- Keep native phase names, node kinds, properties, and Run Metric semantics.
  Optional normalized families or Semantic Roles may assist discovery and
  presentation but never replace native meaning or prove equivalence.
- Put planning, creation of one physical-plan instance, complete execution
  drain, result capture, and terminal-metric capture behind one deep native
  Execution Run implementation. The existing `run_query` Tauri command remains
  the frontend/native interface.
- Keep `src/api.ts` as the normalization seam and use compiled View Modules for
  supported Projection schemas. Unknown or unavailable Projections fall back
  to the native Artifact when possible.
- Do not add an `EngineAdapter` trait, runtime plugin registry, Plan
  persistence, or separate Plan read commands until a second real engine or a
  demonstrated large-Artifact/Run-history requirement establishes those seams.
- Apply explicit native capture limits and report truncation or partial
  Projection coverage as evidence. These limits do not imply that the complete
  query response or native execution work is bounded.

## Consequences

The DataFusion implementation can expose unoptimized logical, optimized
logical, planned physical, and executed physical phases without requiring
future engines to copy that vocabulary. Map, Profile, and Raw views can coexist;
Raw remains the audit path when a Projection is absent or partial.

DataFusion-specific traversal and metric interpretation remain coupled to its
published API, but that coupling is localized in the native implementation.
The frontend must enumerate phases and supported Projection schemas instead of
hard-coding three plan tabs. Very large native payloads can be explicitly
truncated in the current command; lossless paged reading remains deferred.

## Alternatives considered

### Parse plan text in the WebView

Rejected because formatting is not a stable identity or topology contract and
would allow presentation code to invent evidence.

### Normalize every engine into one universal plan tree

Rejected because engines expose materially different phases and structures.
The common envelope is useful; a universal plan semantics model is not yet
supported by two real implementations.

### Add a Plan Artifact store and paged read commands now

Deferred because the product currently retains only the latest terminal Run.
The extra native state, generation, cursor, and command contracts become
valuable when Run history or observed Plan payload sizes require them.

## Revisit conditions

Revisit this decision when a second production execution engine is implemented,
when captured Plan payloads routinely exceed accepted budgets, when live or
persisted Runs are introduced, or when qualified cross-engine Comparison needs
a versioned Comparison Bridge.
