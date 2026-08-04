# ADR-0009: Use a tabs-first Workspace and make Comparison explicit

- **Status:** Accepted
- **Date:** 2026-07-31
- **Decision owners:** Repository owner and prototype maintainers
- **Refines:** ADR-0002's Inspector Workbench composition direction
- **Preserves:** ADR-0007's Plan evidence model and ADR-0008's same-Run Plan
  Phase Pair boundary
- **Scope:** Interaction and information architecture only; no current runtime
  capability is added

## Context

The Inspector Workbench is effective for one local Parquet Inspection Document,
but the intended product language already distinguishes a Workspace, Inspection
Documents, Document Tabs, Panes, and Comparisons. Future storage formats will
need format-native Structure Views rather than a universal storage tree, while
future multi-document investigation will need tabs, independently arranged
Panes, and deliberate side-by-side work.

Three browser-only compositions were evaluated: a tabs-first Docked Inspector,
a comparison-first studio, and a dense Evidence Observatory. The study also
tested carrying native selections and a Plan view whose Execution Run retained
its original Target Binding between those compositions. It demonstrated that a
split can remain useful without being a Comparison, and that cross-format
linking becomes misleading when no Comparison Capability, Bridge, or Alignment
exists.

The native application still owns exactly one current local Parquet Inspection
Target and one latest in-memory Execution Run. It has no second production
Adapter, multi-document native state, saved layout, remote access, or
cross-target Comparison evidence.

## Decision

- Keep the **Inspector Workbench** as the primary product shell and evolve it in
  a **tabs-first** direction. A Document Tab selects an Inspection Document; it
  never represents an Execution Run or a View Module.
- Keep ADR-0002's eight stable destinations unchanged. Comparison Studio is a
  focused presentation entered from Pane context, not a ninth destination or a
  second product shell.
- Let a Workspace arrange one Inspection Document in one or more **Panes**.
  Every Pane owns independent Pane Navigation State. Splitting, resizing,
  moving, or duplicating a Pane creates layout relationships only.
- Enter **Comparison** through an explicit action that enrolls chosen Panes as
  Comparison Participants with fixed Comparison Anchors and visible capability
  state. A split is not implicitly a Comparison.
- Use a focused **Comparison Studio** presentation when two participants need
  sustained side-by-side inspection. Retain each participant's format-native
  Structure View. When a Plan is shown, retain its Execution Run, Plan Artifact,
  and Target Binding rather than rebinding it to the focused Pane.
- Do not enable linked selection, synchronized scrolling, semantic deltas, or
  inferred equivalence without a declared Comparison Capability and a proven
  Comparison Bridge, Alignment, and Coverage. Capability absence remains a
  visible state rather than an invitation to align by row number or label.
- Keep the Workspace shell ignorant of Row Groups, Manifests, database
  Relations, Plan nodes, and other Native Kinds. Compiled View Modules render
  those concepts and preserve their Adapter-owned evidence and terminology.
- Keep **Evidence Observatory** as an expert experimental composition, not a V1
  stable destination or implementation commitment. It may be reconsidered when
  real investigations require several pinned, revision-scoped evidence views.
- Preserve native Plan Artifacts, artifact-scoped Plan Projections, and
  authoritative Raw evidence from ADR-0007. Evidence Observatory does not
  create a universal cross-format or cross-engine plan model.
- Keep Plan Phase Pair inside the Plan View Module with ADR-0008's same-Run,
  artifact-local semantics. Its Twin Canvas remains side-by-side inspection,
  not Workspace Comparison, even when the visual arrangement is similar.
- Treat this as an information-architecture decision, not a capability claim.
  It adds no Tauri command, native state, persistence, filesystem or network
  permission, production Adapter, or support for multiple real targets.
- Treat every Parquet, Iceberg, and PostgreSQL Document shown together in the
  browser study as static mock composition evidence, not implemented Inspection
  Target support. Shipping multiple Documents, Comparison, or Evidence
  Observatory requires a separately accepted implementation slice.

## Consequences

The ordinary workflow remains familiar and dense, while a deliberate mode
change makes Comparison scope and limitations visible. A future Workspace
layout module can first arrange multiple views over the one real Inspection
Document without waiting for a second source Adapter. Additional mock Documents
may continue to appear only in explicitly labeled browser design studies.

The product must maintain separate state for Workspace layout, each Pane's
navigation, and any Comparison coordination. Comparison Studio cannot promise
selection linking or deltas until evidence contracts exist. Evidence
Observatory remains available for research but must not silently become a
second production shell.

## Alternatives considered

### Make Comparison Studio the default shell

Rejected because most inspection begins with one target, and a compare-first
layout spends space and attention on a relationship that may not exist. It also
encourages unsupported equivalence cues before Comparison Capabilities are
available.

### Make Evidence Observatory the default shell

Rejected because its dense matrix is costly at the minimum window size and
requires stable pinned-evidence workflows that the current ephemeral product
does not yet have.

### Treat every split as a Comparison

Rejected because two independent views may be arranged side by side without
sharing anchors, semantics, navigation, or evidence compatibility. Layout alone
cannot establish Comparison.

## Revisit conditions

Revisit the expert composition when repeated investigations require three or
more pinned evidence views, saved Workspace layouts, or durable investigation
artifacts. Revisit Comparison coordination when two real Adapters expose
versioned Comparison Capabilities and an evidenced Bridge can state alignment
semantics and coverage.
