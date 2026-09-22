# ADR-0102: Adopt application settings across three domains

> [!WARNING]
> **Timing and fixed-result-policy clauses partially superseded by
> [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md).**
> Opening & Resources gains typed configurable Worker Job capacities, queues,
> timeouts and retained-result bounds. `nextJob`, `nextAdmission` and `nextCall`
> extend effect timing; relevant Open/Run policies freeze at request acceptance.
> Durable typed settings and fixed parser/wire/read-only safeguards remain.
> This extension is implemented in the non-shipping Worker path; the original
> body is preserved.

- **Status:** Partially superseded by ADR-0142 on 2026-09-15 as scoped above.
  Historical status: accepted as design on 2026-08-24; specification only — the
  runtime is unchanged until implementation lands through its own gates
- **Amends:** ADR-0019 by ending the theme-persistence deferral through its
  pre-authorized settings seam; Workspace, Root, Session, Tab, Run, evidence,
  and layout persistence remain deferred
- **Preserves:** ADR-0027's read-only SQL guard, ADR-0052's split between
  adjustable limits and fixed safety rules and its replace-affects-later-Opens
  semantics, ADR-0053's single strict settings document and storage
  prohibitions, and ADR-0055's multi-window ownership model
- **Evidence:** map
  [#25](https://github.com/prisena/prisena/issues/25) and its resolved
  tickets #189–#195;
  [docs/APPLICATION_SETTINGS.md](../APPLICATION_SETTINGS.md);
  the DataFusion 54.1 catalog and Code-OSS 1.132 settings editor research
  branches; the [two-variant settings-page design record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/settings-page/README.md)
  (source and preview entries retired 2026-09-22; current implementation and
  native acceptance are recorded in `docs/APPLICATION_SETTINGS.md`)

## Context

Appearance mode is session-only WebView state carrying a "this session only"
disclaimer; every query Run constructs a fully default DataFusion engine and
the write guard freezes `SET`/`RESET`; `OpenBudgetPolicy` is adjustable by
design with "settings presentation and persistence" explicitly pending; and
ADR-0053 shipped a versioned, strict, OCC-checked Application Settings
Document for Connection metadata whose seam ADR-0019 pre-authorized for
theme persistence. There was no application-wide settings surface and no
decision on what may become a setting at all.

## Decision

Adopt application-wide settings as exactly three Settings Domains —
**Appearance**, **Query Engine**, and **Opening & Resources** — stored as
three optional sections of the Application Settings Document under a strict
schema v2 with a lossless v1→v2 migration. Every admitted setting declares
one class from a closed Effect Timing vocabulary — `immediate`, `nextRun`,
`nextOpen` — with **no restart class**; changes propagate
commit → Registry broadcast → per-Window application, serialized by the
Settings Document Revision. Committing a default unsets its key, so
"modified" is exactly "present in the document". Validation is typed
rejection, never clamping. Exposure is deliberately bounded: five Query
Engine settings (a nullable memory limit defaulting to Unlimited, disk
spill, target partitions, batch size, local-only Parquet filter pushdown),
one Appearance setting (mode), and four cross-format Open Budget limits;
`information_schema` becomes fixed-on and recursive CTEs fixed-off as
bundled policy; everything else stays fixed implementation policy, and no
generic configuration passthrough exists. The surface is a floating Settings
window layered over the Workbench backdrop — the VS Code 2026 floating-card
presentation, with its own maximize/restore and close controls — adapting the
Code-OSS 1.132 settings-editor grammar and floating-panel geometry within
ADR-0032's bounded-reuse rules, with Opening & Resources behind a guarded
reveal. Fixed policy is never a setting; "visual effects" is retired as a
term; accent stays parked; Connections and localization keep their own
surfaces; scoped overrides stay out.

## Consequences

- Implementation can begin from
  [docs/APPLICATION_SETTINGS.md](../APPLICATION_SETTINGS.md) without
  unresolved product, lifecycle, persistence, validation, safety,
  compatibility, or testing decisions.
- The stored keys are Prisena-owned and survive DataFusion upgrades; only the
  per-version engine adapter changes, and retiring a setting requires a
  schema migration.
- The "session only" appearance disclaimer retires when the mutation path
  lands; the `AppearanceMenu` becomes a projection of the setting.
- Restart-required settings cannot be introduced casually; adding a fourth
  timing class amends this decision.
- Un-parking accents, absorbing the Connections surface, per-format Open
  Budget caps, and any scoped-override layer are future efforts with their
  own decisions.
