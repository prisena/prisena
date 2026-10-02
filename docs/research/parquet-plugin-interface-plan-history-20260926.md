# Original Parquet interface and performance plan

Archived on 2026-09-26 during documentation cleanup. This preserves the
pre-cleanup text, with relative links rebased; it is historical evidence, not
current implementation instructions. Current entry: [PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md](PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md).

Original UTF-8 SHA-256: `e511bf7bd8bf06e950c902cf22ff24f979ae1706d2ac29d022d420821aa84451`.

---

# Parquet plugin interface and performance plan

**Status:** Execution plan, 2026-09-23. [Map #422](https://github.com/prisena/prisena/issues/422)
tracks the work. [P01 #423](https://github.com/prisena/prisena/issues/423)
landed in [PR #424](https://github.com/prisena/prisena/pull/424).
[P02 #425](https://github.com/prisena/prisena/issues/425) has a completed
[local acceptance record](parquet-plugin-p02-acceptance-20260924.md)
and a [diagnostic contract](plugin-performance-diagnostics-v1.md).
[P03 #444](https://github.com/prisena/prisena/issues/444) has a completed
[local scoped-runtime acceptance record](parquet-plugin-p03-acceptance-20260924.md).
[P04 #455](https://github.com/prisena/prisena/issues/455) landed with its
[second-process native record](parquet-plugin-p04-second-process-native-acceptance-20260925.md).
[P05 #479](https://github.com/prisena/prisena/issues/479) has a
[private Run acceptance record](parquet-plugin-p05-acceptance-20260925.md)
on ordinary automated tests; the owner waived its native WKWebView check on
2026-09-25, so that check is unmeasured rather than passed. P06
[#488](https://github.com/prisena/prisena/issues/488) has an
[independent-plugin acceptance record](parquet-plugin-p06-acceptance-20260925.md)
under the same waiver. Its conformance plugin is implemented as the
non-shipping `parquet-verifier`. P07 [#492](https://github.com/prisena/prisena/issues/492)
has a [lazy-page record](parquet-plugin-p07-lazy-pages-20260925.md)
with before/after bundle evidence. Its native cold/warm startup, first-use and
WKWebView samples were waived by the owner and are unmeasured. P08 is
[deferred on measured evidence](parquet-plugin-p08-result-path-decision-20260925.md).
At the then-effective 2 MiB Parquet result capacity, the Worker, Host and
frontend result stages totalled about 30 ms. After
[#498](https://github.com/prisena/prisena/issues/498) the default capacity is
8 MiB. At that capacity the previously measured Worker/Host/frontend stages
totalled about 79 ms; the then-unmeasured WKWebView bridge share was
extrapolated at 240 ms. P09 [#500](https://github.com/prisena/prisena/issues/500) has a
[migration cleanup record](parquet-plugin-p09-migration-cleanup-20260925.md)
and a [record of its exact candidates](parquet-plugin-p09-candidate-20260925.md)
with passing automated gates. Its [final local native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
now measures the 8 MiB path: the complete WebView `resultBridge` median was
63 ms across 20 warm samples, so the earlier bridge-only extrapolation was
not confirmed. P08 remains deferred; distribution and an agreed release
performance budget are separate. Starting baseline: `main@2295e5e`.

This is the next implementation round after #400/#410. It refines the remaining
interfaces and acceptance work under [ADR-0151](../decisions-archive/0151-select-complete-format-plugins-with-isolated-processes.md),
not a new plugin product model. The earlier [refactor record](PARQUET_PLUGIN_REFACTOR.md)
and [native report](parquet-plugin-native-acceptance-20260923.md) retain
their dated results and limitations.

## Outcome

A complete Parquet plugin should implement its private File/Run model and
presentation through a small, scoped interface. Adding another Parquet
implementation must not require knowledge of the Workbench reducer, another
plugin's private DTOs, or a fixed set of Run pages. Native performance and
failure claims must have reproducible evidence tied to a source commit and
application receipt.

The existing product decisions remain in force:

- Repository-owned, statically compiled frontend/backend plugins; Parquet and
  necessary shared interfaces only. Other formats retain their development
  implementations, contracts, fixtures and private-child inspection.
- One lazily started application-level RPC process per plugin, shared across
  its owner-bound Sessions and Windows; resource limits remain per plugin.
- Mandatory Open and optional metadata Preview, data Preview, Query/Run and
  Generate. Missing capabilities stay visible and explained.
- Defaults affect new independent requests. Accepted work, Sessions, Reopen,
  Open Latest and immutable Runs retain the original Plugin Binding.
- Required validation before Session publication; complete Query execution
  before a successful Run; validated create-only Generate publication.
- Host-owned authority, cancellation, correlation, focus, fixed Tool placement,
  theme and accessibility; explicit recovery without automatic task replay.
- Shared frontend rendering environment with local File/Tool/Run failure
  containment. Dynamic installation, OS sandboxing, arbitrary Tool registration,
  new persistence, signing/notarization and remote-release acceptance are not
  added by this plan.

## Starting evidence and gaps

The existing staged packages establish distinct plugin identities/processes,
frozen bindings, unavailable-capability presentation and insertion/removal of
unique assets. The 2026-09-23 report also records native wide-file Query and
Generate readback. These results remain useful regression evidence.

The next round addresses five concrete gaps:

1. [`FormatSessionIORuntime`](../../src/formats/frontend/types.ts) exposes global
   Workspace reads and dispatch. The plugin has more knowledge and mutation
   surface than its own Session requires.
2. Shared Session state, File routes and `QueryResult` still contain private
   format/evidence details. [`ParquetPluginCapabilities`](../../src/formats/frontend/pluginCapabilities.ts)
   is coupled to concrete decoders and presentation component signatures.
3. `parquet-basic` and the insertion probe reuse the default Parquet frontend
   and adapter. They prove composition but not independent private data models
   or simultaneous execution by two capable plugins.
4. Native frame/interaction delay, RPC counts/bytes, split transfer/decode time
   and peak resources are unmeasured. Existing AX/capture wall observations
   cannot substitute for these measurements.
5. Selected heavy frontend contributions are imported eagerly, and fetched
   results are assembled and decoded as complete JSON values. Their actual
   startup, latency and memory cost must be measured before changing transport.

## Proposed implementation choices

Use Host-managed lifecycle/content slots with plugin-owned typed state and
reducers. This preserves a single authority for Workspace and Editor Window
projection instead of introducing an unrelated external store for each
plugin. Host adapters enforce the scope; plugins do not receive the global
Action union under another name.

Associate private state, routes and decoded results through the plugin's typed
registration. Encapsulate heterogeneous types at the generated registry seam;
do not spread `any`, unchecked casts or arbitrary JSON through callers. Values
crossing native or Editor Window serialization still need explicit bounded,
versioned validation and the exact producer profile.

Use plugin-qualified private route values whose stable keys and validation
belong to the plugin. The Workbench owns Tab identity and navigation lifetime.
It does not extend a global route union for every private plugin page.

The Host keeps the common Open/Run identity, ownership, Target Revision,
execution/evidence coverage and lifecycle envelope. The plugin owns the
private presentation model and page list. Shared Results, Plans and Arrow
views remain optional reusable modules. The default Parquet plugin preserves
its current full structural Open validation; a separate Open-only plugin can
implement the accepted minimum Open contract without a full metadata model.

The state-storage and private-route choices are recorded in
[ADR-0153](../decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)
under P01. They do not reopen the owner's Q1–Q15 decisions.
Any later change to Run publication, source authority or durable storage would
require its own explicit decision rather than being hidden in an optimization.

## Delivery map

There are eight required work packages and one conditional package, P08. Use
one focused PR per row; P02 or P06 may split into two PRs if instrumentation or
the native harness is too large to review together. Every intermediate merge
must retain one working production path and a named, bounded migration adapter
where needed.

| Task | Deliverable | Depends on | Required completion evidence |
| --- | --- | --- | --- |
| P01 | Contract and migration ownership; implementation ADR; import-rule gate | — | Host/private fields, route ownership and cleanup semantics specified; the gate distinguishes the new plugin interface from named legacy adapters |
| P02 | Bounded diagnostics, timing/counters and reproducible native baseline | — | Same-build phase samples, byte/call counts and resource observations; data redaction and instrumentation-overhead checks; baseline retained before P03 migration |
| P03 | Session/Tab-scoped frontend runtime and lifetime | P01, P02 baseline | Complete Parquet code has no global Workspace read/dispatch; cross-Session access and late completions are rejected; same-Session Tabs keep independent interaction state; closing one owner preserves others |
| P04 | Plugin-owned Open/File/Session state, routes and Preview | P03 | A private File page and minimum Open payload require no Host union/reducer edit; default Parquet behavior and private table children regressions pass |
| P05 | Common Run envelope plus private result model and page list | P04 | A Query plugin can omit Plans/Arrow and use a different private result; old Runs remain immutable and readable after default change or Worker loss |
| P06 | Independent non-shipping Parquet verification plugin and reusable conformance suite | P04, P05 | Independent adapter/schema/state/routes/decoder; representative capability variants; real staged A+B execution, ownership, cancellation and output readback |
| P07 | Lazy loading for selected heavy frontend pages | P02, P05, P06 | Initial module/chunk evidence and before/after native samples; usable first visit and local chunk-load failure recovery; no process startup from declaration inspection |
| P08 | Result transfer/decode improvement, only if measurements justify it | P02, P06, P07 | Identified material cost, repeatable improvement and preserved bounded immutable Run semantics; otherwise record the deferral and omit this PR |
| P09 | Final native matrix, acceptance report and migration cleanup | P03–P07, P08 when taken | Exact candidate and receipt; all required correctness/native/performance gates pass; obsolete standalone-Parquet paths removed; current documentation reconciled. Blocked or unmeasured required gates keep P09 incomplete |

```mermaid
flowchart LR
  P01[Contract and import rules] --> P03[Scoped runtime]
  P02[Diagnostics and native baseline] --> P03
  P03 --> P04[Private File and Session]
  P04 --> P05[Private Run]
  P04 --> P06[Independent verification plugin]
  P05 --> P06
  P02 --> P07[Lazy heavy pages]
  P06 --> P07
  P07 -. Measured need .-> P08[Result path optimization]
  P07 --> P09[Final native acceptance]
  P08 --> P09
```

P01 and P02 can be prepared independently. Define the verification plugin's
different payloads and scenarios during P01, then bring them into each new
interface as it lands; P06 is the complete executable gate, not the first time
the interface encounters a second design. Capture the dual-execution baseline
after P06 and before P07/P08. P05's result/decoder design can be prepared after
P03, but merges after P04. Merge shared state/type changes sequentially to
avoid competing ownership implementations.

## Task details

### P01–P03: small scoped interfaces

- A Session context is minted by the Host for one Plugin Binding and one
  Session. It offers that Session's shared evidence snapshot, narrowly typed
  evidence changes, already-bound operations and bounded diagnostic events.
  A separate Host-minted Tab context owns navigation, focus and that Tab's
  private interaction changes. Two Tabs of one Session must not overwrite
  each other's routes or interaction state.
- Plugin calls do not choose an arbitrary `sessionId`, Window or producer.
  Host-side ownership/epoch validation remains authoritative even when the
  frontend context was previously valid.
- Scope cleanup covers pending frontend work, subscriptions and timers.
  Renderer unmount, Tab close, last-Tab Session close, owner Window close and
  Worker loss have distinct effects. Moving a Tab does not close its Session.
- An AbortSignal/cancellation scope is a frontend lifetime mechanism; it does
  not assert that the native Job has drained. Keep the existing native
  cancellation/disposition protocol and publication arbitration.
- Import checks prohibit complete plugin modules from depending on global
  Workspace reducer/action types or another plugin's private implementation.
  Explicit legacy adapters have narrow allowlists and removal conditions.

P01's `bun run plugin-imports:check` follows each V2 plugin's declared
frontend entries through local frontend and plugin-owned component imports.
It checks type-only imports, re-exports and literal dynamic imports without
executing plugin code. New private components live in that plugin's own
`src/components/<pluginId>/` directory; shared presentation directories and
Workbench visual helpers are explicitly listed. New complete plugins cannot
import global Workspace state/actions, raw native API entry points, unscoped
Workbench modules or
another plugin/legacy format's private frontend. The exact temporary
global-state/native API imports in the public frontend contract and default
Parquet module/Session I/O are removed by P03–P04. The existing
`parquet-basic` frontend/component alias and disposable probe alias are
removed by P06. V1 development formats retain their legacy adapter and are
outside this new import gate. This static dependency check is implementation
hygiene; native source authority remains independently enforced.

### P04–P05: private state and evidence ownership

- Move standalone Parquet metadata, pending reads, Preview/detail state and
  private routes behind its typed registration. Keep shared Session evidence
  separate from per-Tab interaction state.
- Preserve owner-Window and Editor Window synchronization with bounded,
  validated plugin projections and the existing owner command ingress. An
  Editor realm belonging to the same Workspace may operate that owner's
  Session through this validated ingress; it does not run a second Workspace
  reducer, become an independent source owner or directly duplicate native
  reads. Another owner Workspace must not use those Session handles.
- Preserve Paimon/Iceberg/Delta/Hudi private Parquet children through the
  explicit legacy child adapter. They never select the user's standalone
  Parquet default. Exercise a development selection without standalone Parquet.
- Replace the requirement to produce the common `QueryResult` and fixed
  `RunRoutePage` union with private result/page contributions. Merely making
  all existing fields optional does not complete this task.
- Retained successful Run content remains available without a live Worker.
  Missing evidence does not create fake Plan/Arrow pages, and later failures
  do not overwrite earlier Runs. Its presentation scope binds to the immutable
  Run identity and does not require a live Session context.
- Replace obsolete implementation-coupled tests with tests crossing the new
  interface; avoid keeping two parallel production state owners.

### P06: a different implementation proves the seam

Use a development-only `parquet-conformance` contribution with independent
native adapter, exact profiles, private DTOs, frontend state and routes. It may
reuse public leaf readers/writers, DataFusion and UI primitives, but cannot
alias the default Parquet frontend/adapter or import its private decoder/state.
Its Query owns a distinct Summary/Rows model with no Plans/Arrow. Its small
Generate operation produces real create-only Parquet output that is read back.

Validate all 16 declarations formed by mandatory Open plus four optional
capability groups. Compile representative real packages: Open-only, data
Preview without Query, Query without Plans/Arrow, Generate, and all capabilities.
Do not multiply native builds for every declaration permutation.

Keep the existing insertion/removal asset gate and extend it to the independent
contribution. Only declared plugin source, ordinary build inputs/configuration
and generated composition may change. No handwritten Host business dispatch
or production fault-injection backdoor is allowed. Deterministic pause/failure
controls belong solely to the non-shipping verification plugin.

### P02 and P07–P08: measurements guide optimization

Diagnostic records are bounded and local, with explicit developer enablement
and a safe export path. Fields use an allowlist: operation kind, correlation
IDs, plugin/epoch, safe code, durations, counters and sizes. Exclude raw SQL,
data values, filesystem paths, object keys, raw exception text and credentials.
Exercise secret sentinel values, truncation, lifecycle cleanup and recording
overhead before using the records as acceptance evidence.

Measure input/first feedback, Host acceptance and queueing, Worker execution
and serialization, RPC transfer, Host reassembly, Tauri return, JSON decode,
plugin normalization, state commit and first usable render. Each process uses
local monotonic durations; never subtract timestamps from different process
clocks. Record actual RPC counts/bytes and cancel feedback/drain separately.
Existing Query `durationMs` is not an end-to-end measurement.

For lazy loading, keep manifests, admission facts and lightweight pending
content available synchronously. Start with heavy Generate, Plan and Arrow
pages. Handle module-load rejection through the existing local failure surface;
closing/moving Tabs during loading must not publish into an obsolete scope.
Evaluate first-use latency as well as startup improvements.

For P08, begin with the measured expensive stage: redundant conversions,
non-visible evidence decoding or retained-result partitioning. Arrow IPC,
binary bridges and background decoding are options, not commitments. All
published Run content must already have passed complete bounded validation and
remain Host/frontend-owned after Worker loss. Lazy access to a successful Run
must not reintroduce a dependency on a live Worker or publish a partial Run.

## Native measurement protocol

- Fix source commit, application/package receipts, selected plugins, fixture
  hashes, build profile, machine/macOS, viewport/theme and frozen policies.
  Prefer a local release-profile performance run; keep development-profile
  observations separate. Signing/notarization remains a separate gate.
- Reuse the 6,000-row fixture and the 96,000-row × 128-column wide fixture.
  Add metadata-heavy and near-configured-result-capacity cases, 10–20 Tabs,
  multiple owner Windows and an Editor Window sharing its owner Workspace.
- Separate cold startup and warm-cache samples. Start with at least 5 cold and
  20 warm observations for relevant scenarios; retain raw samples and report
  median/p95 with the limited tail-sample resolution clearly stated.
- Measure Host, associated WebContent and each plugin Worker, including CPU,
  startup and sampled peak physical footprint/RSS where supported. Explain
  memory compression and sampling limits; idle RSS is not a peak-memory result.
- Detect WKWebView performance API support. Use supported timeline marks,
  animation-frame intervals and native profiling evidence; unsupported
  long-task APIs remain unavailable rather than being reported as zero.
- Observe A Query+B Query, A Generate+B Generate and A Query+B Generate with
  both jobs actually running. Use deterministic barriers/phase acknowledgements,
  not a fixed sleep or two fast completions as proof of concurrency.
- Agree the regression budget from the measured baseline before accepting an
  optimization. Report user-visible total time, frame/interaction delay,
  transfer/decode and resources together. The old report's investigation
  triggers are not release SLAs. Aggregate resource observation adds no global
  queue or application-wide task permit.

## Correctness and acceptance matrix

| Area | Required observation |
| --- | --- |
| Declaration/profile admission | Missing Open, contradictory handlers, missing renderer/decoder, wrong profile/schema/factory/hash fail before usable activation; absent operations issue zero calls |
| Private state and payload | A/B can use different models; wrong-producer, malformed, oversized or wrong-version data cannot publish a successful Session/Run or mutate another scope |
| Ownership | Same-window cross-plugin, same-plugin cross-Session, cross-owner-Workspace and stale-epoch handles/results/cancels are rejected without changing the victim. The same owner's Editor realms remain functional through validated owner ingress; same-Session Tabs retain independent routes/interactions |
| Frozen defaults | Switch during accepted waiting/running Open and Generate; existing work stays bound and new independent work adopts the new default |
| Failure and cancellation | Terminate A separately during Open/Preview/Query/Generate; B continues; Retry creates a fresh epoch with no replay; old cancellation cannot affect the new epoch |
| Complete publication | Invalid Open has no Session; incomplete Query has no successful Run; Generate cancellation/crash preserves truthful notPublished/published/unknown disposition and never overwrites existing output |
| Immutable evidence | Old A/B Runs retain their own renderer/profile/content through later Query failure, default changes, Session loss and Worker restart |
| Generated outputs | Both plugins' complete selected output sets are checked for schema/count/values by an independent reader and ordinary native Open/Preview; existing same-name destinations remain intact |
| Local rendering | Independent B File/Tool/Run and chunk-load failures leave A, settings and other regions usable; retry preserves source/Session ownership and obeys focus/reduced-motion rules |
| Cleanup and composition | Owner close preserves other owners; task processes/resources are reaped on success/failure; insertion/removal restores default source/resource closure |

Use pure/frontend interface tests for deterministic state, actual staged
packages for process/RPC/authority, and actual WKWebView for native interaction
and performance. Representative light/dark, narrow-window, reduced-motion and
keyboard cases remain required. Browser Mock proves presentation only.

## PR, test and reporting discipline

Track this execution under [map #422](https://github.com/prisena/prisena/issues/422).
Create each later task issue as its work begins, and link its individual PR.
Existing #400/#410 records remain historical. Continue the owner's
task-scoped PR-and-merge workflow, with every PR containing its relevant
validation and an updated account of what is implemented versus verified.

Run focused tests per change, generated/selection/import gates for composition,
frontend type/build gates for UI work, and the appropriate locked Rust/rustfmt/
Clippy checks for Rust work. The final candidate additionally runs full frontend
and locked workspace tests, both-target engine-free Host graph, all required
selection profiles, the real staged-package suite and native matrix. An ignored
integration test counts only when it was explicitly executed with real packages.

Report every gate as passed, failed, blocked or not measured with its candidate
identity. The owner's existing authorization permits local validation while
GitHub Actions billing is unavailable; an equivalent successful local command
can supply evidence, while an unstarted CI job itself cannot. Failed external
Silo attestation, remote-release or distribution checks remain explicit and
cannot be relabeled as passed by this local Parquet work.

P09 removes superseded standalone-Parquet migration paths, retains named legacy
format/child adapters, and reconciles current status in AGENTS.md, composition,
frontend/native interfaces and the build plan. Keep historical receipts intact.
Do not close a required native or performance task while its stated gate is
still blocked or unmeasured. P08 may be explicitly deferred when measurements
show no material opportunity; that is a documented optimization decision, not
an unperformed required acceptance test.

Rollback remains a task-scoped source revert and rebuilt artifact. Do not add
runtime provider fallback, migrate an old Session to another plugin or loosen
profile/authority validation to make a transition pass.
