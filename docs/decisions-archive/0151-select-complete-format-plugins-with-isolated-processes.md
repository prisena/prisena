# ADR-0151: Select complete format plugins with isolated processes

> [!WARNING]
> **Superseded by [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** one process per plugin remains, but per-plugin packages, package verification and receipts are removed in favor of one Worker binary and a build-identity Hello. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted on 2026-09-22 after the owner's design interview;
  implementation begins with the Parquet migration. The target behavior below
  is not a claim about the current runtime or native acceptance.
- **Implementation plan:** [Parquet plugin refactor](../research/PARQUET_PLUGIN_REFACTOR.md).
- **Tracking:** [Parquet plugin refactor map #400](https://github.com/prisena/prisena/issues/400)
  and [decision and implementation plan #401](https://github.com/prisena/prisena/issues/401).
- **Refines:** [ADR-0150](0150-assemble-complete-format-frontend-modules-at-build-time.md)'s
  complete frontend contribution and generated composition goal.
- **Revises:** [ADR-0144](0144-build-one-default-format-worker-with-the-application.md)'s
  one-Worker composition; [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md)'s
  one frontend owner per format and shared Run presentation;
  [ADR-0148](0148-select-first-party-format-capabilities-at-build-time.md)'s
  format-only selection and hidden omitted actions; and ADR-0150's one-Worker,
  format-identity and shared Run assumptions. Their dated implementation and
  acceptance records remain historical evidence, not rewritten outcomes.

The existing engine-free Host and Worker separation is useful, but the source
still equates a format with its provider, retains format-specific shared state
and fixes Query/Run presentation in the Workbench. The owner selected complete
plugins with replaceable defaults and independent failure scope, while keeping
the first migration limited to Parquet rather than extending every development
format at once.

## Decision

### One complete contribution per plugin

A plugin contributes its backend implementation and statically compiled
frontend module together. The application is rebuilt to add or remove plugin
code; runtime installation, downloaded JavaScript and a plugin marketplace are
deferred. A source manifest and deterministic composition bind the frontend,
backend, capabilities, private profiles and assets as one admitted contribution.

`formatId` identifies the storage format. `pluginId` identifies its provider.
Multiple plugins may have `formatId = parquet`, with distinct Plugin Identities,
private schemas and implementations. Catalog entries and operation routing must
qualify ownership by plugin; a shared format or capability name is not a
dispatch identity. The frontend and backend of one plugin must be admitted as
the same exact contribution before it can receive a request.

Every plugin implements Open. Its minimum contract accepts a host-authorized
source, completes its required validation, binds an exact Target Revision and
publishes an opaque Session identity with a safe source/Revision summary. Open
does not require data rows, a metadata preview or another optional capability.
A plugin may additionally declare Metadata Preview, Data Preview, Query and
Generate. Query includes the editor contribution, result decoding, immutable
Run pages and applicable Run Tool content; it is not a backend-only SQL hook.
Plans, Arrow evidence and format-specific Run evidence are present only when
the plugin honestly supplies them. Generate includes its options, validation,
execution and generated-output presentation.

The standard Open, Metadata Preview, Data Preview, Query and Generate entries
remain visible for the selected plugin. An undeclared capability is disabled
with an explanation, issues no native operation and gains no fabricated Function
ID. Declared-but-unavailable, source-inapplicable, still-unresolved and absent
capabilities keep distinct reasons. This visibility rule concerns capabilities
of an admitted plugin; it does not expose the deferred non-Parquet formats as
supported product choices.

### Shared framework and plugin presentation

The Workbench owns Windows, Panes, Tabs, focus, theme, fixed Tool placement,
common controls and generic request/result lifetime. Plugins own their typed
File/Run state and routes, private decoders, bounded presentation projections,
navigation, capability content and loading presentation. Reusable Results,
Plans and Arrow views may remain shared components offered to plugins; the
Workbench does not require every plugin to use those evidence schemas.

Parsing, validation, Query, Generate and calculations whose cost grows with
source data belong in the plugin backend. The frontend retains interaction,
layout and lightweight presentation of bounded delivered data. Merely moving a
large calculation into a frontend plugin does not satisfy this separation.

Plugins may choose their loading animation or skeleton within the shared
presentation interface. The runtime supplies authoritative phases, bounded
progress and cancellation state. Shared accessibility, reduced-motion, focus,
error and cancellation controls remain consistent; animation cannot invent
completion percentages, start I/O during rendering or delay accepted work.

File, Tool and Run content has local render-error isolation. A plugin rendering
failure leaves the surrounding Workbench and unrelated content usable; a
registry-startup error page or a Worker failure explanation does not substitute
for these boundaries. A plugin receives scoped operations and its own typed
state, not an unrestricted Workspace reducer or raw native authority.

### One application-level backend process per plugin

Each admitted plugin has its own backend process and communicates with the
native Host through RPC. It starts lazily on the first authorized operation;
rendering, capability inspection and recognition do not start it. Concurrent
first requests join one startup attempt for that plugin.

One running plugin serves its mapped Sessions across all application Windows.
This shares the process, not the Windows' source authority or Session ownership:
handles stay owner-bound and separately opened sources create separate Sessions.
Closing one Window releases its work without terminating a process still used
by another. Different plugins do not share a backend process. A failed plugin
invalidates only its epoch-bound work, with unrelated plugins and host-owned UI
remaining usable.

Resource and task limits are enforced per plugin, with frozen per-request
policy and the existing owner/Session lifecycle rules. This decision explicitly
does not add an application-wide total task concurrency limit, shared task
queue or global task permit. Aggregate resource demand can grow with the active
plugins; per-plugin bounds are not an application RSS guarantee or an OS
sandbox. Process-isolation overhead is an accepted trade-off and must be
measured in native acceptance.

### Defaults select new work; bindings preserve existing work

Build configuration selects the plugins packaged with the application. A
separate application setting selects a format's default plugin for both new
Open and new Generate. It selects only an admitted, compiled Plugin Identity;
it cannot load code, add capabilities or bypass native admission.

An accepted request freezes its Plugin Binding before waiting for startup,
queue capacity or execution. Later default changes affect only subsequently
accepted independent Open/Generate requests. Existing Sessions, their reads
and Query, accepted Generation Requests, delivered Runs and output provenance
remain attached to their original plugin, exact profiles and relevant epoch.
No private state or opaque reference crosses plugins implicitly.

The same ownership rule determines Session-derived operations: explicit Reopen
and Open Latest Revision retain the source Session's Plugin Identity while
obtaining the fresh source/Revision and epoch bindings required by their own
operation. Choosing another plugin requires an explicit independent new Open.
This is a consequence of frozen Session ownership and source authorization,
not an exception that silently consults the mutable default during a request.
An unavailable default remains explained and unavailable; no other plugin
automatically receives the operation.

### Publish complete outcomes and recover explicitly

Open publishes a usable Session only after required validation completes.
Query publishes its successful immutable Run only after execution and bounded
result validation complete. Generate publishes its new output tree only after
all selected output has completed and passed validation, preserving create-only
authority, cancellation/publication arbitration and output disposition.
Progress and explicitly bounded intermediate readings are not successful
partial Sessions, Runs or published outputs.

Worker failure fences old handles and pending completions. Delivered immutable
Run evidence and known published-output provenance remain available through
their original compiled frontend contribution. Retry restarts only the chosen
plugin under a fresh epoch. Reopen, rerun and regeneration require explicit
user actions; retry never replays earlier Jobs, migrates a Session or adopts
unknown publication outcomes.

## Scope and acceptance

Implement Parquet and the shared interfaces necessary for this model first.
Preserve the other seven formats' source, fixtures and internal implementations
as deferred development work; they are not deleted or required to migrate as a
side effect of this effort. Keep the Parquet product default and existing
dependency, source/output-authority and retained-evidence protections.

The migration is accepted only after two distinct Parquet plugins exercise
selection, frozen bindings, absent capabilities and independent process/render
failure; one may be a non-shipping verification plugin. Native multi-Window
Open/Preview/Query/Generate, generated-output readback, cancellation, loss,
explicit retry and performance evidence are separate gates. Browser Mock and
source-level registration checks cannot close them. The implementation plan
records the phased proof and current gaps.

The alternative of retaining one shared Worker would reduce duplicated runtime
cost, but would leave the selected failure boundary incomplete. Moving only
File pages would leave Query/Run and state tied to the host. Dynamic extensions
would introduce additional installation and compatibility decisions before the
static interface has been proved; they remain deferred.
