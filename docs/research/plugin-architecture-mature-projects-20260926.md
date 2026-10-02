# Plugin architecture lessons from mature projects, 2026-09-26

This is a design comparison, not an implementation or a new product decision.
Official upstream documentation was read on 2026-09-26. Local statements are
based on the current composition contract, ADR-0151/0153, source interfaces and
the P09 acceptance record and `main@a9ff8a6a`; dated gate results were not rerun
for this note. This review adds documentation only.

The follow-up [execution plan](PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md) turns
these recommendations into staged changes, dependency and acceptance gates.

## Assessment

Prisena already has the consequential architectural pieces: a complete
frontend/backend contribution, distinct provider and format identities,
application-wide backend processes per plugin, lazy startup, bounded scoped
operations, owner-held private state, frozen producers and immutable delivered
Runs. The immediate opportunity is to make those contracts easier to consume,
evolve and verify as more implementations arrive. A dynamic marketplace or a
general service container would add policy and lifetime work before solving a
demonstrated current problem.

This assessment is an inference from [the current composition](FORMAT_PLUGIN_COMPOSITION.md),
[ADR-0151](../decisions-archive/0151-select-complete-format-plugins-with-isolated-processes.md),
[ADR-0153](../decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)
and [P09's native evidence](parquet-plugin-p09-native-acceptance-20260926.md).

## Comparison

| Concern | Mature-project practice | Current Prisena position | Applicable improvement |
| --- | --- | --- | --- |
| Declaration versus execution | VS Code declares contributions in the manifest and activates extensions on relevant events; its host model distinguishes local, web and remote runtimes. [Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host), [Activation Events](https://code.visualstudio.com/api/references/activation-events) | Generated selection and capability facts remain available without starting a Worker. Plans and Generate already use deferred chunks. | Preserve this split. Add a small executable authoring example proving that capability inspection and rendering cannot start a process, and define budgets for startup and first use. Do not repeat P07 or reopen P08 without a new bottleneck. |
| API evolution | VS Code separates unstable proposed APIs from stable APIs. IntelliJ marks experimental/internal/removal APIs and supplies a binary compatibility verifier. [Proposed API](https://code.visualstudio.com/api/advanced-topics/using-proposed-api), [Plugin compatibility](https://plugins.jetbrains.com/docs/intellij/verifying-plugin-compatibility.html) | Prisena has exact compiled contribution/profile admission and import/conformance gates. Host and selected packages change together; an old Worker is not accepted through a compatibility fallback. | Publish a small author-facing contract surface with explicit supported, experimental and legacy areas. Check its exported surface and illegal imports. Keep exact bundle matching; broad runtime version negotiation is unnecessary while all packages ship together. |
| Authoring depth | Backstage provides higher-level extension blueprints over its low-level extension mechanism; Utility APIs expose typed references to shared functionality. [Blueprints](https://backstage.io/docs/frontend-system/architecture/extension-blueprints/), [Utility APIs](https://backstage.io/docs/frontend-system/architecture/utility-apis/) | Complete plugins have private models, but an Open-only implementation still satisfies the broad frontend module contract. | Offer capability-specific constructors that supply only truthful generic behavior for omitted capabilities. Keep each Session bound to one complete plugin; do not adopt cross-plugin capability mixing or a general service locator. |
| Protocol versus implementation | Terraform runs provider binaries through RPC. Its protocol has explicit compatibility versions, while its framework hides server and handshake details. [Architecture](https://developer.hashicorp.com/terraform/plugin/how-terraform-works), [Protocol](https://developer.hashicorp.com/terraform/plugin/terraform-plugin-protocol), [Provider servers](https://developer.hashicorp.com/terraform/plugin/framework/provider-servers) | Prisena already has separate processes, gRPC and exact package admission. Its shared Parquet frontend contract identity still hashes default-plugin implementation files. | Separate common interface/schema identity from each plugin's implementation/artifact identity. Preserve exact selected-build receipts and rejection of mismatched artifacts. |
| Scope and cleanup | IntelliJ creates lazy services at application/project/module scope, binds coroutine cancellation to service lifetime, and uses parent-child disposables for listeners and other retained resources. [Services](https://plugins.jetbrains.com/docs/intellij/plugin-services.html), [Disposer](https://plugins.jetbrains.com/docs/intellij/disposers.html) | Host-minted Session/Tab leases already have an AbortSignal, currentness check and release. Workbench slots preserve one state/lifetime owner. | When recurring resource-management code warrants it, attach child listeners, timers and subscriptions to the existing shortest scope, with debug counts and cleanup receipts. Do not create a second plugin-owned state/lifetime tree. |
| Failure versus permission boundaries | VS Code's extension host runs with the application's permissions; separation from UI is not a filesystem/network sandbox. [Runtime security](https://code.visualstudio.com/docs/configure/extensions/extension-runtime-security) | Prisena isolates backend failures per plugin and admits scoped source authority. Frontend code remains in the Workbench realm; local rendering failure boundaries do not preempt a synchronous infinite loop. ADR-0151 explicitly promises neither an OS sandbox nor aggregate RSS limits. | Document these three boundaries separately: authority admission, backend failure isolation and frontend render-error containment. Continue trusted compiled contributions. A future third-party-code decision would need its own threat model. |
| Installation and unload | IntelliJ hot unload requires explicitly dynamic extension points and cleanup rules; failure can require restarting the IDE. [Dynamic Plugins](https://plugins.jetbrains.com/docs/intellij/dynamic-plugins.html) | Prisena rebuilds to add/remove code; backend Retry starts a fresh epoch without replay. Delivered Runs retain their compiled renderer. | Keep installation static. Borrow unload-style resource diagnostics for Tab close, owner close and Worker loss, where cleanup already matters. Runtime code replacement would need a separate decision about retained Run renderers and private state. |

The lifecycle recommendations above do not claim that current Prisena leaks.
`PluginSessionLease` and `PluginTabLease` in
[`pluginLifetimeScope.ts`](../../src/workbench/pluginLifetimeScope.ts) already
invalidate stale work. Their public contract does not currently provide a
general child-resource registration method. A minimal helper is justified only
if real plugin code otherwise repeats error-prone registration/cleanup logic.

## Prioritized improvements grounded in current code

The priorities below are design recommendations, not approved implementation
tasks or newly reproduced runtime failures.

### 1. Reduce the minimum complete-plugin interface

The registry requires thirteen frontend methods regardless of optional
capabilities, including `projectData`, `projectPreview` and
`createScopedSessionIO` ([registry.ts, lines 224–241](../../src/formats/frontend/registry.ts)).
Consequently, the independent Open-only plugin returns an empty
`ParquetInspectorData` with row-group, column, page, Preview and Query fields,
implements no-op I/O, and binds Parquet-level actions
([parquetBasic.ts, lines 71–96](../../src/formats/frontend/parquetBasic.ts)).
This does not invalidate its independent private state or minimum Open proof;
it shows remaining knowledge imposed on a plugin author.

Borrow Backstage's blueprint idea: define a minimal Open/File contribution,
then typed optional metadata Preview, data Preview, Query and Generate
contributions. Generic navigation defaults can cover a one-page File; omitted
capabilities should produce the existing explicit unavailable presentation.
The complete-plugin interface should stop requiring empty format evidence.
Legacy development adapters retain their named interface. Keep heterogeneous
type erasure at registration rather than moving unchecked casts into plugins.

Acceptance: `parquet-basic` supplies no fake preview/structure fields or no-op
I/O; full Parquet and verifier behavior still pass; declared capabilities
without matching implementations fail authoring/admission. Publish a concise
supported/experimental/legacy export inventory and a minimal authoring guide.
The current [plugins README](../../plugins/README.md) still describes V1 and
ongoing migration, so author documentation also needs a current entry point.

### 2. Separate interface identity from default implementation identity

The common Parquet frontend contract hashes `parquet.ts` and
`quickLookParquet.ts`, plus a module revision
([contract lib.rs, lines 1558–1590](../../crates/prisena-format-plugin-contract/src/lib.rs)).
Every V2 Parquet plugin must present that same `frontend.parquet.v1` identity
([plugin_source.rs, lines 264–272](../../crates/prisena-format-plugin-host/src/plugin_source.rs)).
An implementation-only edit can therefore require updating an independent
plugin's declaration even though its public interface did not change. The
[P09 cleanup](parquet-plugin-p09-migration-cleanup-20260925.md#contract-identities)
records such regeneration.

Borrow Terraform's separation of protocol and implementation and VS Code's
supported/proposed interface distinction. Give the shared interface and
versioned schemas their own canonical inputs, and keep each plugin's complete
source/artifact digests in exact build receipts. This improves change locality;
it does not weaken authentication, accept an arbitrary old binary, or promise
cross-release compatibility. A breaking interface change must still update
its explicit version and all affected adapters.

Acceptance: a default renderer-only edit changes its implementation receipt
without changing B's shared-interface declaration; an interface/schema change
is detected; wrong frontend/backend/package combinations still fail admission.

### 3. Make conformance reusable by another capable implementation

The real-package harness advertises capability-driven testing of any second
plugin ([plugin_packages.rs, lines 1–7](../../crates/prisena-format-plugin-host/tests/plugin_packages.rs)).
It discovers whether B exposes `parquet.schema` at lines 91–100, but lines
244–252 unconditionally expect B's schema projection to fail. That matches
today's basic/verifier pair; a B that supports the same valid projection would
fail the harness. This is a source-inspected test-generalization gap, not a
failure of the accepted P09 candidate. The private Query oracle also branches
on the two known schemas and only logs an unknown one at lines 636–645.

Split a common lifetime/authority/cancellation suite from a plugin-owned test
driver containing fixtures, valid requests, private-result assertions and
optional deterministic fault controls. Capability declarations choose required
scenarios; they must not silently skip validation of a successful private
result. Such drivers belong to tests, never production bypass hooks.

Acceptance: exercise Open-only B and a B with metadata/data Preview and Query;
adding its private schema requires only its driver, not a new Host-test switch.
Continue real staged processes and native evidence for the respective claims.
This builds on P06 rather than calling the existing independent adapters absent.

### 4. Establish retained-result accounting and regression budgets

[P09](parquet-plugin-p09-native-acceptance-20260926.md#native-timing-and-resource-observations)
measured 20 warm near-8-MiB Queries: JSON parse/plugin decode medians were
3/1 ms; the whole `resultBridge`, including Host fetch, was 63 ms. After 21
near-capacity Runs in one Window, current physical footprint was Host
400.3 MiB, WebContent 729.8 MiB and Worker 96.3 MiB, totaling 1,226.3 MiB.
These observations support investigating retained-content cost before changing
transport. They do not prove a leak, an exact memory multiplier per Run, or a
universal latency budget.

Add bounded per-plugin/Session/Run accounting for encoded payloads, retained
content and projection copies where measurable; distinguish accounting from
actual process footprint. Compare repeated Open/Query/close, detached Editor
attach/detach and owner shutdown against steady-state baselines. Existing
latest-Run and open-Tab references must be included before deciding an object
should be released. Profile source-backed evidence rather than assume every
reference is a duplicate allocation.

Agree regression thresholds for cold launch, first page, near-capacity result
and multi-plugin resource scenarios. No threshold is proposed from another
project's workload. Any eviction, persistent store or new admission limit
needs a separate product decision preserving immutable Runs and their
availability after Worker loss. P08 remains deferred on current evidence.

### 5. Add scoped resource helpers only where repeated cleanup warrants them

Borrow IntelliJ's parent-child resource ownership without replacing the
Workbench's lifetime owner. If real modules repeat listener/timer/subscription
cleanup, add a small registration helper tied to the existing Session/Tab
lease and diagnostic live-resource counts. Exercise repeated close, Worker
loss and owner shutdown while sibling scopes remain active. Scope cancellation
must remain distinct from native Job drain and from retained Run lifetime.
The current `signal/current/release` implementation already rejects stale
completions; this is a conditional ergonomics and diagnostics improvement.

## Later scope and retained decisions

A previously unknown format passing insertion/removal and native composition
would be a stronger general-format extension proof than another Parquet
variant. Current validation explicitly restricts complete plugins to Parquet
([plugin_source.rs, lines 235–239](../../crates/prisena-format-plugin-host/src/plugin_source.rs));
that is intentional scope. Keep the unknown-format proof deferred until the
owner expands migration beyond Parquet, rather than treat it as an immediate
defect or quietly migrate all development formats.

Continue static complete plugins and frozen producers. Backend process
isolation, frontend render-error containment and source authority are separate
guarantees. A shared global scheduler would revise ADR-0151's per-plugin
concurrency decision. This note proposes neither that change nor dynamic
installation, hot replacement, persistence or release acceptance.
