# ADR-0026: Place the second-format seam at the Session

- **Status:** Accepted
- **Date:** 2026-08-07
- **Relates to:** ADR-0012 (adapter-defined Structure Views), ADR-0021, ADR-0023
  (open-time containment), ADR-0024 (the validated walk), ADR-0025 (the Paimon
  route hierarchy)
- **Supersedes:** nothing
- **Amended by:** ADR-0051's shared capture-lifecycle Module and format-native
  immutable snapshot Interfaces; ADR-0056's local/remote production adapters
  behind the unchanged Session seam
- **Scope:** Where the second-format seam sits across the native and frontend
  contracts, and how the existing Parquet contracts change. Query registration
  and Session lifetime are decided separately.

## Context

Every current contract is Parquet-shaped. The Workspace entry kind conflates
"openable" with "Parquet". `FileOverview` carries Parquet footer fields at its
top level. `FileRoute` is a Parquet-shaped union, `InspectorData` holds row
groups, column chunks, and pages, and `InspectorActions` names Parquet
operations. Of twelve registered commands, eight are Session-scoped and all of
those are Parquet-named, while the cached Session state holds Parquet metadata
directly.

The format-extensible workspace map decided a compositional adapter architecture
and an adapter-defined Structure View contract, while deliberately shipping no
second adapter. This slice is the first real second format, so it is also the
first evidence about where the seam actually belongs.

Apply the deletion test to a hypothetical universal structure module. Deleting it
would not cause complexity to reappear across callers, because row groups, column
chunks, and pages share almost no structural semantics with manifest lists,
manifests, and data files. Such a module's interface would be nearly as large as
its implementation: a shallow module.

What the two formats genuinely share is Session identity, Revision validation,
bounded paging, explicit unavailable states, the preview envelope, and
containment. That is a different axis.

## Decision

- **The seam sits at the Session, not at structure.** The shared deep module is
  the Session registry and its protocol: open, close, Revision validation,
  refresh, bounded paging, the preview envelope, and the containment gate.
  Format-native evidence modules stay format-native behind it.
- **The Session carries a target kind.** Opening returns a Session reference
  carrying its target kind, and `FileOverview` becomes a union discriminated by
  that kind. The native layer needs this regardless, since close, validation, and
  refresh all dispatch on it; the frontend then routes on it rather than
  inferring a target's type from which command produced a payload.
- **Structure commands stay format-native parallel families.** No universal node
  command is introduced.
- **`FileRoute` becomes discriminated by target kind, and the Paimon data-file
  branch nests the Parquet route** rather than restating it:

  ```ts
  type FileRoute =
    | { kind: "parquetFile"; page: ParquetFileRoute }
    | { kind: "paimonTable"; page: PaimonTableRoute };
  // and, inside PaimonTableRoute:
  //   { page: "data-file"; entry: …; within: ParquetFileRoute | null }
  ```

  Drilling into a Paimon table's Parquet data file therefore reuses the Parquet
  route type unchanged.
- **`InspectorData` and `InspectorActions` are discriminated by target kind**
  rather than widened with optional fields. A single widened interface would push
  "this field is meaningless for this target" into every consumer, growing the
  interface without deepening anything.
- **Introduce an opaque File Reference resolved by the Session.** For a Parquet
  Session an absent reference means the Session's own file. For a Paimon Session
  the reference identifies one data file and can be minted only by the validated
  walk. The four Parquet structure commands take it as one additional optional
  parameter and reuse their implementations unchanged. Because no other code path
  can produce a reference, ADR-0023's containment extends to drill-in by
  construction rather than by discipline.
- **The Workspace entry kind does not change in this slice.** Entry is through an
  explicit picker per ADR-0021, so no new activatable entry kind is added, and a
  Paimon table directory stays an ordinary directory in the Explorer.
  **Reversed by ADR-0021's own later amendment — see "Amendment" below.**
- **Adopt the format-extensible map's discriminator and capability ideas, not its
  Kernel, View Module, or universal Structure View contract.** Those remain
  decided-but-unimplemented. This slice supplies their first piece of
  implementation evidence, and that evidence says the sharing runs along the
  Session axis rather than the structure axis. That is feedback for the earlier
  decisions, not a reversal of them.

## Consequences

- The command surface grows by a bounded amount: one picker plus the
  manifest-family commands. The Parquet structure commands gain one optional
  parameter instead of being duplicated, so page-scanning behaviour keeps one
  implementation and one place to fix.
- The frontend normalizers, which today reject unknown kinds, become the
  enforcement point for unknown target kinds as well.
- Frontend consumers switch on target kind. Components that render Parquet levels
  are reused for the nested route rather than reimplemented.
- The Workspace reducer owns target-kind dispatch. Presentation must not infer a
  target's kind from which fields happen to be present.
- Tests must cover a File Reference that did not come from the validated walk
  being rejected, since that is what makes the containment guarantee structural.
- Session state can no longer hold Parquet metadata directly; it holds
  format-native state behind the shared Session protocol.

## Amendment: the Workspace entry kind did change

Recorded after ADR-0021 was amended to add Explorer discovery of table
directories, dated the same day as this ADR but decided later.

That amendment added `WorkspaceEntryKind::PaimonTableCandidate` and a second
entry point into Paimon Session creation (`activate_workspace_entry`,
alongside the picker this ADR describes as the only one). The seam placement
decided here is unaffected — a discovered table still opens through the same
`open_paimon_table` path and the same Session protocol — so this amendment
narrows only the one Consequence bullet above about entry kinds, not the
Decision itself.

## Alternatives considered

### A universal structure-node command

Rejected. Its interface would be nearly as large as its implementation, and the
deletion test shows no complexity concentrating behind it, because the two
formats' structural semantics do not overlap. It would also erode the rule that
format-native evidence is presented natively.

### Widen the existing interfaces with optional fields

Rejected. It avoids a union at the cost of making every consumer handle fields
that are meaningless for the target in front of it, which grows the interface
without deepening the module.

### Duplicate the Parquet structure commands for Paimon drill-in

Rejected. It would fork the page scanner and inline decoder, giving every future
fix two homes, in exchange for avoiding one optional parameter.

### Open a child Session for each drilled-in data file

Rejected. Close, Revision validation, and Tab ownership would all have to
understand nested Sessions, which is a large lifetime cost for a navigation step
that ADR-0025 already places inside one Tab's route.

### Land the format-extensible map's Kernel now

Rejected for this slice. Two adapters justify a seam; they do not yet justify
committing to a general architecture whose abstraction axis this slice's evidence
already calls into question.
