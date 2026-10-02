# Original Parquet SDK execution checklist

Archived on 2026-09-26 during documentation cleanup. This preserves the
pre-cleanup text, with relative links rebased; it is historical evidence, not
current implementation instructions. Current entry: [PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md](PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md).

Original UTF-8 SHA-256: `0040b837e77437bbdaaa36c4e422a6124c748e68b47582e2f2e022ca3033bab7`.

---

# Parquet plugin SDK execution plan

**Status:** S00–S05 and S07 completed locally on 2026-09-26; S06 explicitly
deferred after measurement. The [final acceptance report](parquet-plugin-sdk-acceptance-20260926.md)
contains exact receipts, gates, native observations and remaining limits.
The typed SDK, three contract/artifact identities, strict conformance drivers,
independent all-capability auditor and bounded retention accounting are implemented.
The existing native delivered-result policy remains unchanged; changing it would
require the out-of-scope eviction/reconciliation decision. No release SLA,
signing, notarization or remote-release acceptance follows from the local pass.

Execution followed the [mature-project comparison](plugin-architecture-mature-projects-20260926.md)
at the owner's request. Planning baseline was `main@a9ff8a6a`.
[ADR-0154](../decisions-archive/0154-narrow-complete-plugin-authoring-and-contract-identities.md),
the [S00 inventory](parquet-plugin-sdk-s00-20260926.md) and
[S01a gate](parquet-plugin-sdk-s01a-20260926.md) retain their dated
intermediate evidence. The work-package descriptions below are the execution
checklist; current usage is documented in the [SDK guide](FORMAT_PLUGIN_SDK.md).

## Outcome and scope

Make an independent compiled Parquet plugin easier to implement, evolve and
verify, while preserving [ADR-0151](../decisions-archive/0151-select-complete-format-plugins-with-isolated-processes.md)
and [ADR-0153](../decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md).
The source findings are in the comparison; P01–P09 are completed historical
work, not tasks to restart. The [P09 native report](parquet-plugin-p09-native-acceptance-20260926.md)
is a baseline receipt, not acceptance for future source changes.

The implementation must preserve these invariants:

- One complete compiled frontend/backend contribution per Plugin Identity;
  mandatory Open and truthful optional capability declarations. Absent
  capabilities stay visible with explanations and issue zero native calls.
- One lazily started application-wide backend process per plugin. Source
  authority and Sessions remain owner-bound; limits remain per plugin.
- New independent Open/Generate chooses its default once. Accepted work,
  Sessions, Reopen/Open Latest and delivered Runs retain their producer.
- Workbench owns Session/Tab/Run lifetime slots and Editor Window ingress;
  plugins own private types, transitions and presentation. Type erasure stays
  at generated registration. Rendering and capability inspection start no I/O.
- Native ownership, epoch fencing, cancellation/drain and complete publication
  remain authoritative. Retry performs no replay. Delivered Run evidence
  remains readable without a live Worker.
- Six fixed Tool identities, existing layout/accessibility behavior, create-only
  Generate, engine-free Host, Parquet default and named development/table-child
  adapters remain in force.

This round does not add dynamic installation, a marketplace, hot replacement,
OS sandboxing, global task admission, result eviction/persistence, another
shipping format, or a new result transport. Unknown-format extension proof
remains a later scope decision. P08 stays deferred unless new measurements
identify a material bottleneck.

## Intended design

### A small complete-plugin authoring interface

Introduce a dedicated complete-plugin interface beside the explicitly named
legacy development adapter. Its implementation can reuse existing primitives;
plugin authors should not need the broad legacy `FormatFrontendModule`.

The following was the planning sketch. The implemented `defineCompleteFrontend`
and `definePluginQuery` entry points are documented in the SDK guide:

```ts
defineParquetPlugin<SessionState, FileState, RunResult>()({
  open,              // minimum validated Open and private state initialization
  file,              // private routes and File presentation
  metadataPreview,   // optional
  dataPreview,       // optional
  query,             // optional editor policy, decoder, private Run presentation
  generate,          // optional options, validation and presentation
});
```

Generated manifest facts remain the declaration authority. The builder links
those facts to a typed implementation; it does not create a second handwritten
capability roster. Capabilities belong to the same plugin and are not composed
from unrelated producers.

The Open/File minimum owns safe source/Revision presentation and private state.
A one-page File can use bounded default navigation/Outline/Breadcrumb behavior.
No metadata model, Preview state, Query result or empty asynchronous loader is
required when the plugin does not implement that capability. Defaults express
absence; they never manufacture successful empty evidence.

Query links its decoder, offered pages, private result renderers and evidence
projections through one result type. Session/File transitions likewise retain
their associated state types. Wire and Editor Window inputs remain `unknown`
until bounded runtime validation succeeds. Compile-time checks supplement,
rather than replace, native/runtime admission.

Expose a deliberate public entry with supported, experimental and internal
legacy areas. Here “supported” means the documented same-build authoring
surface; it is not an independent-version compatibility promise. Disallow raw
native APIs, Workspace dispatch and another plugin's private implementation
through the existing import gate. Do not build a general service container.

### Three distinct identities

| Identity | Canonical inputs | Meaning |
| --- | --- | --- |
| Public interface | Curated public declarations, common serialized contract definitions and explicit semantic revision | Which shared plugin interface is implemented |
| Plugin-private profile | Producer/profile ID, canonical wire-schema declaration and explicit behavioral/bounds revision | How that plugin's private payload is validated and interpreted |
| Exact build/artifact | Existing closed source snapshot, selected composition, package and application digests/receipts | Which exact frontend/backend/artifacts belong to this build |

A default renderer-only edit must not change another plugin's interface or
private-profile identity. It may still invalidate several build receipts:
current source snapshots cover shared inputs. Dependency-scoped cache reuse is
not part of this plan. Interface fingerprinting does not replace exact artifact
verification or permit a stale Worker to join a different build.

Use deterministic declarative files as hash inputs; the engine-free generator
must not execute plugin code to discover a schema. Existing bounded decoders
remain authoritative. Schema declarations describe serialized shape; explicit
semantic revisions and adversarial fixtures cover constraints that shape alone
cannot express. No claim of automatic semantic compatibility follows from a
schema hash. In this round, migrate only profiles used by complete Parquet
plugins; preserve named legacy profile paths for development formats.

### Conformance through plugin-owned test drivers

Keep common ownership/lifetime/failure tests ignorant of private DTOs. A
test-only driver supplies its fixture, valid operation inputs, private-result
oracles, independent output readback and optional deterministic fault controls.
Resolve producer/profile identities from admitted package facts; do not infer
them from string concatenation or switch on known private schema names.

Every advertised capability needs an executable oracle. A missing oracle is
an incomplete/failed conformance run, never a pass or a logging-only branch.
An absent capability instead requires an explained unavailable outcome and
zero successful operation dispatch. Controls are exclusive to non-shipping
test contributions and cannot become production authority bypasses.

## Delivery map

Each row is one reviewable work package. S01 and S04 may each use two focused
changes if needed; every intermediate change must retain a usable default.
There are seven required packages and one conditional package. IDs below are
local plan IDs, not GitHub issue numbers.

| ID | Deliverable | Depends on | Completion evidence |
| --- | --- | --- | --- |
| S00 | Freeze interface/identity decisions, fixtures and baseline protocol | — | Source/receipt inventory, capability/state matrix, migration map and baseline capture procedure recorded |
| S01 | Reusable conformance drivers and a metadata-capable independent B | S00 | Existing A+basic/A+verifier pass; metadata-capable B passes; missing/incorrect oracle fails |
| S02 | Minimal typed interface; migrate basic and verifier | S01 | Minimal Open has no fake structure/no-op I/O; positive/negative compiler fixtures and real packages pass |
| S03 | Migrate full Parquet and remove complete-plugin legacy requirements | S02 | Full File/Preview/Query/Generate behavior, table-child adapters and selection exclusion regressions pass |
| S04 | Separate public/private identities from artifact receipts | S03 | Mutation/admission tests, generated drift gates, exact rebuilt packages and insertion/removal pass |
| S05 | Bounded retention accounting, lifecycle measurements and regression policy | S00; reconcile after S03/S04 | Exact logical ownership checks plus repeatable native baseline/candidate resource measurements |
| S06 | Conditional cleanup helper or measured retention fix | S05 evidence; S03 | Reproduced failure/improvement through the public interface, preserved sibling scopes and Run semantics |
| S07 | Final ordinary builds, native matrix, authoring guide and cleanup | S01–S05; S06 if taken | Exact-candidate automated/native gates and final evidence report; all remaining limits stated |

```mermaid
flowchart LR
  S00[Decisions and baseline] --> S01[Conformance]
  S01 --> S02[Minimal interface]
  S02 --> S03[Full Parquet migration]
  S03 --> S04[Contract identities]
  S00 --> S05[Retention accounting and measurements]
  S03 --> S05
  S04 --> S05
  S05 -. Evidence warrants change .-> S06[Targeted cleanup or fix]
  S04 --> S07[Final native acceptance]
  S05 --> S07
  S06 --> S07
```

S05's measurement preparation and original baseline run in parallel with the
interface work. Its final candidate comparison waits for S03/S04. Changes to
the common registry, generator and public contracts merge sequentially; do not
have competing implementations edit those seams at the same time.

## Work-package details

### S00 — decisions and reproducible starting point

- Read the current composition, frontend/native/startup interfaces and build
  plan. Record exact starting source, dirty-tree inputs, selected configurations,
  toolchain, fixture hashes and P09 receipt lineage. Preserve the existing
  comparison document and unrelated working-tree changes.
- Record the new complete-plugin interface and three identity roles as an
  implementation design before changing their runtime use. Allocate any new
  ADR number from the repository at execution time; do not pre-label the
  proposal as accepted or change the established product scope.
- Map every current complete-plugin hook to a required capability, a generic
  default, plugin-private behavior or a retained legacy adapter. Use actual
  basic/verifier/full implementations to reject speculative hooks.
- Freeze fixtures: existing 6,000-row Parquet, 96,000×128 wide file, five-row
  REGION, near-8-MiB bounded Query and eight-table Generate readback. Record
  exact SQL and source hashes in test artifacts, not diagnostic exports.
- Reuse historical P09 evidence for scope. Capture a fresh comparable baseline
  only for measurements this round changes; historical wall samples alone are
  not a before/after experiment.

### S01 — close the conformance gap before interface changes

Primary files: [plugin_packages.rs](../../crates/prisena-format-plugin-host/tests/plugin_packages.rs),
[conformance runner](../../scripts/ci/run-parquet-plugin-conformance.sh),
[insertion gate](../../scripts/ci/check-parquet-plugin-insertion.mjs), plus test drivers.

1. Replace the unconditional B Schema failure assertion with declaration-driven
   success/absence assertions. Select private result oracles through a driver;
   unknown private schemas cannot silently pass. Require driver/package
   capability agreement and retain the independent output reader.
2. Retain basic (Open-only), verifier (Open/Query/Generate) and the existing
   Preview-without-Query build. Add a non-shipping metadata/data-Preview variant
   of the independent verifier, with its own Plugin Identity and manifest.
   It has its own private entry, model and decoder, and may reuse public
   readers/primitives. It cannot import either existing plugin's private
   frontend or alias the full Parquet adapter. If repeated test mechanics
   warrant sharing, first extract an explicitly test-only plugin-neutral
   helper and prove its import rules/default-bundle exclusion; do not add a
   cross-plugin private-module alias exception.
   Keep the original verifier's absent-capability scenario.
3. The new variant exposes Open, Metadata Preview, Data Preview, Query and
   Generate. Its driver validates actual fixture schema/rows, private Run values
   and generated outputs. Deliberately wrong metadata/result assertions must
   fail. All variant-only source/assets remain excluded from the default build.
4. Reuse common cross-owner/cross-Session/cross-plugin checks, stale epoch,
   cancellation/publication races, A/B failure and retry, and process cleanup.
   Add no third shipping plugin and no production test-control surface.

### S02 — establish the minimum typed interface

Primary files: [frontend types](../../src/formats/frontend/types.ts),
[registry](../../src/formats/frontend/registry.ts),
[capabilities](../../src/formats/frontend/pluginCapabilities.ts),
[basic](../../src/formats/frontend/parquetBasic.ts),
[verifier](../../src/formats/frontend/parquetVerifier.tsx), and generated registration.

- Introduce the public authoring entry and typed capability constructors.
  Registry lowering is the sole heterogeneous seam; a temporary adapter there
  may serve the unmigrated full plugin until S03. It must have a named owner,
  removal task and no runtime fallback. Avoid a second state store or reducer.
- Migrate basic and verifier first. Basic must no longer construct empty
  `ParquetInspectorData`, bind unavailable Parquet actions, or implement empty
  `ensureRouteData`/`initializeSession` functions. Navigation defaults remain
  bounded and explicit; custom private routes still work.
- Add `tests/plugin-sdk.typecheck.ts` (proposed) to the already included test
  TypeScript project: valid Open-only/Query cases and `@ts-expect-error` cases
  for mismatched state/result types, missing Query decoder/renderer and
  undeclared capability implementations. Run `bun run typecheck`; Bun runtime
  tests alone do not check these contracts.
- Extend import checks to the public entry/transitive imports. Preserve runtime
  negative tests for malformed data, wrong producer and stale scope despite
  successful static typing. Capability inspection must produce zero I/O.

### S03 — migrate full Parquet and finish the seam

- Move the full plugin onto the same interface; preserve its structural Open
  validation, Row Group/Column/Page paging, explicit Introspect, Preview,
  Quick Look, SQL defaults/completion and private Run pages/Tools.
- Preserve deferred Plan/Generate loading and local display retry. A Run
  renderer requires its immutable producer/content, not a live Session lease.
- Remove the S02 adapter and complete-plugin dependencies on the legacy
  module contract. Keep the named development-format, table-child and
  producer-less Browser Mock adapters. Do not make all fields optional to
  simulate the separation, or move the old broad object behind a new name.
- Exercise native owner/Editor Window projections, same-Session Tab
  independence, missing capabilities and default changes. Development builds
  with table-owned Parquet children but no standalone Parquet still pass.
- Completion measure: all selected complete plugins use the public entry;
  adding a private File/Run page requires no Workbench union/reducer change.

### S04 — precise contract identities and atomic build transition

Primary files: [contract identity](../../crates/prisena-format-plugin-contract/src/lib.rs),
[manifest validation](../../crates/prisena-format-plugin-host/src/plugin_source.rs),
[profile support](../../crates/prisena-default-worker/src/parquet_plugin_support.rs),
the build resolver/receipt code, plugin manifests and generated assets.

- Move public interface inputs out of default rendering implementation files.
  Hash a closed, explicit declaration/schema closure plus semantic revisions.
  Include transitive public definitions; adding an imported interface must not
  evade identity changes merely because the entry file is unchanged.
- Give each complete-plugin private profile a canonical schema input and
  explicit semantic/bounds revision. Replace revision-tag-only fingerprints
  for migrated profiles. Add golden/adversarial wire fixtures covering shape,
  bounds, Revision binding and Run identity. Keep existing bounded validators.
- Record identity-to-manifest-to-compiled-factory-to-package-to-frontend mapping.
  Preserve engine-free deterministic generation, source closure and normal
  build drift rejection. If a manifest/receipt field changes meaning, version
  that schema explicitly; do not reinterpret old receipts in place.
- Keep generation bootstrappable from declarative inputs and checked-in
  tooling. Hash canonical inputs rather than the generated digest field itself;
  authoring regeneration must not first require manifests to contain the new
  digest. The current writer validates manifest bindings before generation, so
  explicitly change the authoring flow to derive all dependent digest fields
  and generated outputs, validate that prospective set, and emit one complete
  reviewed migration. Preserve authored schema/identity inputs; update only
  derived fields. Ordinary `check`, planning/building and runtime admission
  still reject stale or mixed identities; do not add a migration bypass there.
  Verify deterministic key ordering and byte-identical repeated generation.
- Regenerate declarations, startup identities and receipts atomically with
  the compiled consumers. Old artifacts require rebuilding; no mixed-build
  fallback, silent settings reset or private-state migration is introduced.
- Mutation matrix: renderer-only edit leaves B's public/private contract IDs
  unchanged; common-interface change updates/rejects stale bindings; B-private
  schema change leaves A-private schema unchanged; tampered package, swapped
  frontend/backend, wrong producer/profile/version, stale generated output and
  selected/omitted assets are still rejected. Build receipt/cache changes are
  checked separately from contract identity locality.

### S05 — account for retention and measure retirement

Extend the existing [bounded diagnostics](plugin-performance-diagnostics-v1.md),
not a second application state owner. Counters are observational, disabled by
default, bounded and local. Keep allowlisted IDs/counts/durations/byte sizes;
exclude raw SQL, cell values, paths, keys, credentials and exception text.

Record three different quantities explicitly:

1. Exact encoded result bytes from existing transfer/finalization observations.
2. Logical retained objects and reference reasons, keyed by owner/plugin/Run or
   Session identity, plus registered leases/subscriptions/timers where tracked.
3. Process RSS/physical footprint for Host, associated WebContent processes and
   each Worker, labelled by role and sampled time.

`privateResult: unknown` does not expose exact heap size. Do not serialize it
again just to estimate memory or retain another payload copy for diagnostics.
Count one Run once per actual retained object in a realm: `session.latestRun`
and `tab.run` can reference the same object. Count cross-realm serialized
projections separately only when a copy is actually created. Shared references,
encoded bytes and physical footprint are not interchangeable metrics.

| Scenario | Required logical result | Resource observation |
| --- | --- | --- |
| Keep 1, 5, 10, 20 and 21 near-capacity Runs | Exact unique Run/reference counts; all old Runs readable | Per-role current/peak footprint and UI response; 21-Run checkpoint matches P09 |
| Close an older Run, leaving a newer Latest Run | Retire older content after its final actual reference | Repeated-cycle trend; no exact RSS-return assumption |
| Close the Latest Run Tab while File remains | Latest Run may remain legitimately retained | Report retained reason; do not label it a leak |
| Replace Latest Run, then remove all old references | Retire superseded content after final reference | Compare warmed steady-state loops |
| Close File while Run remains, then close last File/Run reference | Logical detach once; repeated ReleaseSession/Owner deliveries remain idempotent | Native handles eventually retire and pending leases drain at the proper transition |
| Move/detach/return a Tab repeatedly | Stable content identity and authority; no extra source read | Measure actual projection-copy/realm costs |
| Lose/retry Worker A with B active | Old-epoch I/O/leases fenced; delivered Runs and permitted retained evidence remain | B remains usable; distinguish retained evidence from pending resources |
| Close one owner, then final owner/Quit | Retire that owner's resources; preserve other owners first; reap final processes | Role-labelled handles/processes and bounded cleanup completion |

Use deterministic unit/harness checks for exact counters and 50 repeated
lifecycle cycles; use at least three warmed native lifecycle batches for
resource trends. Preserve 5 cold/20 warm sampling for applicable latency
scenarios, matching P09's explicit small-sample limitations. Keep hardware,
fixtures, settings, viewport, build profile and tracing mode comparable.
Allow normal quiescence/GC and record observation windows; no production
force-GC hook or assumption that allocators immediately return pages to macOS.
Aggregate physical footprint only from corresponding sampled times; do not
sum per-process lifetime peaks observed at different moments. Diagnostics must
report their own dropped/truncated/unsupported observations, remain clearable
and never affect operation success when recording fails.
Accept a stage sample only when receipt, Job/attempt, plugin and epoch correlate
and all required stage records are available without relevant truncation.
Missing, hidden or unsupported observations are unavailable, never zero.
Report sample rejection counts and causes alongside the accepted sample count.

First establish repeated-baseline variability. Before accepting an optimization,
record per-scenario latency/footprint tolerances using both that variability
and a concrete user-visible budget. Do not invent a universal percentage or
turn P09's 1,226 MiB observation into a cap. Until the policy is recorded,
measurements remain observations, not a passed performance SLA. Correctness
counts and ownership invariants remain hard gates throughout.

Existing dispatch frame-gap sampling ends at Job terminal observation. If a
claim concerns Fetch/decode/React publication stalls, add and bound a distinct
post-terminal sampler; do not extend the old metric's meaning silently.
Cross-process clock subtraction and unsupported Long Task claims remain
prohibited. Verify instrumentation redaction, capacity and overhead before
using new probes as evidence.

### S06 — conditional cleanup or targeted fix

Take this package only when S05 identifies recurring cleanup boilerplate or
a reproducible retirement/performance problem. The report may instead record
a justified deferral and proceed to S07.

A resource helper, if warranted, registers children under the existing shortest
Session/Tab lease for live Session I/O, disposes at most once and exposes
bounded debug counts. These leases depend on Session liveness and epoch;
delivered Run presentation resources instead follow the Workbench-owned
Run/Tab presentation lifetime or mounted effect cleanup, independent of that
live Session lease. Worker loss must leave retained Run interaction usable.
Late registration on an ended scope must dispose immediately or reject safely;
one throwing disposer cannot prevent remaining children from retiring.
Unmount/move/Tab close/last reference/owner close/Worker loss keep their distinct
meanings. Frontend disposal does not assert native Job cancellation/drain.
Cover StrictMode setup/cleanup, renderer remount and throwing cleanup paths.

Fix only demonstrated redundant retention, copying or forgotten cleanup.
Require the same scenario before/after, sibling-scope correctness and retained
Run readability after Worker loss. Eviction, persistent result stores, global
admission or transport replacement belong to a separate product/design task.

### S07 — acceptance, documentation and cleanup

- Rebuild ordinary default and development A+B candidates from the final exact
  source. Capture selected composition, package/application receipts and
  fixture/toolchain identity. Keep any fault-injected build separately labelled
  and excluded from ordinary performance evidence.
- Run the final gates below. An ignored test counts only when invoked against
  real prepared packages. Browser Mock does not replace WKWebView evidence.
- Publish an authoring guide: minimal Open example, optional capability
  examples, private decoder/result ownership, cleanup, identity updates,
  conformance command and actionable failure explanations. Update
  `plugins/README.md` and current interface/build docs; retain dated P09 receipts.
- Remove temporary complete-plugin adapters/allowlists; list retained legacy
  adapters and why they remain. Report S06 as implemented or explicitly deferred.
- The final report separates passed, failed, blocked and not measured. Signing,
  notarization, remote Silo/distribution acceptance and other-format support
  remain separate. An unstarted external CI job is not a source failure or pass.

## Verification commands and native gates

Use focused affected tests in each package, then the following final candidate
commands. The final report records the executions, exact candidates and outcomes;
this list is the reproducible command map.

```sh
bun run typecheck
bun run test:frontend
bun run plugin-imports:test
bun run plugin-imports:check
bun run format-plugins:check
bun run frontend-selection:check
bun run build
cargo fmt --all -- --check
cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run format-host:check
bun run plugin-conformance
insertion_report_dir="$(mktemp -d /private/tmp/prisena-sdk-insertion.XXXXXX)"
node scripts/ci/check-parquet-plugin-insertion.mjs "$insertion_report_dir/report.json" --prepare --working-tree
bun run prisena:build -- --profile release --config build-configs/default.json
bun run prisena:verify -- --profile release --config build-configs/default.json
bun run prisena:build -- --profile release --config build-configs/parquet-plugins-development.json
bun run prisena:verify -- --profile release --config build-configs/parquet-plugins-development.json
bun run prisena:build -- --profile release --config build-configs/parquet-verifier-development.json
bun run prisena:verify -- --profile release --config build-configs/parquet-verifier-development.json
bun run prisena:build -- --profile release --config build-configs/parquet-auditor-development.json
bun run prisena:verify -- --profile release --config build-configs/parquet-auditor-development.json
```

Add the S01 full-capability B configuration to the conformance runner and final
native build matrix. Archive the default receipt/bundle before building another
configuration: current application staging locations may be reused. Do not
parallelize builds that mutate the same staging/cache generation. Keep the
screen unlocked/awake for native AppKit/WKWebView gates; unavailable native
interaction is a blocked gate, not a successful Browser Mock substitute.

Native acceptance covers:

- Full default Open, structure, Preview/Introspect, Query and immutable Run,
  lazy Plan/Generate first use and local display failure/retry.
- Open-only and both verifier variants, correct capability visibility, real
  metadata/data Preview and plugin-private Run presentation.
- Two owner Windows and a detached Editor Window; same-plugin process reuse,
  owner isolation, frozen defaults during waiting/running Open and Generate.
- A Query+B Query, A Generate+B Generate and A Query+B Generate with observable
  overlapping execution; cancellation and failure of either plugin, explicit
  retry/reopen without replay, and retained old Runs.
- Complete generated-output readback, cleanup/collision safety, representative
  light/dark, narrow-window, keyboard and reduced-motion behavior.
- S05 final retention/lifecycle scenarios and baseline/candidate performance
  observations under the recorded regression policy.

## Execution and rollback discipline

At implementation start, represent these packages in the repository's existing
GitHub issue workflow when requested; this plan itself creates no external
issues. Every implementation change names its package, dependency, exact
verification and remaining gates. No commit/push is part of this planning task.

Keep a runnable default at each merge. S02's temporary lowering adapter is
removed by S03; no dual producer/state owner or protocol fallback is retained.
Identity rollout is a source/build transition, not an in-place runtime upgrade.
Rollback is the affected source revert with its generated files followed by a
rebuild and verified prior composition. Do not reuse mismatched package caches,
rewrite settings, migrate private Run state, replay Jobs or delete user outputs
as part of rollback. Test outputs live in uniquely owned disposable directories.

Completion means the minimal plugin no longer carries unavailable behavior,
contract changes have the intended scope, every claimed capability is validated
through its test driver, retention has explicit evidence, and the final exact
native candidate passes its required gates. It does not promise an arbitrary
percentage improvement or expand the product support claim.
