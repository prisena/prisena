# Format Worker startup and availability

> **Archived 2026-09-28 under [ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md); superseded by [docs/PLUGINS.md](../PLUGINS.md).** This page is a historical record of the plugin contracts before that consolidation, not a current instruction. Only its relative links were rewritten for this location.

The engine-free Host locates the one Worker binary, `prisena-default-worker`,
beside its own executable, asks it once which plugins it compiles, and owns
one application supervisor shared by all Windows
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
Each described plugin has its own availability entry and its own lazy Worker
process, started with `--plugin <id>`. Concurrent first requests for an entry
join one start attempt; Sessions across Windows share only their plugin's
connection. Failure, explicit Retry and resource limits stay scoped to that
plugin and epoch.

The default build selects the full `parquet` plugin. An explicit development
configuration can also select the `csv` document plugin; only selected
plugins are compiled into the binary, so only they are described. The
[composition](FORMAT_PLUGIN_COMPOSITION.md) and [SDK](FORMAT_PLUGIN_SDK.md)
documents define their declared capabilities and generated registration.
Frontend contributions share the Workbench; process isolation is native only.
[Building Prisena](../BUILD.md) describes selection, the binary locations and
the build identity.

Trusted selection is qualified by plugin provider and fixed entry. A
`ValidatedOperationSelection` cannot be fabricated by a renderer or reused
across supervisors. Selecting an operation does not start its process. The
accepted selection survives lazy startup, and starting another provider cannot
capture its request. Unqualified lookup rejects multiple candidates even when
only one is healthy. New independent work uses the whole-plugin default;
Sessions and accepted Jobs retain their original producer.

The capability directory, observable frontend store, Status Bar recovery and
lost-Session presentation are implemented. Dated migration checkpoints are
preserved in the
[native/startup history](format-plugin-native-startup-history-20260926.md).

Read this document for the startup description, the build-identity Hello,
Worker Availability, lazy start/retry, recognition, frontend status
publication and shutdown. Read [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
for Jobs/Sessions/authority.

## Startup description

At application start, before any renderer exists, the Host runs
`prisena-default-worker --describe` once with an empty environment, `/` as its
working directory, 1 MiB of bounded output and a 10-second deadline. The
binary prints its build identity, the protocol version and, for every
compiled plugin, its identity, format, provider, public Functions and exact
operation catalog. Nothing is hashed or read from disk besides that answer.

The Host admits the description only with its own build identity and
`WORKER_PROTOCOL_VERSION`. It then validates each plugin independently:

- the plugin identity is declared by a `plugins/formats/<id>/plugin.json`
  compiled into the Host, with the same format and provider;
- every Function is known, owned by that format and closed under its
  prerequisites;
- the operation catalog validates against the Host's compiled operation
  contract, each operation belongs to a provided Function and its class
  matches the Function's Query/Generate/Inspect group;
- the aggregate implementation count stays within the fixed bound.

| Outcome | Published state |
| --- | --- |
| admitted plugin | one `notStarted` entry with its verified provider, format, Functions and implementations |
| refused plugin | its entry is `failed`/`repairRequired` with the refusal code; valid peers stay usable |
| another build or protocol | every described plugin is `failed`/`repairRequired` with `workerIdentityMismatch` and subject `worker-<worker id>-host-<host id>` |
| binary missing, failing or unreadable | no entry; the directory root is `failed` with `missingWorkerArtifact`, `workerLaunchFailed` or `workerProtocolFailure` |

The Host writes one `prisena format worker:` log line naming the binary path,
its build and the admitted or refused plugins, or the exact remedy. Diagnostic
subjects in the directory stay bounded identifiers and never contain paths. A
root failure still mounts the ordinary Workbench with one installation-level
availability outcome. A refused entry keeps only the Host's own declared
provider for Settings; its described catalog is never trusted.

## Build-identity Hello

A first authorized request, or an explicit Retry, spawns
`prisena-default-worker --plugin <id> --startup-fd 198 --operation-control-fd
199 --operation-data-fd 200 --connection-epoch <n>` with `posix_spawn`, its own
process group, close-on-exec by default, an empty environment, `/` as working
directory and `/dev/null` standard streams. Only the three inherited Unix
streams cross the boundary.

On the startup stream the Host sends a strict, length-prefixed JSON request
with its build identity, protocol version, plugin, a fresh 32-byte nonce and a
process epoch. The Worker always answers with its own build identity, protocol
version, plugin, provider, operation catalog and the echoed nonce and epoch; a
Worker that disagrees answers and exits without serving. The Host requires:

- equal build identity and protocol version, otherwise `workerIdentityMismatch`
  naming both identities (`repairRequired`: rebuild the application);
- the requested plugin and described provider, nonce and epoch, otherwise
  `workerIdentityMismatch`;
- exactly the operation catalog admitted at startup, otherwise
  `workerIdentityMismatch` with a restart instruction, because the binary
  changed after it was described.

The five-second deadline covers spawn, Hello and both gRPC lane handshakes. A
timeout is `workerHelloTimeout`, a spawn failure or missing binary is
`workerLaunchFailed` (both `retryable`), and a malformed Hello, early exit or
extra startup bytes is `workerProtocolFailure`. Every failure kills and reaps
the process group. The lane bindings keep the contract, catalog digest, launch
nonce, Worker epoch and lane identity; they no longer carry a package identity.

These checks detect mixed Host/Worker builds. They are not descriptor-bound
execution, an OS sandbox, code signing or Gatekeeper acceptance.

## Worker Availability state machine

The application registry owns one record per described plugin across every
Window. Worker Availability is independent from Function declaration,
source-specific applicability and Job state.

| Status | Meaning and next action |
| --- | --- |
| `notStarted` | An admitted plugin with no process. Its first authorized action starts it. |
| `starting` | One process is spawning/performing its Hello. Waiting requests join it. |
| `ready` | The current epoch and both required gRPC lanes can accept declared work. |
| `failed` | Description, launch, protocol or the current epoch failed; dispatch is fenced. Recovery state says cleanup pending, retryable or repair/restart required. |
| `stopping` | Application teardown has fenced new work and is draining/stopping this Worker. |

The contract keeps `checking` for frontend compatibility, but the Host no
longer enters it: there is no per-entry verification phase.

```mermaid
stateDiagram-v2
    [*] --> notStarted: Admitted from --describe
    [*] --> failed: Refused or other build
    notStarted --> starting: First authorized request
    starting --> ready: Exact Hello and two lanes
    starting --> failed: Timeout, mismatch, exit
    ready --> failed: Process or required lane lost
    failed --> starting: Explicit retry after eligible cleanup
    ready --> stopping: Application exit
    starting --> stopping: Application exit
    notStarted --> stopping: Application exit
    stopping --> [*]: Group terminated and child reaped
```

Failure is published immediately while cleanup continues. No old epoch remains
callable during cleanup. Repeated first-use or retry requests coalesce into one
attempt. The Worker state does not carry Job progress; the Host pushes each
Job's events on its own dispatch Channel.

## Lazy start and request ownership

The first authorized action for a not-started/starting Worker may create its
bounded host request and wait for the shared attempt. Rendering, hovering, the
Status Bar, Settings and Explorer recognition never start a Worker. Waiting
consumes host request/queue bounds but no Worker Job or execution deadline.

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
rechecks state and cleanup. Healthy, unstarted, starting, stopping or
repair-required entries expose no restart; a refused plugin is always
repair-required.

Before a replacement process, the prior supervised process group has been
terminated and its direct child reaped. Retry does not re-describe the binary:
the replacement must produce the same Hello, including the catalog admitted at
startup. A binary rebuilt with another identity or catalog requires an
application restart, not hot adoption.

Every successful retry mints a fresh nonce and Worker Epoch. It restores only
Function Callability. It never restores/rebinds old Sessions, replays Jobs,
regenerates output or changes a delivered Run/Generation result. Old-epoch
messages remain invalid even if a private numeric ID repeats.

## Offline recognition

Recognition rules are compiled into the Host per format; Parquet uses the
`.parquet`/`.pq` extension plus `PAR1` start and end magic, openable through
local descriptors and the remote proxy. A plugin admitted from the description
publishes its format's rules when it provides the format's recognition
Function and owns its Inspection target. The Host executes them within
Workspace discovery bounds with no per-entry Worker RPC, and a published rule
remains usable while its Worker is not started, starting or failed. Moving the
rules into `plugin.json` is deferred to the plugin-path generalization.

A missing format-specific marker directory is a non-match for that recognizer,
not a failure of the candidate directory. Every other recognizer is still
checked. Symlinks, I/O failures, changed candidates and enumeration limits
still reject recognition.

Recognition names a candidate format and separate operation Callability. It is
not Open, source validation or a Session promise. A refused plugin publishes no
rule. Activating an unstarted candidate can start the Worker; activating a
failed one opens its availability explanation/retry rather than losing the
recognized identity.

## Frontend availability publication

The native application owns one bounded Format Capability Directory with a
random process Availability Stream ID and monotonic Revision. It includes the
root outcome with the Host's compiled startup-contract and Function-catalog
digests, the Worker entries with status/recovery/diagnostics, verified
declarations and qualified Function/profile references within the fixed
limits.

Every committed transition emits one application-wide revision invalidation.
Each main/Editor realm subscribes before reading the full authoritative
snapshot, strictly decodes it and applies only newer revisions. Duplicate/gap/
malformed events trigger bounded reread; synchronization failure makes Functions
uncallable without falling back to the compiled bundle.

The ordinary Workbench mounts while the directory is syncing. The Status Bar
summarizes all entries and opens the shared non-modal detail/retry panel. A root
or entry failure cannot replace Connections/Settings/Workspace with a blocked
screen. A corrupt compiled frontend registry remains a separate application
build defect.

See [the frontend interface](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) for action,
lost-Session/Reopen and accessibility behavior.

## Worker loss and cleanup

Loss of either gRPC lane, the process or a mandatory protocol invariant fences
the Worker epoch and all dependent Jobs/Session handles. Other Workers, the
host and published recognition remain. Delivered bounded Runs and a received
Published Generation Binding remain host-owned; Worker-only evidence is
unavailable. The frontend marks exact old-epoch Sessions lost and never derives
new handles from the replacement Worker.

Ordinary Session/Window owner release removes host handles immediately and
requests background cleanup. Slow ordinary release alone does not terminate a
shared Worker. Explicit cancel/revoke acknowledgement or enforced cancel drain
failure does fail the Worker. Generate owner release also fences publication
when received; already-published user output remains.

## Application shutdown

Application exit atomically enters stopping, fences all new start/Job/retry
work and cancels active Generate Jobs using their frozen cancel-drain budgets.
Other Jobs follow their accepted release/cancellation contracts. Once work has
drained or the Worker is failed, send Shutdown on the control lane.

The two-second graceful-shutdown deadline begins per Worker at that request.
After it, terminate the supervised process group and reap the direct Worker
child. A forced exit can leave an
unpublished generation staging directory; never claim otherwise or scan/delete
it on restart.

## Regression gates

Unit-tested today (host, Worker and contract crates):

- description admission: another build, missing/failing/unreadable binary,
  undeclared plugin, unknown or unclosed Functions, invalid catalog and
  duplicate identities, each scoped to the root or its own entry;
- Hello refusal naming both build identities, plugin/provider/nonce/epoch and
  catalog mismatch, a real framed exchange, and a running stale Worker refused
  by the supervisor as `repairRequired`;
- launch failure as `retryable`, stale-revision and repair-required Retry
  refusal, fresh retry attempts, and shutdown fencing;
- `--describe` round trip and argument selection in the Worker.

Still native-only and to be rechecked after bridge or backend changes:
concurrent first-use across Windows, cancellation during every startup phase,
loss of either lane with exact process-group kill/reap, the full revisioned
multi-realm directory/status UI and both macOS architecture builds. Browser
Mock cannot close these gates.

Prisena remains a local inspection application under development. This
contract makes no claim of runtime third-party plugins, another-language SDK,
signed/notarized distribution or remote release acceptance.
