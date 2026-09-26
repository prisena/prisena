# Historical Application Settings snapshot — 2026-09-26

This archive preserves the complete pre-consolidation contents of
[`docs/APPLICATION_SETTINGS.md`](../APPLICATION_SETTINGS.md). Superseded credential backends,
ownership, schema descriptions and dated acceptance claims remain historical.
Use the current contract for present behavior. Relative links are rebased
one directory up; original headings and prose below are unchanged. One broken
self-link was corrected from `#worker-job-extension-adr-0142-implemented-foundation`
to `#worker-job-extension-adr-0142-implemented-production-route`; reverting that
link correction and path rebasing recovers the original bytes.
Original file SHA-256:
`7c90484f26a6412f05d59d8f748b0b55147d46f07bb325224fba62b7da6d6651` (32524 bytes).

---

# Application Settings execution specification

> **Parquet plugin default checkpoint (#405, ADR-0151):** the current settings
> writer uses local schema V5 and portable schema V4 to persist one whole-plugin
> `pluginDefaults.parquet` choice. V1–V4 local and V1–V3 portable documents
> migrate without changing their
> Connection, Mount or Worker Job records. The native host validates a new
> choice against the compiled, selected Open provider, then resolves it once
> for a new independent Open or Generate before picker/startup work. Existing
> Sessions, Runs, accepted Jobs and Session-derived Open Latest keep their
> original provider. The Settings window lists compiled Parquet plugins and
> their five capability groups; missing selections and unavailable actions are
> explained. Automated settings, frontend and build gates pass; the new
> selection and disabled-control behavior still need native WKWebView acceptance.
> The schema-v3 passages below describe the earlier Worker Job extension.

> **Worker Job settings extension implemented in the shipped Worker path.**
> [ADR-0142](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
> is authoritative for every new Worker concurrency, queue, control/transfer/
> credential/cancel deadline and retained-result default. All are editable in
> Opening & Resources through the new optional schema-v3 `workerJobs` section.
> This supersedes the fixed-only result limits and closed timing taxonomy below.
> The strict document, migration/import/export, typed native mutations,
> application-wide broadcast, Worker acknowledgement, frozen Job/call policy,
> drain-down admission and Settings rows are implemented. The 2026-09-20
> Application Worker Cutover ([#322](https://github.com/prisena/prisena/issues/322))
> made this the shipping route. The default build retains all 20 Job settings;
> ADR-0148's format/Query/Generate selection does not change their persisted
> schema or a running Job's accepted policy snapshot. Automated migration and
> Worker-acknowledgement evidence is distinct from a new native WKWebView pass.

- **Baseline implementation status:** Implemented on `claude/settings-page-design-02bc6a`. All seven
  steps in §10 have landed with their automated gates passing. Native
  acceptance covers the document and the multi-Window contract: migration,
  commit and reload are verified against a real shipped V1 document
  (`crates/prisena-core/tests/settings_migration_contract.rs`) and by running
  the real application against one, which left it untouched at V1 as designed;
  a committed Open budget policy is asserted to reach every open Window, to be
  adopted by a Window opened later, and to survive one Window closing
  (`src-tauri/src/window_runtime.rs`); and a committed settings change is
  asserted to reach a second Window that did not make it
  (`src-tauri/src/connection_runtime.rs`), which is what would break if the
  broadcast were emitted from the owner Window instead of the app handle.
  The visual pass inside the native macOS window is **done** (2026-08-25),
  driven against a `Prisena.app` debug bundle: the `Prisena ▸ Settings…` menu
  item sits under About with ⌘, and opens the window; ⌘, opens it directly;
  Tab traverses search → filter → table of contents → rows with a visible
  focus ring; the native select opens and commits; switching to Dark restyles
  the whole shell and the window together; maximizing leaves the header clear
  of the macOS traffic lights; and Restore returns a setting to its default.
  Afterwards the real document read back as schema v2 at revision 22 with its
  Connection and Mount intact and an `appearance` section holding only
  `codeTheme` — the restored `mode` key removed rather than written as
  `"system"`, which is write-default-unsets confirmed on a production
  document. That dated appearance/settings-window pass does not establish a
  new native WKWebView acceptance for the schema-v3 Worker Job controls.
- **Provenance:** map
  [Specify application-wide appearance and DataFusion settings](https://github.com/prisena/prisena/issues/25),
  resolved through
  [#189](https://github.com/prisena/prisena/issues/189) (taxonomy, admission,
  timing), [#190](https://github.com/prisena/prisena/issues/190) /
  [#192](https://github.com/prisena/prisena/issues/192) (DataFusion catalog and
  exposure), [#191](https://github.com/prisena/prisena/issues/191) /
  [#194](https://github.com/prisena/prisena/issues/194) (Code-OSS study and
  surface), [#193](https://github.com/prisena/prisena/issues/193) (persistence
  contract), and assembled by
  [#195](https://github.com/prisena/prisena/issues/195)
- **Decision record:** [ADR-0102](../decisions/0102-adopt-application-settings-across-three-domains.md)
- **Research evidence:**
  [DataFusion 54.1 configuration catalog](https://github.com/prisena/prisena/blob/research/datafusion-54-configuration-catalog/docs/research/datafusion-54-configuration-catalog.md),
  [Code-OSS 1.132 settings editor study](https://github.com/prisena/prisena/blob/research/code-oss-1132-settings-editor/docs/research/code-oss-1.132-settings-editor.md)
- **Historical design evidence:** the [two-variant settings-page record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/settings-page/README.md)
  was retired with its browser and desktop-preview entries on 2026-09-22.
  The baseline native pass above and the separate Worker Job control gate remain
  authoritative; see the [retirement record](../PROTOTYPE_GOVERNANCE.md).

## Worker Job extension (ADR-0142; implemented production route)

The [complete setting table and lifecycle rules](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md#worker-scheduling-and-configurable-defaults)
are the single source for registered Job defaults. Expose them using typed
number/duration controls with units, supported ranges and cross-field validation,
plus the existing search, Modified, reset and import/export behavior. Nullable
whole-Job execution timeouts retain their default of no timeout. Persist no
runtime Job/result state, credentials or duplicate default values.

| Effect timing | New behavior |
| --- | --- |
| `nextJob` | Freeze applicable execution, credential, cancel-drain and result-window/TTL policies at native request acceptance, including time waiting for readiness or a queue. |
| `nextAdmission` | Apply shared concurrency/queue/result-pool policy by acknowledged revision. Reductions wait for existing usage to drain; no cancellation, eviction or resizing of accepted work/results. |
| `nextCall` | Freeze control/transfer timeouts at the start of an exchange; do not shorten an outstanding call or receipt allowance. |

Existing `nextOpen` and `nextRun` policies enter their corresponding Job
snapshots at that acceptance boundary. A domain may contain multiple typed
sections and effect classes; no restart or per-Session override is added.
Limits are configurable inside verified catalog-supported ranges, with typed
rejection rather than clamping. A stopped verified Worker supplies its catalog
without starting; unresolved support remains visible and blocks dependent
execution. Fixed parser/wire safety and the read-only SQL guard remain fixed.

The catalog identity includes every setting's applicable Job/call scope plus
the queue-share and result-pool cross-field constraints. The broader Job-policy
identity also includes the existing Open retention/deadline and Evidence-window
limits that native request acceptance freezes before a Worker connection is
required. Engine-private `nextRun` values remain owned by ADR-0143's typed
operation profile rather than entering an arbitrary common key/value map.

The Worker section reports the verified/unresolved catalog state separately
from the applied/pending policy revision. A durable settings commit always
returns its committed view. If no Worker is ready, acknowledgement times out,
the exact policy is rejected, or the protocol fails, the view retains that
closed constraint and the last applied revision while new Worker dispatch is
held. Reading Settings retries the exact committed revision.

The implementation adds the lossless document migration, typed native
mutation/broadcast, versioned Worker application and Settings rows together.
Automated gates cover range and cross-field boundaries, defaults/reset,
import/export, two-Window broadcast, lazy registration and decreases while
Jobs or results remain live.

| Setting | Supported range |
| --- | --- |
| `openConcurrency` / `queryConcurrency` | 1..=16 |
| `generateConcurrency` | 1..=8 |
| `liveReadConcurrency` | 1..=32 |
| `queuedJobs` / `queuedJobsPerWindow` | 1..=1,024; per-Window ≤ total |
| `queuedParametersMib` | 1..=512 MiB |
| `controlTimeoutSeconds` | 1..=60 s |
| `transferTimeoutSeconds` / `credentialWaitSeconds` / `cancelDrainSeconds` | 1..=300 s |
| `queryExecutionSeconds` / `generateExecutionSeconds` | null or 1..=86,400 s |
| `resultRows` | 1..=100,000 rows |
| `resultBatchSummaries` | 1..=4,096 |
| `resultCellCharacters` | 64..=65,536 Unicode scalar values |
| `resultPayloadMib` | 1..=64 MiB |
| `unclaimedResultSeconds` | 5..=86,400 s |
| `unclaimedResults` | 1..=1,024 |
| `unclaimedResultMib` | 1..=1,024 MiB and ≥ `resultPayloadMib` |

`resultPayloadMib` narrows each operation's fixed declared result maximum.
A Job reserves, and may return, the smaller of the two. Query operations
declare the 64 MiB contract ceiling, so the setting bounds the complete Run
result. Every other operation keeps its own fixed 2 MiB maximum, which a lower
setting narrows further but never refuses
([#498](https://github.com/prisena/prisena/issues/498)).

## Engine-owned Query settings handoff (ADR-0143; foundation implemented)

[ADR-0143](../decisions/0143-route-query-by-target-kind-and-capability.md#declarative-engine-settings-and-the-sql-editor)
preserves current DataFusion setting keys and defaults and places their engine
application in the default Worker. Verified bounded declarations supply types,
defaults, ranges and supported cross-field constraints to a common host
validator; stopped Workers need not start to edit Settings. Runtime/source
applicability is checked by the executing Worker and never silently changes a
stored value. Every Run retains its actual frozen engine settings/provenance.

Common Job policies continue under ADR-0142. Engine-private values bind to their
own schema and never transfer to another engine by matching names. Full engine
option inventory is a declared or Worker-observed projection with explicit
freshness, not a reason to import DataFusion into the host. Retain the strict
document/OCC/reset/import contract, disclose unresolved support and keep engine
correctness guards fixed. The #310 foundation now freezes all five current
Query Engine values with the same Settings Document Revision as the common Job
policy, validates them against the admitted Query declaration, carries them in
the gRPC Job envelope, and requires the successful Run envelope to report the
exact same snapshot. The non-shipping default-worker lifecycle adapter applies
and observes those DataFusion options. Production adapter integration and live
settings inventory remain pending. This adds neither arbitrary configuration
passthrough nor an editable SQL dialect. Real multi-engine settings persistence
belongs to the later external-engine effort.

## 1. Scope and taxonomy — implemented baseline

The implemented baseline has four **Settings Domains**, each bound
to one Application Settings Document section and one primary **Effect Timing
Class**:

| Domain | Document section | Effect Timing Class |
| --- | --- | --- |
| Appearance | `appearance` | `immediate` |
| Query Engine | `queryEngine` | `nextRun` |
| Opening & Resources | `openBudget` | `nextOpen` |
| Evidence | `evidence` | `nextOpen` |

When an ADR-0148 build excludes public Query, the Settings surface omits the
Query Engine domain, its engine-option inventory, and Query-only Worker Job
controls. A build with no Generate writer likewise omits Generate-only Worker
Job controls. Schema-v3 values and their defaults remain in the persisted
document for compatibility; no omitted Job class consults them in that build.
An internal DataFusion dependency used by Open does not turn Query Engine
values into Open settings.

Principles settled by #189:

- **Fixed safety is never a setting.** Parser/wire ceilings, the read-only
  `SQLOptions` guard (ADR-0027), mandatory evidence semantics and bounded-
  projection protocol rules remain fixed. The implemented Evidence window and
  ADR-0142's explicit Job/result capacities are configurable policies within
  their verified ranges.
- The term "visual effects" is retired; the semantic-token theme layer fixes
  materials, translucency, and motion.
- Accent stays parked with one fixed semantic accent palette; the Appearance
  domain reserves room without un-parking it.
- The Connections registry keeps its own scoped surface; the settings page
  links to it and absorbs nothing.
- Localization stays with its own open ticket; the taxonomy reserves no
  language slot.
- The model is one application-wide layer. Source-, document-, and
  query-scoped overrides are out of scope.
- The implemented timing vocabulary is `immediate`, `nextRun`, `nextOpen`.
  ADR-0142 adds `nextJob`, `nextAdmission` and `nextCall`; no restart class
  exists.

## 2. Setting catalog

Twelve implemented baseline settings. Keys are Prisena-owned and stable;
DataFusion dotted keys never
enter the document. "Modified" is exactly "key present in the document".

| Key | Type | Default | Validation | Timing | Disclosure |
| --- | --- | --- | --- | --- | --- |
| `appearance.mode` | enum `system` / `light` / `dark` | `system` | closed enum | immediate | — |
| `appearance.codeTheme` | enum `workbench` / `github` / `gruvbox` / `solarized` | `workbench` | closed enum | immediate | each theme ships its own light and dark rendition, so code colours always follow the appearance mode |
| `queryEngine.memoryLimitMib` | nullable integer | `null` (Unlimited — today's behavior) | ≥ 256 when set; no ceiling | nextRun | flipping the default to a bound is a future product decision |
| `queryEngine.diskSpill` | boolean | `true` | — | nextRun | note: no effect while Memory Limit is Unlimited |
| `queryEngine.targetPartitions` | integer | `0` (Automatic = all cores) | 0..=64 | nextRun | — |
| `queryEngine.batchSize` | integer | `8192` | 512..=65536 | nextRun | note: smaller batches truncate the fixed 64-batch-summary evidence earlier |
| `queryEngine.parquetPushdownFilters` | boolean | `false` | — | nextRun | **mandatory note: local Parquet Sessions only**; remote Parquet and Paimon providers ignore it |
| `openBudget.sessionRetainedMib` | integer | shipped policy default (256) | 192..=512 | nextOpen | guarded section |
| `openBudget.processRetainedMib` | integer | shipped policy default (1024) | 192..=4096 and ≥ `sessionRetainedMib` | nextOpen | guarded section |
| `openBudget.processSessions` | integer | shipped policy default | 1..=64 | nextOpen | guarded section |
| `openBudget.openDeadlineSeconds` | integer | shipped policy default (60) | 25..=120 | nextOpen | guarded section |
| `evidence.windowRows` | integer | `50` | 10..=500 | nextOpen | bounded evidence window |

- The four Opening & Resources settings map onto `OpenBudgetPolicy`
  (`common.session_retained_bytes`, `process.retained_bytes`,
  `process.sessions`, `common.deadline_millis`), expressed at MiB/second
  granularity. Their defaults are the shipped policy defaults — the baseline
  settings implementation changed no number. The per-format Parquet/Paimon
  caps stay fixed policy in that baseline; the revisit trigger is a concrete
  need to tune a format cap.
- **Correction found during implementation:** the retention ranges are dictated
  by the policy's own cross-field invariants, not chosen freely. Because one
  Parquet subject's fixed 192 MiB retention must fit inside a Session, and a
  Session must fit inside the fixed 512 MiB attempt high-water mark,
  `sessionRetainedMib` is admissible only in 192..=512. The originally
  specified 16..=1024 would have let the surface accept values the policy then
  refuses. Widening it would require exposing the per-format caps too, which
  stays out of scope. The same boundary assertion caught a second case when
  the ORC/Avro/CSV slice landed on `main`: the Paimon history capture deadline
  and its final-validation reserve must both fit inside the Open deadline, so
  `openDeadlineSeconds` starts at 25 rather than the originally specified 5.
  Any future policy change that narrows an admissible range fails that test
  rather than reaching a user.
- Validation is **typed rejection, never clamping**: an invalid mutation fails
  with a message naming the constraint. Incoherent combinations (a process
  retained limit below the session retained limit) reject; merely-ineffective
  combinations (`diskSpill` without a memory limit) are UI disclosures.

### 2a. The complete engine inventory

Owner direction (2026-08-24) widened visibility past the editable set: the
surface shows **every** option the pinned engine reports, read straight from
`ConfigOptions::entries()` for the settings in effect, with each option's own
key, effective value and DataFusion description. Each carries why Prisena does
or does not offer it for editing:

| Disposition | Meaning |
| --- | --- |
| `editable` | Owned by a setting in the catalog above |
| `unreachableUnderGuard` | Writer-side; the read-only SQL guard makes it dead |
| `notConsulted` | Prisena never reads it — it formats previews itself, builds one context per Run so caches are run-scoped, and registers exactly one table |
| `correctnessHazard` | Changing it can change what a Run *reports*, not how fast it runs |
| `fixedPolicy` | Prisena fixes it deliberately |

The inventory is read-only projection: it stores nothing, admits no new key,
and leaves the command boundary's closed vocabulary unchanged. Correctness
hazards — `skip_failed_rules`, `skip_physical_aggregate_schema_check`,
`enable_physical_uncorrelated_scalar_subquery`, `enable_ansi_mode`, the
identifier/parser options and `time_zone` — stay inspectable but are never
offered for editing, because a silently wrong answer is a different category
of failure from a slow one in an evidence-first workbench.

## 3. Document schema (v3 current)

The implemented `CURRENT_SCHEMA_VERSION` is 3. ADR-0142 bumps
it 2 → 3; adding strict `workerJobs` fields under v2 would make an older v2
reader classify the document as damaged instead of recognizing a future
schema. The document remains strict (`deny_unknown_fields`).

- Schema v2 has four optional top-level sections: `appearance`, `queryEngine`,
  `openBudget`, `evidence`. Schema v3 adds optional `workerJobs`; an absent
  section or key means the registered default.
- **Write-default-unsets:** committing a value equal to the default removes
  the key; an emptied section is removed. The document never accumulates
  redundant keys.
- **Migrations v1→v2 and v2→v3** are pure structural additions — lossless, with
  no data transform — performed at startup through the existing mirror/backup
  machinery. A v1 document migrates through both steps when v3 is current.
  Startup classification is unchanged: `Future` versions still report
  `UnsupportedVersion`; `Damaged`/`RecoveryRequired` quarantine covers the new
  sections with no special casing.
- **Reset:** per-setting reset unsets the key; per-domain reset is one typed
  mutation clearing the section; the Connections-owned
  `reset_application_settings` resets the whole document including the new
  sections.
- **Export/import** carries the whole document including the new sections. A
  v1 or v2 portable file imports through the same ordered migrations to v3;
  import validates with the same classification rules.
- ADR-0053's storage prohibitions continue to bind: no `localStorage`, Tauri
  store plugin, SQLite, append journal, or generic settings/vault trait.

## 4. Native contract

The Application Registry owns the document. The shape below is contract;
exact spellings may be finalized at implementation.

- **Read:** one command (`read_application_settings_view`) returns the
  effective settings snapshot, the registered defaults, and the Settings
  Document Revision.
- **Mutate:** one command (`apply_application_settings_mutation`) takes typed
  per-domain mutations (extending the existing `SettingsMutation` enum) plus
  the expected Revision. Validation runs at commit. A stale Revision is
  rejected with a typed error; the surface refetches and reapplies. **No
  generic key-value passthrough command exists.**
- **Broadcast:** after a durable commit the Registry emits one
  settings-changed event carrying the new snapshot and Revision to every
  Prisena Window.
- **Apply:** each Window applies the broadcast per Effect Timing Class —
  `appearance` immediately (the theme provider consumes the broadcast),
  `queryEngine` at the next Run construction, `openBudget` at the next Open
  Attempt (ADR-0052's replace-affects-later-attempts semantics). The accepted
  v3 extension also routes `workerJobs` values through `nextJob`,
  `nextAdmission` and `nextCall` exactly as the
  [Worker Job extension](#worker-job-extension-adr-0142-implemented-production-route)
  defines. Windows never diverge on settings state.

ADR-0120 also applies `appearance.mode` to the native application at startup
and after a successful settings mutation: Light/Dark select an explicit AppKit
appearance, while System clears the override. This keeps Editor Windows'
visible native title bars aligned with their HTML tools and applies to windows
created later. The existing application-wide frontend broadcast remains intact.

## 5. Engine adapter and bundled fixed policy

One per-version adapter maps the `queryEngine` section to engine calls at the
single per-Run construction site (`SessionConfig` / `RuntimeEnvBuilder`
before registration in `crates/prisena-core`):

- `memoryLimitMiB` → `RuntimeEnvBuilder::with_memory_limit` (Greedy pool
  inside `TrackConsumersPool`); `diskSpill: false` →
  `DiskManagerMode::Disabled`. Spill location (OS temp) and the engine's
  temp-size cap stay fixed.
- `targetPartitions` (0 = engine automatic), `batchSize`, and
  `parquetPushdownFilters` (with `reorder_filters` following it) map to their
  session options.

Fixed-policy changes bundled with implementation:

- `catalog.information_schema` becomes fixed-on (read-only introspection:
  `SHOW`, `information_schema.df_settings`).
- `enable_recursive_ctes` becomes fixed-off — a non-terminating recursive CTE
  would wedge the single-run gate; revisit trigger: run cancellation.
- The pruning trio stays engine-default on and unexposed; every option in the
  catalog's "clearly fixed policy" list stays fixed, including the SQL
  `dialect` and type-affecting reader coercions.

**Upgrade compatibility:** when a pinned DataFusion upgrade renames, retires,
or re-defaults an engine option, the adapter changes and the stored keys do
not. Retiring a Prisena setting requires a schema migration recording the
mapping. The engine version already embedded in run evidence keeps historical
evidence interpretable.

## 6. Surface

Settings opens as a **floating settings window** layered over the Workbench —
the owner-directed VS Code 2026 presentation, consistent with Prisena's
floating-cards direction (ADR-0030). The window is a rounded card
(floating-card geometry adapted from
`src/vs/workbench/browser/media/floatingPanels.css` at Code-OSS 1.132.0,
SHA-256
`2fef90c59fdad1688868e322f5a7560943d6f6226fac9854f95707a56a6faeba`, a future
`docs/UPSTREAM_VSCODE.md` manifest input: 4px gutters doubled at window
edges, 1px surface border, 8px large corner radius, transparent title/status
bars over an editor-colored backdrop) with its own header — a "Settings" title
on the left; maximize/restore and close controls on the right.

Its geometry follows the upstream modal editor rather than being invented:
a fixed full-viewport block dims the Workbench behind a 50% black scrim, and
the window opens at 80% of the viewport on each axis, clamped to 1400×900 and
floored at 400×300, centred on both axes. Maximizing keeps that centring and
leaves the upstream 16px gutter. It closes with the × control, Esc, or a click
on the dimmed area, and double-clicking the header toggles maximize. Dragging
and edge-resizing are deliberately excluded: they need the upstream resizable
element and sash stack that ADR-0032 keeps out.

- **Entry points:** a Command Center "Open Settings" command (actions group),
  the ⌘, shortcut, and an "All Settings…" footer link in the
  `AppearanceMenu` popover. The `AppearanceMenu` remains the quick appearance
  switcher as a projection of the setting: it writes through the mutation
  path and re-renders from the broadcast. The
  "Changes apply to this session only." disclaimer (`appearance.sessionOnly`)
  is retired.
- **Information architecture:** the adapted Code-OSS two-region shape — one
  header (plain search input, a Modified filter chip, a search-mode count
  badge) above a 200px category TOC (22px rows, category-filter behavior,
  accent-outline selected state, per-category counts in search mode) beside
  one flat scrolling list grouped under the four baseline domains rendered as
  band-style section headers; 1400px centered column, 24px gutters,
  12/14/18px row padding. Below 700px the TOC drops and the body becomes a
  single column. No virtualization — a plain React list serves Prisena's
  setting count; the excluded upstream Tree/Monaco/SplitView runtime is
  re-imagined, not adapted.
- **Row grammar:** 600-weight title with no category prefix (the section
  band carries the domain); an Effect Timing badge
  for non-immediate classes (`Next Run`, `Next Open`); description; per-type
  control (enum select 320px with a "(default)"-decorated option, 18px
  checkbox, 200px validated number input, nullable number with an
  "Unlimited" empty state); italic scope notes where the catalog mandates
  them; hover-revealed row actions Reset / Copy ID / Copy JSON; the 2px
  modified gutter bar driven by key presence; inline typed validation
  messages.
- **Saving:** there is no Save button, and that is the design. Every control
  auto-commits, matching the upstream settings editor: a discrete control
  (enum, checkbox) commits on change, and a typed field commits on its own
  1000ms after the last keystroke — upstream's slow-update tier. Enter and
  blur only flush that pending commit early, and closing the surface flushes
  it rather than dropping it, so a typed value can never be silently lost.
  The feedback that a change landed is the modified gutter bar, and a refused
  commit surfaces as a notice instead.
- **Returning to a default:** a setting the document stores shows one line
  naming its registered default in the control's own wording — "Unlimited"
  rather than a blank, "Automatic" rather than a bare `0` — with a Restore
  action beside it. That line appears only while the setting is modified, so
  an untouched surface stays quiet, and the enum control additionally marks
  its default option so it is identifiable while choosing.
- **Guarded disclosure:** Opening & Resources renders as a warning card
  behind an explicit "Show advanced capacity settings" reveal; in search mode
  the guard reports how many matches it is hiding. Reveal state is
  session-scoped.
- The page ends with a Connections stub linking to the Connections-scoped
  settings route.

## 7. Browser-mock behavior

The Browser Mock implements the same read/mutate/broadcast contract in
memory: seeded at registered defaults, the same validation and
write-default-unsets rules, a revision that increments per commit, no
persistence across reload, and a single-window broadcast. Settings surfaces
rendered under the mock carry the existing Browser Mock badge convention.
The prototype's collapsible document panel is prototype-only and does not
graduate.

## 8. Test coverage plan

- **Native (Rust):** v1→v2 migration from fixture documents (well-formed,
  damaged, future-version); OCC stale-mutation rejection;
  write-default-unsets and section removal; per-setting/per-domain/document
  reset; export/import round-trips including a v1 portable file; startup
  classification parity; the engine adapter's construction-site mapping
  (settings → `SessionConfig`/`RuntimeEnv`, asserted per option);
  `information_schema` on; recursive CTEs disabled under the fixed-off policy;
  Open Budget commit replacing the policy for the next Open only. Landed as
  written, with two additions implementation forced: migration is also
  asserted against a real shipped V1 document rather than only synthetic
  fixtures, and every admitted Open budget range boundary is asserted to build
  a policy the runtime accepts, which is what surfaced the range correction
  above.
- **Frontend (bun tests):** per-type row rendering; modified-bar/key-presence
  coupling; typed validation messages (floor, range, incoherent-combination);
  search word-matching plus the Modified filter and count badge; guard reveal
  including the hidden-match count; timing badges; `AppearanceMenu`
  projection through the mutation path; disclaimer removal.
- **Native acceptance:** two-window propagation (appearance change lands in
  both immediately; engine change applies at each window's next Run);
  system/light/dark parity; keyboard traversal of the page; narrow-width TOC
  drop.
- **Worker redirect:** lossless v2→v3 migration plus v1→v2→v3
  chaining; strict future/damaged classification; typed mutation, default,
  reset and import/export coverage for every `workerJobs` value; all supported
  range and cross-field boundaries; `nextJob`, `nextAdmission` and `nextCall`
  freezing; multi-Window propagation; lazy-Worker policy acknowledgement; and
  admission-limit reductions while Jobs or retained results remain live.

## 9. Documentation updates

Done with the implementation: `docs/PRODUCT_MAP.md` records the settings
surface and the persisted appearance mode; the i18n catalog retired
`appearance.sessionOnly` and gained the settings copy; the stale module
comment in `crates/prisena-core/src/application_settings.rs` now describes the
composed, migrating module. `SECURITY.md` needed no change: the two new
commands carry no secret material and expose no new filesystem or network
capability.

## 10. Implementation order and rollback

Each step lands independently behind the existing gates; the page can ship
with Appearance and Query Engine while the guarded section trails.

1. Schema v2, migration, sections, reset/export/import (native + tests).
2. Read/mutate commands, Registry broadcast, OCC (native + tests).
3. `AppearanceMenu` writes through settings; disclaimer retired (frontend).
4. Settings page Tab surface under the Browser Mock (frontend + tests).
5. Engine adapter at Run construction plus the bundled fixed policy
   (native + tests).
6. Opening & Resources guarded section bound to `OpenBudgetPolicy`
   (native + frontend).
7. Native acceptance matrix and the documentation sweep.

All seven baseline steps and their native window matrix have landed.

ADR-0142's implementation adds schema v3 and its migration, catalog validation,
typed native mutation/broadcast, Worker policy acknowledgement, Settings rows
and the Worker-redirect gates in §8 as one coherent change. It does not reopen
the completed baseline acceptance.

Rollback points: steps 1–2 are inert without the surface; step 3 can revert
to session state by re-pointing the provider; steps 5–6 revert to the default
engine/policy by ignoring the sections.

## 11. Exclusions

Implementing the baseline inside map #25 was out of scope; this document is
that map's terminal artifact. Its exclusions remain remote sources, telemetry,
runtime plugins, authentication, sharing, collaboration, saved
runs/workspaces, directory datasets, general catalog management, write SQL,
arbitrary DataFusion key passthrough, scoped overrides, accent un-parking,
absorbing the Connections surface, and a language preference. ADR-0142's
accepted target separately permits configurable concurrent Query Jobs across
Sessions while retaining at most one unfinished Query per Session.
