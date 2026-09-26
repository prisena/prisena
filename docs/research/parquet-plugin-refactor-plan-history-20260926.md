# Original Parquet plugin refactor plan

Archived on 2026-09-26 during documentation cleanup. This preserves the
pre-cleanup text, with relative links rebased; it is historical evidence, not
current implementation instructions. Current entry: [PARQUET_PLUGIN_REFACTOR.md](../PARQUET_PLUGIN_REFACTOR.md).

Original UTF-8 SHA-256: `8886a61d19c8ef8fe9f5bf019c84372a5e38ea104339a8f5bc1b4d1bb0400d49`.

---

# Parquet plugin refactor

> **Status, 2026-09-26:** the #400 runtime round landed with the dated
> [#410 report](parquet-plugin-native-acceptance-20260923.md). The
> [#422 interface round](../PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md)
> completed P01–P07 and deferred P08 on measured evidence. P09's
> [final local native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> passed on exact release-profile packages. This plan below is the original
> record; distribution and an agreed performance SLA are separate.

> **Accepted implementation plan, 2026-09-22.**
> [ADR-0151](../decisions/0151-select-complete-format-plugins-with-isolated-processes.md)
> records the owner's decisions. Work starts from the existing one-Worker
> application and partially migrated ADR-0150 frontend. None of the target
> behaviors or gates below is claimed complete by this document.

Track the work in [Parquet plugin refactor map #400](https://github.com/prisena/prisena/issues/400).
The decision and this plan are recorded under [#401](https://github.com/prisena/prisena/issues/401).

## Outcome and boundary

Provide complete, statically compiled plugins for Parquet, with separate
`formatId` and `pluginId`, one backend process per plugin, and configurable
defaults for newly accepted Open/Generate requests. A plugin always owns Open
and may own Metadata Preview, Data Preview, Query including Run presentation,
and Generate. All standard capability entries remain visible; missing entries
are disabled with a precise explanation and perform no operation.

The native Host remains engine-free and owns authority, verified composition,
process supervision and generic lifecycle. The frontend Workbench owns the
page framework, Windows, Tabs, Tool layout and common interaction rules. Plugin
backends own source interpretation, execution and calculations that grow with
source data; their frontends own interaction and bounded presentation, including
loading content. File, Tool and Run rendering failures remain local.

Only Parquet and necessary shared interfaces are in the migration. Preserve
the other formats' implementations and regression assets as deferred source.
No dynamic installer, new production format claim, application-wide total task
concurrency limit, automatic retry/replay or cross-plugin Session transfer is
part of this plan.

## Verified starting point

- Source manifests generate frontend registration and build-selection facts,
  but the generator still cross-checks a fixed format catalog; Worker assembly
  and target identities remain manually enumerated.
- The frontend registry permits one module per target kind and one owner per
  Function. File rendering crosses the module interface; shared Session state,
  action composition and native/Mock adapters still know individual formats.
- Query/Run routing, Results and Arrow pages are Workbench-owned, and the native
  Query client accepts a DataFusion-specific private result. The common Query
  envelope already records exact Worker/Target/Engine binding, settings and
  result coverage and can remain beneath plugin-owned decoding/presentation.
- Open and Query already have shared loading feedback. There is no complete
  plugin loading-presentation contract or File/Tool/Run render-error boundary.
- Default build configuration selects only Parquet inspection, Query and
  generation. Existing Browser Mock/selected-bundle and dated native gates
  remain evidence for that baseline, not acceptance of the new model.

See the [composition checkpoint](../FORMAT_PLUGIN_COMPOSITION.md),
[native authority/lifetime interface](../FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup interface](../FORMAT_PLUGIN_STARTUP.md),
[frontend availability interface](../FORMAT_PLUGIN_FRONTEND_INTERFACE.md) and
[build plan](../APPLICATION_BUILD_PLAN.md). ADR-0151 governs the explicit changes
to their prior composition and ownership assumptions; unchanged source grants,
epoch fences, receipt/publication rules and dependency policies remain in force.

## Interface ownership

| Module | Interface | Responsibility |
| --- | --- | --- |
| Source composition | Validated plugin manifests and generated registrations | Plugin identity, format identity, required Open, optional capabilities, exact frontend/backend/profile/asset closure |
| Application settings | One Default Plugin Selection per format for new Open and new Generate | Select only an admitted plugin; publish committed selection without changing accepted work |
| Native Host | Scoped source/output acceptance, RPC and Plugin Binding | Authority, owner correlation, lazy startup, result admission, epoch fencing and manual recovery |
| Plugin backend | Plugin-qualified operations and private result profiles | Validate Open; own Sessions, data-dependent calculation, reads, Query and Generate |
| Plugin frontend | Typed local state, capability views, File/Run routes and Tool content | Decode private evidence and provide bounded presentation, actions and loading content |
| Workbench | Generic Tab/Tool/Run mounting and lifecycle | Layout, focus, shared controls, local render-error boundaries and immutable delivered-result ownership |

The registered capability list describes what a plugin implements. The standard
entry list describes what the product can explain. Absence is represented as
`notProvided` presentation, not a fabricated executable declaration. A compiled
plugin's missing Query can therefore have a disabled Query entry without a
Query Function, result decoder, engine profile or generated Run page.

Common UI components may be reused by plugins without registering another
public plugin. A backend may also privately reuse a reader or writer library;
that reuse grants no standalone capability or shared process identity.

## Phased implementation

Each phase is independently reviewable and leaves one active production path.
Temporary adapters must be named and tracked; they are not automatic fallback
providers. Do not mark the complete plugin interface implemented while a phase
still requires hand-written Workbench changes to add another Parquet plugin.

| Phase | Deliverable | Required exit evidence |
| --- | --- | --- |
| 1. Freeze the model and protect failure boundaries | [Record the decision #401](https://github.com/prisena/prisena/issues/401); add [File/Tool/Run render-error isolation #408](https://github.com/prisena/prisena/issues/408) and [Query result payload limit failure #409](https://github.com/prisena/prisena/issues/409) | An injected content exception leaves unrelated content and the Workbench usable; reset changes no source or Session ownership; exceeding Query result payload capacity fails that Job without a successful Run while its Worker and Session remain usable |
| 2. Separate plugin identity and capability composition | Establish [plugin identity and routing #402](https://github.com/prisena/prisena/issues/402) and [capability manifests #403](https://github.com/prisena/prisena/issues/403), with exact private profiles and required/optional capability contracts | Two Parquet Plugin Identities coexist; undeclared capabilities issue zero calls; contradictory/missing frontend/backend entries fail before activation |
| 3. Isolate backend processes and bind accepted work | Build [one lazily started process per plugin #404](https://github.com/prisena/prisena/issues/404), sharing its capacity across owner-bound Windows/Sessions; apply [default selection and frozen bindings #405](https://github.com/prisena/prisena/issues/405) before waiting; retain per-plugin policies | Concurrent startup coalesces per plugin; separate plugins run independently; owner close, late completion and epoch loss remain fenced; no application-wide task permit is added |
| 4. Complete the Parquet frontend contribution | Move [Parquet typed state/actions, adapters, File/Preview/navigation, Query and Run presentation #406](https://github.com/prisena/prisena/issues/406), including Generator options; add [loading contributions, Query progress and cancellation #407](https://github.com/prisena/prisena/issues/407) | Shared callers mount by Plugin Binding; Parquet behavior and completed-evidence ownership survive; bounded interactions do not reread on render or Tab moves |
| 5. Prove selection and capability variation | Add [a non-shipping second Parquet plugin and capability-limited variants #410](https://github.com/prisena/prisena/issues/410); exercise [default selection #405](https://github.com/prisena/prisena/issues/405) and original-plugin Session-derived operations | Default switches affect only new independent Open/Generate; old Sessions/Runs and accepted work stay bound; explicit Reopen/Open Latest retain the original plugin |
| 6. Accept native behavior, exclusion and performance | Complete [native process/lifecycle/readback and presentation/performance gates #410](https://github.com/prisena/prisena/issues/410); finish composition/asset/receipt proof and remove temporary Parquet adapters | All scenario rows below have dated evidence; omitted plugin artifacts disappear; no unsupported performance or release claim follows from Browser Mock |

The verification plugin may reuse deterministic Parquet fixtures and shared
components, but must have a distinct identity, process and frontend
contribution. A different display name for the same registered instance does
not prove two-plugin composition. Verification-only contributions stay outside
the default shipping catalog.

## Frozen selection rules

| Operation or object | Plugin choice |
| --- | --- |
| New independent Open | The format's current committed default plugin, frozen at host request acceptance |
| New Generate | The format's current committed default plugin, frozen at host request acceptance |
| Accepted request waiting for startup or admission | Its already frozen Plugin Binding |
| Existing Session read, Preview or Query | The Session's original Plugin Binding |
| Explicit Reopen or Open Latest Revision derived from a Session | The original Plugin Identity, with fresh authorized source/Revision and epoch binding where required |
| Delivered Run and generated-output provenance | The exact contribution and profiles that produced the evidence |
| Default plugin unavailable or missing a capability | An explained unavailable outcome; no automatic provider fallback |

These rules follow from Session ownership and source authorization. Changing
the default never revokes an otherwise live old plugin merely because it is
no longer preferred. Plugin retry restores only availability; a user must
explicitly Reopen, rerun or create a new generation request. Normal new Open
is the way to inspect the source through a different selected plugin.

## Acceptance matrix

| Scenario | Required observation |
| --- | --- |
| Two Parquet plugins | Both can be admitted with distinct identities and private profiles; each frontend matches only its own backend and each backend has its own PID/epoch |
| Open-only plugin | Open completes with validated source/Revision identity and an opaque Session; Metadata Preview, Data Preview, Query and Generate remain visible but disabled and explained |
| Optional capability variation | Data Preview without Query is honest; missing Plans/Arrow do not create synthetic evidence; missing capability actions perform zero native calls |
| Default switch during waiting/running work | Previously accepted Open/Generate and current Session operations remain on the old plugin; only newly accepted independent operations select the new default |
| Existing Run after a switch | Its original plugin renderer, profiles and bounded result evidence remain intact; no redispatch or reinterpretation occurs |
| Multiple Windows | One plugin process serves independent owner-bound Sessions across Windows; one owner closing does not invalidate another's live Session |
| Lazy startup | Recognition, menu render and availability inspection start no process; simultaneous authorized requests start one process per plugin |
| Backend failure | Kill one plugin during Open, Preview, Query and Generate; only its epoch loses callability; other plugins and the host remain usable |
| Explicit recovery | Retry creates a fresh epoch; old Jobs never replay; Reopen/Open Latest retain the original Plugin Identity; old references and late completions are rejected |
| Frontend failure | Inject exceptions separately in File, Tool and Run content; only the failed region changes to a recoverable error surface; unrelated Tabs/Tools, focus and settings remain usable |
| Complete publication | Invalid Open publishes no Session; incomplete/invalid Query publishes no successful Run; Generate validates the full batch before create-only publication, with honest cancellation and unknown-disposition handling |
| Native output readback | Generate through each applicable real writer and independently reopen/read the output to verify source identities, schemas, expected values/counts and complete selected output coverage |
| Resource isolation | Per-plugin limits, deadlines and frozen policy hold across Windows; pressure in one plugin does not consume a newly introduced application-wide task permit |
| Capability and asset removal | Omitting a plugin removes its unique backend/frontend/Mock/style/asset closure, while explicitly shared libraries remain; default output still supports only Parquet |
| Source/profile/build mismatch | Wrong frontend/backend pairing, profile mismatch, stale generated composition or changed admitted package fails before operation or active-artifact replacement |

Use focused contract and behavior tests for the changed interfaces, relevant
locked Rust/Clippy and frontend checks, and the existing bundle/dependency
audits. The native cases must exercise the actual packaged/staged RPC path,
real source and output authority, process loss/reap and multiple Windows.
Browser Mock validates presentation and deterministic state transitions only.

## Performance and loading acceptance

Record a reproducible baseline before moving the Parquet path and compare the
same fixture, build profile, macOS hardware, viewport, theme and cold/warm state
afterward. Use representative large Parquet metadata and bounded data pages,
plus two active plugins, to make process and frontend costs visible.

Measure native time to first loading feedback, ready File view, Preview page
and completed Run; frontend long tasks and interaction/animation frame delays;
RPC count and payload bytes; and per-plugin process startup, CPU and memory.
Separate backend execution time from frontend decode/render time. Include
simultaneous work and a default switch, without conflating warm cache gains
with architecture improvements.

Verify loading state appears while work is outstanding, existing Tabs remain
interactive, cancellation is available at the accepted boundary, and reduced
motion plus keyboard/screen-reader state remain correct. Rendering, hover,
moving a Tab and showing a retained Run must not start data reads. A spinner
alone is not evidence of responsive rendering.

Acceptance reports must include fixture sizes, commands, distributions or
repeated observations, comparison to the recorded baseline, and any material
regression. This decision sets no invented millisecond target or performance
percentage. Agree any numerical release threshold from measured product needs
before claiming that threshold passed; native timing and resource evidence
cannot be inferred from a successful build or Browser Mock.

## Current status

The #410 local macOS acceptance record is in
[Parquet complete-plugin acceptance, 2026-09-23](parquet-plugin-native-acceptance-20260923.md).
A disposable third-plugin insertion/removal gate proved generated native and
frontend composition plus emitted JS/CSS/SVG removal. The staged A+B native
package exercised distinct PIDs, frozen default/Session/Run bindings, B's
Open-only explanation, multi-Window reuse, A failure/retry/Reopen and A Generate
publication/readback while B stayed live. A 96,000-row × 128-column fixture
exposed and fixed DataFusion's legitimate same-file range splits being rejected
by the guarded Parquet source; the real Worker and native wide Query now pass.
The report records same-fixture baseline/candidate wall observations and
provisional local regression triggers. Frontend long-task/frame telemetry,
exact RPC byte accounting and peak process memory remain unmeasured, so no
numerical release threshold or distribution acceptance is claimed.

The #407 working slice adds plugin-owned Open, data Preview, Query and Generate
loading content within shared lifecycle controls. Parquet metadata routes keep
their plugin-owned pending sections. A Query File Tab observes the exact native
Job state, phase and available counters, retains its attempt identity and can
cancel that Job, including DataFusion compute after the source read. A cancel
acknowledgement cannot turn a completed successful Job into a canceled Run;
late callbacks cannot publish into another attempt. The real compute-heavy
Worker regression, 1,947 frontend tests, 15 selected-bundle profiles and
focused native presentation/cancel gates pass. The final two-plugin, failure
and performance matrix remains #410.

A native three-way Parquet cross join exposed a DataFusion scheduling edge:
without a bound on Join output batches, the engine could hold one poll past
the Worker cancel-drain deadline. The Host correctly failed only that plugin
epoch, leaving an older delivered Run readable, but the old Session was lost.
The Parquet Query adapter now enables DataFusion's Join batch-size enforcement
and wraps CrossJoin physical operators with DataFusion's cooperative scheduler.
The exact plan used for execution and terminal evidence includes those wrappers.
The user's frozen Query settings and other formats' execution configuration
remain unchanged. A real Worker test cancels after three seconds of the same
three-way Join, publishes no Run and keeps the Session queryable. The rebuilt
native two-plugin app (receipt
`d2a2b2915152ff3904888af15039d523125b170e3677f0f02189ee3eb37d66b5`)
then canceled that Join without losing its Worker, ran `COUNT(*) = 6000` in the
same Session, and kept an older completed Run readable and free of a later
Query error marker. Light and dark loading, a 1080×734 narrow-window layout,
and macOS Reduce motion with its original off setting restored were checked.
The pinned Silo script could not reach its external attestation service on
this candidate (three transient EOF attempts); no Silo pass is claimed for
#407. GitHub Actions also did not start its job because of repository billing.

The #406 frontend checkpoint moves Parquet File, metadata Preview, data Preview,
Run and Result Tool rendering, and accepted Generate page selection through the
producing plugin. Session data projection, action binding, Section navigation,
Breadcrumb/Outline links and read adapters now resolve that producer rather
than the current default or a statically chosen Parquet module. The Parquet
contribution decodes its own private Query result; the shared client retains
only Job/Run identity and the legacy development-format adapter. The registry
rejects complete plugins missing their state, action, read or navigation
methods. Bounded pending/page state and host Window/Tab/Job lifecycle remain
shared, including Parquet-backed private children of table formats. The focused
two-plugin native File/Query/Generate smoke and pinned local Silo gate passed;
the final extension/performance matrix remains separate. This landed in
[PR #419](https://github.com/prisena/prisena/pull/419).

The #405 implementation adds a schema-V5 application setting for the whole
Parquet default. A native read of the committed setting resolves and freezes
new independent Open/Generate provider selection before picker or lazy-start
waiting; Session-derived Open Latest and existing File/Run presentation stay
producer-scoped. The Settings window lists selected plugins and all five
capability groups, and absent operations remain visible with disabled reasons.
Migration, concurrency, stale-frontend selection, no-call and restart tests
pass. The focused native two-plugin default switch, restart and Session binding
smoke passed. The final performance matrix remains #410. This landed in
[PR #418](https://github.com/prisena/prisena/pull/418).

The #404 implementation resolves one package/cache/executable identity for
each selected Parquet plugin and preserves the other formats' development
Worker. Build configuration V2 names Plugin Identities; V1 maps Parquet to its
same-named plugin. V4 plans/receipts bind the compiled selection, package
artifacts and frontend inputs. The full plugin and non-shipping Open-only
plugin passed real staged-package startup and RPC acceptance: different PIDs,
one A process across two Window owners, cross-owner reference rejection,
owner-close isolation, A termination while B still opens the 6,000-row fixture,
explicit A retry without Session replay, rejection of old references and
complete shutdown/reaping. This is backend process evidence; the later focused
GUI/default switching gate passed under #405, and the final performance matrix
remains #410.
Review additionally exposed the prior aggregate settings acknowledgement gate.
Acknowledgements and dispatch now bind to each registered plugin, including
after one fails; real package Open and real-RPC Query regressions cover a
settings revision committed while A is unavailable and B remains usable. This
landed in [PR #417](https://github.com/prisena/prisena/pull/417).

The #403 implementation adds Parquet V2 source declarations with separate
plugin/format identities, an exact profile binding, mandatory Open and optional
capability groups. Generated native factories and frontend contributions share
the validated source facts. Native catalogs and build plans omit undeclared
Functions even when the associated engine feature is compiled. The frontend
admits multiple same-format plugin modules and selects File, Preview, Run and
response decoders by the Session producer. Tests cover an Open-only plugin,
missing implementations/decoders/renderers, duplicate identities and zero
native calls for unsupported operations. The current typed Parquet evidence
profile and same-name V1 build-selection adapter remain explicit migration
constraints. The later process, defaults and frontend checkpoints above cover
their respective boundaries. This landed in
[PR #416](https://github.com/prisena/prisena/pull/416).

Task #401 landed in [PR #411](https://github.com/prisena/prisena/pull/411),
local render-error isolation (#408) in
[PR #413](https://github.com/prisena/prisena/pull/413), and the Query payload
failure fix (#409) in [PR #412](https://github.com/prisena/prisena/pull/412).
The dated pre-merge record below is retained as evidence from that earlier
combined working tree, not a statement that these PRs remain pending.

### Earlier dated checkpoint evidence

The #402 checkpoint implemented explicit provider-qualified native admission,
cold source acceptance/startup, Session reads/Query/Reopen, collision-free Host
Job/Run handles, and producer-scoped frontend admission. A thin explicit
selection interface uses the verified Worker group as the provider identity;
full plugin manifest composition and persisted default settings were left to
#403/#405. Private Worker IDs are preserved in authoritative evidence.
Independent processes with colliding private IDs and the complete cold startup
chain were exercised through real RPC fixtures. At that checkpoint, production
still contained one packaged Parquet provider and a format-keyed frontend.
The later #404–#406 changes superseded those limitations.

The #402 gate passes 766 locked Rust workspace tests (3 intentionally ignored),
workspace all-target Clippy with warnings denied, 1,909 frontend tests,
type checking, generated startup-identity checking and a development-profile
macOS arm64 application build. An additional response-correlation regression
confirms a malformed Worker snapshot fences its connection while a caller's
invalid receipt does not fence a healthy Worker. The typed Session I/O wrapper
also passes its 62 focused provider/I/O tests after review.

A freshly built native WKWebView smoke opened the repository's 6,000-row
Parquet fixture, read its first 50 rows, ran `COUNT(*) = 6000`, and displayed
Plans and Arrow evidence under a Host Run handle while retaining Worker-local
batch identities. Open Latest created an independent File Tab. Generation
published one five-row REGION Parquet in a disposable local folder; its
independent Open/Preview read AFRICA, AMERICA, ASIA, EUROPE and MIDDLE EAST.
Terminating that app's Worker produced lost Sessions; explicit Retry reached
epoch 2 without reopening them, explicit Reopen restored the selected source,
and the old Run still showed `6000`. Normal Quit reaped the Worker.
The application receipt for this smoke was
`9a7d3cce79af0b6d0e96b851db47be08353fe3d13d9f7e53c1ee5f6db2a3fc33`.
This is focused default-Parquet native regression evidence, not the two-plugin
packaged-application, complete visual/accessibility or performance matrix.

The #402 native smoke and the pre-merge working-tree record below document
their dated checkpoints. They are historical evidence, not the current
runtime status. Complete native/performance acceptance remains #410;
signing/notarization, remote release acceptance and other formats' migration
remain separate work.

### 2026-09-22 pre-merge working-tree evidence

These results were collected from the combined, unmerged implementation
working tree. The initial documentation change lands only #401; implementation
PRs for #402, #408 and #409 are pending. The observations below do not mean
those code changes are present on the default branch, nor that each eventual
PR has independently passed the complete combined-tree gate.

- [#401](https://github.com/prisena/prisena/issues/401): ADR-0151, the conceptual
  glossary updates, this phased plan and the migration entry points are written.
  The decision records target behavior; writing it does not implement that
  behavior.
- [#402](https://github.com/prisena/prisena/issues/402): the first core Host
  Session-routing slice uses qualified routes. Its 23 Host tests and relevant
  Clippy check pass. Tauri's bare-operation preflight has not migrated, and
  multiple providers for the same Parquet target are not enabled. This is a
  routing foundation, not complete plugin identity/composition acceptance.
- [#409](https://github.com/prisena/prisena/issues/409): the real Worker regression
  first reproduced `WorkerLost` when a valid Query's retained JSON exceeded the
  payload budget. Bounded encoding now returns the Job-level `resultTooLarge`
  outcome before constructing a success envelope; the same Session still serves
  retained schema and a later Query. The 13 library tests, 8 real Worker tests
  and relevant Clippy check pass. The writer bounds encoded JSON accumulation;
  it does not bound DataFusion execution, retained-row allocation or process RSS,
  and successful bounded-row retention still requires complete execution.
- [#408](https://github.com/prisena/prisena/issues/408): local File/Run and Tool
  render-error boundaries are connected to the actual rendering paths. The
  frontend suite passes 1,904 tests with 12,432 assertions. The final client
  browser fixture passes 27 assertions using React's client rendering, including
  thrown contribution callbacks, local recovery and zero source-operation calls
  in the exercised paths. A real 86px Tool body first exposed a 118px,
  non-scrollable error card that clipped Retry. The fixed card is 62px high and
  owns its overflow; scrolling reaches the complete Retry button without moving
  the page, and display retry restores the Tool. Focused browser checks passed
  File failure in light/dark at 1080×700, a dark Tool failure with a 120px Bottom
  Panel at 1080×700, and light Run failure at 1280×720. The final production
  frontend build, workspace rustfmt and diff checks pass. These results are not
  SSR evidence or a completed native WKWebView acceptance gate.

The following reproduction requires the #408 implementation checkout; the
browser fixture is not part of the initial documentation-only change.
To repeat the client fixture, start `bun run dev:browser --host 127.0.0.1`
and open `/tests/browser/surface-boundaries.html` on its printed local URL.
The page reports each real client assertion. Add
`?visual=tool&panel=120&theme=dark` for manual small-panel recovery;
`visual=file|run|tool` and `theme=light|dark` select other presentations.
The test-only page is not imported by the production application.
Presentation retry itself has no native operation; existing plugin mount/load
effects retain their ordinary correlation and cache rules.

Collect the starting Parquet performance baseline before the later provider
and process migrations. The dependencies on #410 govern final acceptance, not
the ability to measure this initial buildable baseline.

These pre-merge checks provide evidence for the named implementation slices;
landing and PR-specific validation remain tracked by their implementation
issues. Independent plugin
processes, same-format provider selection, complete Parquet frontend/Run
ownership and the dual-plugin native/performance matrix remain unimplemented
or unaccepted. Other formats' internals remain preserved and outside this
migration slice.
