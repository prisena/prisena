# ADR-0008: Use a same-Run Plan Phase Pair for side-by-side inspection

- **Status:** Accepted
- **Date:** 2026-07-30
- **Decision owners:** Repository owner and prototype maintainers
- **Related decision:** ADR-0007 preserves native Plan Artifacts and derives
  artifact-scoped Plan Projections

## Context

One terminal Execution Run can contain several immutable Plan Artifacts, such
as unoptimized logical, optimized logical, planned physical, and executed
physical phases. Inspectors need to place two of those Artifacts together to
understand how native plan shape and available evidence differ without losing
the provenance, availability, or Raw representation of either phase.

The current evidence contract deliberately scopes every Projection Node
Reference to one Plan Artifact and Projection schema version. Run Metrics keep
their engine-native name, value, unit, scope, labels, partition annotation, and
aggregation semantics. The contract supplies no cross-Artifact node identity,
metric equivalence, Comparison Bridge, or Comparison Alignment. Similar native
labels, ordinal paths, rendered positions, and the use of the same executed
physical-plan `Arc` do not establish those relationships.

The product also retains only the latest Execution Run in memory. It has no Run
history, persistence, second production engine adapter, or Plan Artifact read
command.

## Decision

- Add **Plan Phase Pair** as a presentation mode inside the existing Plan View
  Module. It is not a new evidence type or backend capability.
- Restrict one Plan Phase Pair to two distinct Plan Artifacts belonging to the
  same immutable Execution Run.
- Begin with an **Evidence Overview** that inventories the Run's native phases,
  Raw capture completeness, Projection availability, Run Metric observations,
  and execution binding before the user assigns Artifacts A and B.
- Open the selected pair in a **Twin Canvas** with an adjustable divider,
  artifact-local selection and scrolling, and a shared Map or Raw presentation.
  Map is available only when both Artifacts expose the supported Projection;
  otherwise the pair falls back to Raw.
- Keep each Artifact's Raw representation authoritative and independently
  available. A Plan Projection remains derived from only its own Artifact.
- Do not infer or compute operator matches, added or removed nodes, metric
  deltas, linked selection, synchronized scrolling, or a Derived Comparison
  Result. Missing evidence is reported as unavailable, never as zero.
- Describe the experience as “Phase Pair” or “side-by-side inspection.” Do not
  label it a diff or semantic Plan Comparison.
- Keep all Phase Pair state ephemeral in the WebView. Reuse the `PlanEvidence`
  already returned by `run_query`; add no Tauri command, native state,
  persistence, filesystem permission, or network capability.
- Defer cross-Run and cross-engine Plan Comparison until real Comparison
  Capabilities, fixed Comparison Anchors, qualified metric semantics,
  Comparison Alignments, and Comparison Generations exist.

## Consequences

The Evidence Overview makes evidence quality visible before visual comparison,
and the Twin Canvas supports direct inspection of optimization or execution
phases without multiplying native interfaces. Raw fidelity, Projection
provenance, and the existing payload limits remain unchanged.

Selections and scroll positions cannot be linked, even when two operators look
equivalent. Planned and executed phases cannot display regression percentages
or comparable cost deltas. Two large bounded Artifacts can be rendered at once,
so WebView layout and virtualization still require visual and memory testing.

## Alternatives considered

### Match nodes by label, ordinal path, or rendered position

Rejected because those values are presentation observations, not evidenced
identity. Optimizer rewrites can add, remove, duplicate, reorder, or rename
operators between phases.

### Compare Run Metrics by native name and unit

Rejected because matching labels do not prove compatible scope, partition,
aggregation, timing, or engine semantics. The current executed phase may also
contain actual observations for which the planned phase has no counterpart.

### Add a backend comparison or Plan Artifact command

Rejected because all required same-Run evidence already crosses `run_query`.
New native state and command surfaces would add no evidence fidelity to this
presentation-only slice.

## Revisit conditions

Revisit this decision when a real engine implementation can emit evidenced
cross-Artifact node correspondence, when Run Metric compatibility rules and
coverage can be stated precisely, or when persisted or cross-engine Runs create
a need for Comparison Anchors, Comparison Bridges, and Comparison Generations.
