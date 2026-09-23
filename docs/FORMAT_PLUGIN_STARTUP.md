# Format Worker startup and availability

> **Package/process checkpoint (#404):** build-selected Parquet plugins now
> receive separately compiled packages and inventory entries. Each uses the
> existing application-level lazy supervisor: concurrent first requests join
> one process, Window-owned Sessions share only their plugin's connection,
> and loss/retry/shutdown remain isolated by provider and epoch. The default
> selects one full Parquet plugin; the explicit two-plugin development
> configuration also selects an Open-only verification plugin. Other formats
> retain one legacy development Worker. The real package test in
> [Application Build Plan](APPLICATION_BUILD_PLAN.md) verifies process sharing,
> loss isolation, explicit recovery and reaping; the complete GUI matrix
> remains #410. Earlier one-Default-Worker statements below are cutover history.

> **Provider-routing checkpoint (ADR-0151 / #402):** trusted inventory may name
> multiple Parquet providers. Selection is qualified by the stable Worker group
> and fixed inventory entry; `ValidatedOperationSelection` cannot be fabricated
> by a renderer or reused across supervisor inventories. Selecting an operation
> does not start its process. The accepted selection survives lazy startup;
> starting another provider cannot capture the pending request. Unqualified
> lookup rejects multiple candidates even when only one is healthy. The other
> formats retain their existing single-owner admission rules. This is routing
> infrastructure; the normal application build still packages one Default Worker.

> [!IMPORTANT]
> **Native availability and frontend implemented; product cutover landed on
> 2026-09-20 by [#322](https://github.com/prisena/prisena/issues/322).**
> The single featureless host validates the build-selected inventory before a
> renderer exists, verifies entries independently, starts eager and first-use
> lazy Workers, publishes the bounded revisioned capability directory, keeps
> offline recognition, isolates epoch loss and supports exact-revision retry.
> The inventory names exactly one provider for each selected public format:
> one `prisena-default-worker` package with independently selected Rust Generate
> Functions under [ADR-0148](decisions/0148-select-first-party-format-capabilities-at-build-time.md);
> no `compatibility-all` or `selected-worker` composition and no
> `embeddedMigration` entry exists in the source tree. The observable frontend
> store, Status Bar recovery surface and lost-Session presentation exist in
> the frontend.

Read this document for inventory admission, package verification, Worker
Availability, lazy start/retry, recognition, frontend status publication and
shutdown. Read [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) for
Jobs/Sessions/authority and [the build decisions](decisions/0144-build-one-default-format-worker-with-the-application.md)
for staging/package assembly.

## Build-selected application inventory

The default inventory declares only Parquet inspection, Query and Generate
under [ADR-0149](decisions/0149-focus-the-default-product-on-parquet.md).
Other formats are under development and enter an inventory only through an
explicit build configuration.

The Application Build Plan produces one platform-specific inventory with one
production Default Format Worker in this effort. It declares exactly the
selected formats and Functions, launch policy, expected Worker Package identity and
exact startup/operation/catalog/frontend profile identities. There is no
directory scan, PATH lookup, renderer selection, runtime install/update or
`embeddedMigration` entry.

The host reads only its fixed development staging path or packaged Resources
path. It never falls back from a packaged app to repository resources. macOS
aarch64/x86_64 builds contain only their matching Worker artifacts; a
universal app is outside the accepted contract.

The 2026-09-20 [cutover PR #344](https://github.com/prisena/prisena/pull/344)
passed prepared startup admission and wrote dev-profile prepared receipt
`d4ab74e6…` and release-profile prepared receipt `b7be43c7…`; its arm64
application receipt was `9dc91173…`. The
subsequent [build-selection PR #355](https://github.com/prisena/prisena/pull/355)
passed default and Paimon-only startup admission and application builds under
the v3 plan/receipt schema. These are artifact and process checks, not proof
of a current native WKWebView interaction matrix or x86_64 application receipt.

The trusted inventory gives every Worker an entry identity independent from its
manifest. Diagnostics can therefore name a rejected/missing package without
trusting its bytes. Inventory root parse/global identity/bounds failure admits
no Worker, but still mounts the ordinary Workbench with one installation-level
availability outcome.

Each Worker entry also carries its expected package/group/format/Function,
operation and root-relative artifact-path ownership plus aggregate artifact,
implementation and recognition counts. The host validates that bounded graph,
including exact and ASCII case-folded resource-path collisions, directly from
the fixed inventory before rendering or launching. Complete manifest and
artifact verification then runs independently per entry and must reproduce the
same declaration exactly; the host does not read the operation-catalog artifact
on the render path.

## Independent package verification

Verify every inventory entry independently before launch:

- expected manifest digest and strict schema;
- target platform and startup/operation/catalog identities;
- exact declared regular-file tree, normalized paths, roles, modes, sizes and
  content digests;
- unique Inspection ownership, semantic Function declarations, prerequisites,
  Worker-qualified operations and private/frontend profile identities; and
- complete resource/provenance/notice closure.

Unverified manifest names, Functions, recognizers, paths and errors never enter
trusted output. Missing/malformed/mismatched package fails only that entry;
ownership collisions fail every implicated entry; invalid prerequisite closure
fails the entries whose declarations cannot be proved. Root/global failure has
installation scope. Unrelated host functionality and independently admitted
Workers remain usable.

Package verification has its own 30-second absolute deadline per Worker. A
timeout rejects late success and never launches from partial proof. Initial
verification may retain a one-use launch ticket. Lazy/retry launch re-verifies
the complete same package identity; it cannot adopt changed active staging or
inventory bytes within the process.

Immediately before spawn, rebind/recheck the fixed executable path against the
verified identity. The gRPC Hello then proves the expected Worker Package,
catalog, contract, fresh nonce, epoch and both inherited lane identities. The
five-second launch/Hello deadline begins at spawn. A mismatch, timeout or early
exit fails this entry and triggers process-group cleanup.

These checks narrow first-party package races but are not descriptor-bound
execution, an OS sandbox, code signing or Gatekeeper acceptance.

## Worker Availability state machine

The application registry owns one record per inventory entry across every
Window. Worker Availability is independent from Function declaration,
source-specific applicability and Job state.

| Status | Meaning and next action |
| --- | --- |
| `checking` | Complete package verification is active. Waiting authorized requests join it. |
| `notStarted` | A lazy package is verified with no process. Its first authorized action starts it. |
| `starting` | One process is spawning/performing exact Hello. Waiting requests join it. |
| `ready` | The current epoch and both required gRPC lanes can accept declared work. |
| `failed` | Validation, launch, protocol or the current epoch failed; dispatch is fenced. Recovery state says cleanup pending, retryable or repair/restart required. |
| `stopping` | Application teardown has fenced new work and is draining/stopping this Worker. |

```mermaid
stateDiagram-v2
    [*] --> checking: Verify fixed entry
    checking --> notStarted: Verified lazy entry
    checking --> starting: Verified eager or waiting request
    checking --> failed: Verification failed
    notStarted --> checking: First authorized request
    starting --> ready: Exact two-lane Hello
    starting --> failed: Timeout, mismatch, exit
    ready --> failed: Process or required lane lost
    failed --> checking: Explicit retry after eligible cleanup
    ready --> stopping: Application exit
    starting --> stopping: Application exit
    checking --> stopping: Application exit
    stopping --> [*]: Group terminated and child reaped
```

Failure is published immediately while cleanup continues. No old epoch remains
callable during cleanup. Repeated first-use or retry requests coalesce into one
attempt. The Worker state does not carry Job progress; Jobs keep their bounded
owner-correlated polling.

## Lazy start and request ownership

The first authorized action for a checking/not-started/starting Worker may
create its bounded host request and wait for the shared attempt. Rendering,
hovering, the Status Bar, Settings and Explorer recognition never start a
Worker. Waiting consumes host request/queue bounds but no Worker Job or
execution deadline.

Every waiting request retains its Window owner, stable submission identity,
frozen source/output authority and cancellation state. Window close or cancel
before dispatch prevents later Job creation. A startup failure completes each
live waiter with its typed unavailable outcome. Subsequent actions do not retry
automatically.

Open source acceptance does not require a running Worker or an acknowledged
Job policy. The Workbench retains the authorized source and requested operation
while the Worker is unregistered. Dispatch still requires the current policy
acknowledgement and a live Open declaration, then binds that Opening to the
resolved epoch before preparing the Job. Sources accepted against an already
registered epoch retain that binding and cannot cross a Worker replacement.
Refreshing or removing an Explorer Root after source acceptance does not revoke
that request's retained source authority.
Worker Presentation Bindings use bounded availability references, including
the supervisor's `<entry-reference>:epoch-N` spelling; these are distinct from
the stricter gRPC wire-ID grammar.
The Tauri boundary awaits registration and settings application on blocking
threads, because these operations perform synchronous Worker control RPCs.
They must not start the connection's runtime on an async command thread.

After ready, the host submits the exact request once and reconciles an uncertain
Submit by its stable identity. Startup completion never replays an old request,
opens a Session for a closed owner or creates a second Tab.

## Manual retry

The Worker Availability panel offers Retry only for `failed/retryable`. It sends
an opaque Entry Reference plus exact Entry State Revision; the native registry
rechecks state, cleanup and fixed identity. Healthy, unstarted, checking,
starting, stopping or repair-required entries expose no restart.

Before a replacement process, terminate the prior supervised process group and
reap its direct child. Reverify the same inventory-selected manifest, package,
catalog and contracts under a fresh 30-second attempt. Changed bytes or
deterministic identity/ownership failure requires repair and application
restart, not hot adoption.

Every successful retry mints a fresh nonce and Worker Epoch. It restores only
Function Callability. It never restores/rebinds old Sessions, replays Jobs,
regenerates output or changes a delivered Run/Generation result. Old-epoch
messages remain invalid even if a private numeric ID repeats.

## Offline recognition

The host compiles admitted extension, fixed start/end magic and directory-marker
rules during package verification. It executes them within Workspace discovery
bounds with no per-entry Worker RPC. A verified rule remains usable while its
Worker is checking, not started, starting or failed.

A missing format-specific marker directory is a non-match for that recognizer,
not a failure of the candidate directory. Every other admitted format is still
checked, so a Paimon table does not need a Delta log and a Hudi table does not
need a Paimon schema directory. Symlinks, I/O failures, changed candidates and
enumeration limits still reject recognition.

Recognition names a candidate format and separate operation Callability. It is
not Open, source validation or a Session promise. Rules from an unverified
manifest or unresolved ownership conflict are absent. Activating an unstarted
candidate can start the Worker; activating a failed one opens its availability
explanation/retry rather than losing the recognized identity.

## Frontend availability publication

The native application owns one bounded Format Capability Directory with a
random process Availability Stream ID and monotonic Revision. It includes root
outcome, trusted Worker entries/status/recovery, verified declarations and
qualified Function/profile references within the fixed limits.

Every committed transition emits one application-wide revision invalidation.
Each main/Editor realm subscribes before reading the full authoritative
snapshot, strictly decodes it and applies only newer revisions. Duplicate/gap/
malformed events trigger bounded reread; synchronization failure makes Functions
uncallable without falling back to the compiled bundle.

The ordinary Workbench mounts while the directory is syncing. The Status Bar
summarizes all entries and opens the shared non-modal detail/retry panel. Root or
package failure cannot replace Connections/Settings/Workspace with a blocked
screen. A corrupt compiled frontend registry remains a separate application
build defect.

See [the frontend interface](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) for action,
lost-Session/Reopen and accessibility behavior.

## Worker loss and cleanup

Loss of either gRPC lane, the process or a mandatory protocol invariant fences
the Worker epoch and all dependent Jobs/Session handles. Other Workers, the
host and verified recognition remain. Delivered bounded Runs and a received
Published Generation Binding remain host-owned; Worker-only evidence is
unavailable. The frontend marks exact old-epoch Sessions lost and never derives
new handles from the replacement Worker.

Ordinary Session/Window owner release removes host handles immediately and
requests background cleanup. Slow ordinary release alone does not terminate a
shared Worker. Explicit cancel/revoke acknowledgement or enforced cancel drain
failure does fail the Worker. Generate owner release also fences publication
when received; already-published user output remains.

## Application shutdown

Application exit atomically enters stopping, fences all new package/start/Job/
retry work and cancels active Generate Jobs using their frozen cancel-drain
budgets. Other Jobs follow their accepted release/cancellation contracts. Once
work has drained or the Worker is failed, send Shutdown on the control lane.

The two-second graceful-shutdown deadline begins per Worker at that request.
After it, terminate the supervised process group and reap the direct Worker
child. A forced exit can leave an
unpublished generation staging directory; never claim otherwise or scan/delete
it on restart.

## Development and packaged resources

`bun run prisena:prepare/dev/build/verify` implement the configuration-bound
[Application Build Plan](APPLICATION_BUILD_PLAN.md). Preparation builds and
admits one current-platform Worker Package with the selected Rust writers
in an atomic worktree-local active tree. Unbundled development reads only that
fixed tree. Application build copies exactly the matching Worker/resource
subtree into the `.app` and writes a phase-complete receipt. The former C++
ORC and JVM Hudi helper trees are absent from staging and the bundle.

`format-host:check` (`scripts/check-host-graph.sh`) proves that the
featureless core/Tauri normal/build dependency graphs contain no Worker
runtime, engine, format, Query, Generator or helper on both macOS targets. The
lifecycle test Worker is a separate non-shipping verification lane. The old
`--select`, `--function`, `--all`, `--host-only`, `--compatibility-all`, cohort
and migration modes no longer exist; the build plan rejects the retired flags
by name.

The complete dated gate matrix, CI Silo result and rollback limit are in
[Implementation and acceptance](FORMAT_PLUGIN_NATIVE_INTERFACE.md#implementation-and-acceptance).

## Required implementation gates

- Root/global versus package/ownership/closure failure scope, including
  untrusted manifest metadata and independently usable host/Worker entries.
- Per-entry deadlines, partial Hello, both lanes, early/later loss and exact
  process-group kill/reap with no replacement overlap.
- Concurrent first-use requests across Windows, cancellation/close during every
  startup phase and one dispatch per surviving submission.
- Offline recognition from verified declarations and zero Worker calls from
  rendering/discovery.
- Retry eligibility/cleanup/stale clicks, same-package revalidation, fresh epoch
  and rejection of old replies/Sessions/Jobs.
- Full revisioned multi-realm directory/status UI, root installation failure and
  host usability under real package/process faults.
- Application exit during verification/startup/Job/retry, bounded
  cancellation/shutdown and honest forced-cleanup limitation.
- Exact development/application resource copy and both macOS architecture
  build matrices. Browser Mock cannot close native startup/loss gates.

Prisena remains a local inspection application under development. This contract makes no claim of
runtime third-party plugins, another-language SDK, signed/notarized distribution
or remote release acceptance.
