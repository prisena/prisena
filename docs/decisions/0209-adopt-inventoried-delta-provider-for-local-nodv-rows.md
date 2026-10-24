# ADR-0209: Adopt the inventoried Delta provider for a local NoDV row profile

- **Date:** 2026-10-24
- **Status:** Accepted by the owner on 2026-10-24, for policy only. Dependency
  resolution, implementation verification and native acceptance remain pending.
  The owner explicitly approved this decision and continuation after verification;
  the proposal body below is preserved as the accepted policy.
- **Scope:** Delta development-plugin dependencies, the engine Rust floor,
  actual execution-task handoff and finite local NoDV Preview/Query admission.
- **Related:** ADR-0188, ADR-0194/0195, ADR-0198–0207. This record narrows the
  task-retention rule for the actual execution handoff described below; earlier
  accepted decision bodies remain unchanged.

## Context

The local Delta plugin currently exposes bounded JSON/checkpoint metadata.
The approved migration requires snapshot-correct Preview and read-only SQL.
The inventoried deltalake-core 1.1.2 has the existing checked read-context and
FileSource seams plus a typed complete same-Version NoStats seed import. These
are independently tested mechanisms, not application dependency or row authority.

The exact core requires Rust 1.95, above the current engine floor 1.94. Its
unchanged Tokio dependency selects parking_lot, which unifies into the
application and changes some channel/Notify lock layouts. Existing no-parking_lot
layout witnesses cannot be assumed valid under this feature selection.

DataFusion's FileOpener lacks an execution TaskContext argument. Calling
Session::task_ctx during planning creates another TaskContext Arc and cannot
preserve the actual Arc used by the Query executor. The source must receive
that original execution Arc through the actual outer DeltaScanExec instead.

## Decision proposed for approval

1. Select exact deltalake-core =1.1.2 with default features disabled and explicit
   datafusion/rustls, through one root crates.io path patch to the complete
   inventoried third_party/deltalake-core. Retain its original manifests,
   lock/license/archive identity and exact reviewed source inventory/patch.
   The original archive SHA-256 is
   dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c.
   Extend the checked source only for concrete native handoffs and keep its
   independent default/checked-data gates. Do not replace the registry kernel
   or introduce a second upstream inventory solely to force static caches.
2. Raise the engine and affected engine-dependent package Rust minimum to
   1.95; keep tested rust-toolchain.toml 1.98.1. Leaf/Host packages that do not
   require the new engine graph may retain their truthful lower floor.
   Document the whole-app build prerequisite as Rust 1.95 or newer, with the
   pinned tested toolchain used by repository checks.
3. Preserve every existing resolved registry identity and the pinned
   DataFusion55.1.0/Arrow-Parquet59.3.0/object_store0.13.2 cohort. Add only
   required official provider dependencies and explicitly review every new
   package/edge and unified feature. Select no cloud/catalog/write capability.
   Keep the credential-vault Git patch and both checked-reader patches intact.
   Native may directly use the corresponding exact kernel/engine helper
   packages where its real API requires them; unused dependency pins are not
   a substitute for a lock/cohort check.
4. Preserve upstream Tokio features including parking_lot. Derive and test
   actual SDK control/channel/Notify/native-lock layout branches under both
   existing selections and the new Delta selection. Refuse unknown layouts
   before constructors. Do not remove upstream features, weaken witnesses or
   change profiles/cache keys to make this integration pass.
   The concrete SDK changes include pure layout getters on the existing
   QueryPlanningOwner and funded source declaration path, plus exact supported
   Tokio parking_lot/no-parking_lot Notify/semaphore/native-lock branches.
   They expose existing private control layouts before original P is reserved;
   they add no account, ledger, authority, runtime or Query policy. Existing
   and new selections require exact/one-less prior-payment and actual allocator/
   layout witnesses. These cross-cutting SDK source changes are part of this
   approval, not an independent authorization inferred from a library feature.

## Concrete row and authority contract

The first native row profile is a finite local flat-scalar/string-partition
NoDV/NoStats subset, with exact supported types/counts/bytes/working limits
stated by its implementation and source-bound acceptance. Wider DV/mapping/
physical profiles remain required migration work. The default product remains
Parquet; remote stores, catalogs, Generate and product promotion stay deferred.

Use the existing strict active-source candidate path in the one native Open
body. Unsupported semantics decline truthfully before data acquisition;
source/size/budget/cancel/I/O failure after binding begins aborts Open with the
original cause. All metadata and active data share the original finite held
member/descriptor inventory, source witnesses and covered Session payment.
No pathname reopen or successful metadata fallback can replace that closure.

Actual Query and local Preview bind original Job/Window/Session/revision,
runtime, pool, frozen options and task identity before provider/source work.
Original P precedes typed input copies, official configuration/schema/seed,
provider/scan/evaluator/channel/control/adapter/error construction and all live
reallocation overlaps. Each data execution admits fresh W from the actual
pool. Existing trusted-fixture 96MiB/64KiB/slot allowances are not production
defaults; derive complete concrete prior bounds and prove exact/one-less
refusals, capacities, cold/warm behavior and retained alias/error lifetimes.

Use genuine fixed-Version P/M/recipe/complete active Adds through the official
typed seam, with no synthetic metadata or trusted Snapshot serde. Preserve raw
stats while disabling their materialization/pruning and metadata COUNT. Full
residual predicates precede limits; the actual DeltaScanExec executes physical
rows. Official partition handling remains shared and paid. Unexpected metadata
handlers, stock factories/decoders or background runtimes have no fallback.

Use the admitted checked Parquet range FileSource under the complete official
plan, retaining file identity/order, nullable evolution and required physical
positions. Metadata/footer bytes use original P tickets; payload bytes use W;
both share the frozen source's original cumulative ledger and current Job gates.

## Actual execution Arc and lifecycle

Keep binding-time QueryTableRequest::task_context borrowed. Never clone it into
a replacement TaskContext, retain it in a Session or keep a strong runtime/task
inside funding/source-scope/cache owners. Add a narrow default-no-op read-context
hook on the actual DeltaScanExec::execute receiving its original
Arc<TaskContext>. The execution/stream holds that original Arc; source scope
holds only its Weak reference and correlation identity. A per-execution
FileOpener may temporarily upgrade/forward that same Arc into the existing
funded source executor. It must not substitute Session::task_ctx from planning.

This is the sole task-retention exception: actual execution handoff while its
stream/work is alive, with no provider/plan/source back-reference from the task
or funding graph. It grants no arbitrary capture of binding contexts. Verify
Arc identity, different-context refusal, self-join/repeat execution and weak
task/runtime death after success/failure/cancel/drain and plan/metrics teardown.

Register real metadata and physical activity before queueing; nonblocking stop
closes all later registration on every outcome/Drop. Drain real queued/running
tasks before final Required source verification. Runtime join, source
quiescence, covered Session/descriptor release, value/error last Drop and
account zero are separately established. Original owning failures survive
without stringifying or detaching their paid causes.

## Fixed bootstrap boundary

Exclude only the explicitly inventoried compiled source-free/user-free global
schema/name/expression caches from per-Query P. A narrow core initializer may
force accessible entries; several private kernel statics have no public force
entry, so do not claim complete startup prewarm or create fake snapshots/data
to trigger them. Record their exact reachable set and cold/warm traces.
Every user/table-derived schema, evaluator, partition, seed/cache batch,
transform, URL/string and error remains original-P. This is not an exclusion
for arbitrary DataFusion caches or a claim of whole-process RSS containment.

## Gates and consequences

The root dependency adoption and floor change begin only after this policy is
approved. Row declarations/profile and native source activation can be prepared
on the feature branch; no merge or support claim precedes complete locked
workspace/feature/source/cohort/generated gates, strict checks and independent
review. Native acceptance uses a fresh paired Host/Worker after the preceding
app exits, with confined Worker and real Delta Preview/SQL/COUNT/Plan/Profile,
write refusal, cancel/recovery, mutation/final fences, retained Runs and
File/Run close/Quit checks. Existing Parquet/ORC/Avro callers regress separately.

The floor increase and new official feature edges are material prerequisites,
not an engine-version migration. Reject unsupported row profiles explicitly,
retain metadata evidence, and continue the broader local-format migration.
Iceberg P5/P6, Delta DV/mapping/wider profiles and P7/P8 remain required.
