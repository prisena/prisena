# ADR-0140: Delegate Session source authority to Format Workers

> **Remote reads move to the Host, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) supersedes, for remote sources only, the rule that the Format Worker executes Session reads with per-Job credential material: the Host's Storage Access Layer reads remote bytes and the Worker receives them over a per-Job Range Channel. S3 may keep Worker-side reads as a recorded exception if the layer's measured throughput is unacceptable. Local delegation and ADR-0165 are unaffected. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

> **Partial refinement for SFTP/FTPS captured copies, 2026-10-31:** [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) refines this record's rule that the Worker executes Session reads, for the SFTP/FTPS captured-copy profile only: the Host transfers one file into a Session-bound local copy and the Worker reads only that copy's descriptor. ADR-0242 was decided under the owner's 2026-10-31 delegation; WP12 implemented it on the opt-in Storage Browser path on 2026-11-01 (through [#960](https://github.com/prisena/prisena/pull/960)), and its owner native acceptance is pending. The body below is unchanged.

> [!WARNING]
> **PFO1 transport premise partially superseded by
> [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md).**
> The accepted transport is tonic/prost gRPC over private inherited Unix
> streams with bounded private JSON payloads. Source and credential authority
> decisions remain current. The production adapters use the delegated-authority
> seam after the [Application Worker Cutover](https://github.com/prisena/prisena/pull/344).

> [!WARNING]
> **Local delegation partially superseded by
> [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md).**
> The Host opens a local source without following links and delivers the
> descriptor; the Worker reads only that descriptor and checks its `fstat`
> Revision. Where this record has the Worker open its delegated path, ADR-0165
> governs.

- **Status:** Partially superseded by ADR-0142 on 2026-09-15 as scoped above.
  The remaining decisions were accepted after the owner confirmed all five
  proposed choices. The common authority, credential and revocation seam was
  implemented on 2026-09-17 and integrated into the application by
  [#344](https://github.com/prisena/prisena/pull/344) on 2026-09-20. The
  cutover's Rust workspace test gate passed, and its pinned Silo black-box
  CI gate passed; the PR's local machine had no Docker daemon. Neither that
  gate nor the build-selected variant checks in
  [#355](https://github.com/prisena/prisena/pull/355) establish signed
  credentials, native WKWebView or remote-release acceptance.
- **Decision ticket:** [Decide the Delegated Source Authority
  contract](https://github.com/prisena/prisena/issues/291)
- **Implementation ticket:** [Delegate exact Session source and credential
  authority to the selected Worker](https://github.com/prisena/prisena/issues/308)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Partially supersedes:** ADR-0133 clause 5 and ADR-0136's local-descriptor and
  host-proxied remote-read rules. Their earlier implementations remain recorded.
- **Refines:** the earlier Connection/Access Lease design's placement of
  credential expiry, request/completion gates and secret transport for
  Worker-owned Sessions; host Connection settings and Keychain storage remain.
- **Uses:** [ADR-0139](0139-track-format-worker-availability-independently.md)
  for independent Worker availability, epoch loss and manual recovery.

## Context and evidence

The default `compatibility-all` composition keeps source access behind its
process-local Access Leases, descriptor grants and remote read ports. The
`selected-worker` composition now delegates a resolved source to a trusted
first-party Worker through the common Job interface. Production format adapters
and Worker-owned Session publication are later cutover work, so the static
composition remains the behavior oracle rather than evidence of delegation.

[Research credential handoff and revocation for object_store and opendal inside
a worker process](https://github.com/prisena/prisena/issues/289) established the
exact-library facts. Its report remains on local branch
`research/worker-credential-delegation`, at
`docs/research/worker-credential-delegation.md`; this decision does not merge that
research asset.

The relevant constraints are concrete: `AwsCredential` and today's
`RemoteCredentialMaterial` have no expiry field; updating a credential provider
does not retract cached credentials or signed requests; and separate DataFusion
contexts need not have separate store registries. The existing lease checks
expiry before new requests and revocation before admitting late results.
The new interface must carry those semantics explicitly.

## Decision

Source authority is Session-bound. Credential material for remote reads is
job-bound. The host authorizes and records the source, resolves credentials,
and admits work; the Worker enforces its delegated scope and executes reads.

The Worker is trusted first-party native code. A path or copied credential is
not a technically retractable capability. Scope, read-only behavior, expiry and
revocation checks are Worker/SDK obligations, not host mediation or OS isolation.

### Local authorization and source forms

The host accepts only source selection through its existing native picker or
authorized Explorer flow. At acceptance it resolves the canonical path, checks
existence and the expected file/directory kind, and verifies that every explicit
entry belongs to the authority the user selected. The renderer cannot introduce
an arbitrary path through a job or release command.

| Source form | Delegated location | Required interpretation |
| --- | --- | --- |
| Standalone file | Canonical file path | Read that file; its parent directory is not separately authorized |
| Table selected as a directory | Canonical table root | Resolve format members within that root |
| Table selected through an explicit metadata entry | Canonical authorized table root plus canonical selected metadata file | Preserve both identities; the metadata file must be inside that root |

For Iceberg, the explicit root and metadata selection remain two parts of the
same grant. A Worker must not guess a broader parent root from a metadata path.
Other formats do not gain a synthetic metadata-file requirement.

Acceptance mints a host-owned, opaque source reference bound to the initiating
Window/Open request and selected Worker epoch. Successful Open associates that
reference with the Worker-minted Session handle; it adds no candidate/commit
protocol. An accepted grant does not become invalid merely because Explorer
refreshes or removes the discovery Root. Owner closure, explicit revocation and
epoch loss remain separate lifecycle events.

The host's one-time path validation does not bind future filesystem bytes.
The Worker opens through its delegated path and applies the existing
format-native containment and Revision-witness rules. Concurrent path
replacement remains a risk; canonicalization is neither descriptor-bound
containment nor an OS sandbox. Separate-target Open/Open Latest creates new
authority through the existing authorized action, never by elevating a display
path or opaque member reference into an arbitrary read.

### Remote authority and private representation

The host resolves a remote source from its exact accepted Connection Revision,
Credential Binding and Mounted Root binding. The retained source record contains
the resolved transport/addressing policy, endpoint and signing-region choices,
bucket, authorized prefix and selected object or table entry. These values are
native authority, not renderer-supplied URL fields.

A Session keeps that resolved location and binding. Editing or forgetting a
discovery Mount does not silently retarget it. Connection editing creates a new
Revision for later selections; an existing Session uses its retained Revision
until closed or explicitly revoked.

The versioned private interface separates these records:

| Record | Scope and minimum meaning |
| --- | --- |
| Source authority | Opaque host source reference, Worker/epoch and owner correlation, local or remote location, read-only scope and retained non-secret binding identities |
| Job credential generation | Opaque generation identity, source/job/Worker-epoch correlation, anonymous or static AWS material, and explicit known-expiry or unknown-expiry state |
| Revocation | Exact Connection Revision to fence, correlated to the receiving Worker epoch and a bounded control request |
| Release | Exact existing source/Session owner to retire; it never carries a new path or location |

These are authority/lifecycle records, not a universal format structure DTO.
The operation contract owns field spelling, frame limits and control mechanics;
it must version these semantics and enforce finite field, record and queue
bounds before implementation. Existing PFO1 framing/catalog identities are the
base. Copying `RemoteCredentialMaterial` or serializing an `AccessLease` is not
an implementation of this interface.

A private credential envelope can contain the access-key identifier, secret,
optional token and declared expiry. It travels only between the native host
and the admitted Worker through the bounded private transport. It never enters
WebView IPC, settings, logs, debug dumps, diagnostics, filenames, command-line
arguments or inherited environment variables. Keep secret buffers short-lived
and zeroize owned copies on a best-effort basis; library copies prevent a claim
that every byte is erased.

### Fresh credentials for each reading job

Before dispatching each new remote Open, Query, Preview or Introspect job, the
host resolves one fresh Generation through the exact retained Connection
Revision and Credential Binding. Open starts from its newly accepted source
record; later jobs use the Session's existing source record. The source
location and Target Revision are unchanged by credential renewal.

Resolve after the Worker is ready and the job can be dispatched, rather than
holding credentials through a long startup/queue wait. Check ownership,
revocation and the Worker epoch both before and after the asynchronous
resolution and again at dispatch. A late resolution cannot authorize a closed
owner, revoked Revision or replacement Worker epoch.

The Generation is fixed for that job. The supported Sources are not watched
and do not refresh within a running job. A later job may observe updated
environment/profile material from the same explicitly selected Source. Failure
to resolve fresh credentials fails that job admission; it neither reuses an old
Generation nor switches to the current mutable Connection or another Source.
Worker code does not consult Keychain, profile files, environment variables,
IMDS, ECS, SSO or a default provider chain.

Local source jobs require no remote Generation. Anonymous remote jobs retain
the same source/epoch/lifecycle checks without signing material. Zero-I/O
retained projections resolve no credentials. Offline Generation has its separate
output authority in the generation decision; this record adds no remote writer.

Worker stores, reader factories, providers and credential caches must be scoped
so that concurrent jobs cannot overwrite one another's authority. A shared
bucket name or two DataFusion contexts does not prove isolation. Engine
implementations may share unrelated resources, but retained providers cannot
reuse a completed job's credential authority for later reads.

### Expiry, cache and result gates

Known expiry is an absolute observed deadline. Unknown expiry is explicit; do
not invent a deadline from a token or authentication error. Reject a known
expired Generation before dispatch and check it again before every Worker cache
lookup, new request and retry. Signer cache hits and internal library retries
must not bypass this check.

Keep the existing distinction: expiry prevents new read attempts; a request
already authorized and dispatched may finish after expiry if its job/source
remain live. Revocation instead also rejects its late completion. No automatic
job replay or within-job credential replacement follows from an authentication
failure. A new explicit job can resolve a new Generation.

The Worker gates cache/result insertion and outgoing job results on current
source/job state. The host separately gates their admission by owner, source,
Connection Revision and Worker epoch. Neither cached data nor a successful
credential-provider call is new source authority.

### Connection Revision revocation

The host immediately fences new credential resolution, source jobs and late
reading-job results for the revoked Connection Revision. Explicit prior-Revision revocation
preserves the current Revision; Connection deletion keeps its existing durable
tombstone obligations and revokes every affected Revision.

Send a correlated revocation to every Worker epoch holding an affected source,
including a pending Open. The Worker acknowledgement means the fence is
installed for every matching grant, cache/read attempt and future result, and
matching live jobs have been asked to stop. It is not merely receipt of a
message and does not wait for network drain.

The fence is monotonic for that epoch: a late grant, completed credential
resolution or reordered message cannot restore the revoked Revision. The host
discards results immediately, without waiting for acknowledgement.

If confirmation is missing by the control protocol's finite deadline, or the
Worker violates the fence, mark that Worker failed and terminate/reap it under
ADR-0139. Every Session in that Worker, including unrelated Connections and
Windows, loses its epoch. Other Workers remain usable. The Worker Job contract
must fix the shared control deadline and reserved control capacity; this
decision fixes the outcome when confirmation is absent.

An acknowledging Worker can retain its already-captured structure for zero-I/O
inspection. Such projections remain callable and are not new source jobs;
their retained-only replies do not enter the rejected live-read result lane.
Revoke alone does not erase the structure or automatically close its Tabs.
If the Worker instead fails, its Session state is lost. Neither acknowledgement
nor process termination recalls an already-sent request or invalidates copied
keys at the remote service.

### Session and Window release

Closing the final host reference to a Session, or its owning Window, immediately
retires the corresponding host handles and future admission. Send a best-effort
release to the Worker and discard late replies. The UI does not wait for drain.

The Worker cancels matching work, retires providers and source access, and
releases its owned credentials, caches and retained state in the background.
Release is idempotent. Slow release of one Session alone does not terminate a
shared Worker; ordinary transport/process failures still use ADR-0139. Closing
one of several Tabs for a live Session does not revoke the remaining owner's
authority. Exact Tab/Session reference state belongs to the Session decision.

The host retains a non-secret binding-lifetime reference for each live Session
authority and in-flight credential resolution/job. Ending one job's Generation
must not delete an older Keychain Binding that the same live Session needs for
its next job. When host owners and pending resolutions end, ordinary deferred
cleanup/tombstone processing continues without waiting for a Worker to prove
secret erasure. Deleting the local Keychain item is not cloud-side revocation.

Release and revoke therefore have separate outcomes: release retires one owner
without a drain barrier; revocation requires confirmation of a Revision-wide
read fence, with Worker failure on missing confirmation.

### Format-native scope and closure

Move existing authorization-scope, object-closure and exact-Revision checks to
the Worker/SDK; do not weaken them because the host no longer proxies reads.

Every engine and format read path must resolve through the grant or fail,
including table functions and virtual-file/provider lookup. A read-only SQL
statement does not authorize a different file, URL or bucket. An engine's
default store registration is not a second source grant.

For Paimon, Iceberg, Delta and Hudi, preserve the admitted table root/bucket/prefix,
format-native revision selection, required positive object witnesses and
negative absence observations, and the existing guarded read/validation rules.
Unknown/out-of-scope members remain rejected. A refreshed credential does not
change the retained object set or bind the Session to a newer table revision.

An incomplete or conflicting provider-readable closure cannot produce an
apparently complete whole-table Query. Preserve the format's explicit
unavailable/failure outcome; never query only the convenient surviving members.
Admitted child-file inspection remains inside its table's authority. Do not
replace format-specific closure or provider semantics with a universal table DTO.

The host receives only bounded outcomes and display evidence. Worker-owned
validation is a correctness obligation of trusted code, not evidence that the
host can constrain arbitrary native reads.

### Module ownership and host display

| Host retains | Worker/SDK owns |
| --- | --- |
| Windows, Tabs, Workspace authority and discovery | Session arenas, source readers and native format interpretation |
| Connection/Revision/Binding/Mount settings and revocation records | Enforcement of delegated scope, expiry, read-only access and revocation fences |
| Keychain, native credential input and exact Source resolution | Job-scoped credential/client/provider state |
| Connection Check, bucket/region/Mount checks and directory recognition | Session range/cache/transport operations and format-native object closures |
| Opaque source/Worker/Session/job correlations and bounded safe display | Engine execution, format/engine adapters and bounded outgoing results |

The mixed `remote_access.rs` supplies both host discovery and Session data
access and cannot move wholesale. Shared signer/HTTP primitives must stay
format- and engine-neutral if used by the host. The current custom OpenDAL
adapter and DataFusion integration move with their Worker-owned uses; no new
native OpenDAL S3 backend or default credential resolver is selected here.

Host-private source records retain the non-secret binding needed for later jobs
and explicit reopen. Presentation receives the existing approved source label,
local/remoteness indication, Connection display name and safe availability
reason. Display paths and overview values are not authority. Secrets, native
credential-provider details and transport signing material remain private.
The Session and frontend tickets own the exact retained overview/Tab shape.

## Security posture and supersession

This is a change in trust placement. First-party Workers can access delegated
locations and possess delegated secrets; the host can stop future delegation,
reject results and terminate a failed Worker, but cannot retract path knowledge,
secret copies or remote side effects after dispatch. Worker integrity checks,
read-only SQL and scope validation do not constitute an OS sandbox.

The host/WebView separation and bounded-payload requirements remain. No
third-party Worker, catalog/default credential chain, read/write expansion or
shipping claim is introduced. Signed credentials, native presentation,
notarization and remote release gates remain separate and unaccepted.

This record adds scoped notices to the native/startup contracts, ADR-0133 and
ADR-0136, and the implemented common-seam posture in `SECURITY.md`. The full
coordinated rewrite remains [Archive superseded decisions and revise the
glossary](https://github.com/prisena/prisena/issues/299).

## Implementation and remaining gates

The 2026-09-17 implementation adds the versioned Protobuf source authority,
credential request/supply and Revision-revocation records; host-owned local and
remote source grants bound to one Window/Open request and Worker epoch; runtime
scope, expiry, retry and late-completion gates; and bounded revocation
acknowledgement that fails the affected Worker epoch when confirmation is lost.
The native authority reserves the exact retained binding before releasing the
registry lock for asynchronous credential I/O, so revocation and settings work
remain live during a slow resolver and reject its late result. Connection
mutation drains exact-nonce Revision fences to every selected Workbench.
Session and owner release remove host authority immediately while Worker cleanup
continues in the background, and Worker shutdown closes all source read gates
before draining admitted work.

Deterministic tests cover standalone-file and table-root scope, explicit
metadata containment, path substitution, object/table prefix boundaries,
Explorer generation drift, owner and Worker-epoch isolation, fresh credential
resolution, known/unknown expiry, Generation collision, prepared-Open revoke
races, acknowledged and missing revocation, retained zero-I/O projection, and
source release. Native and adapter-owned credential values use short-lived
zeroizing buffers; bounded protobuf transport buffers are discarded after
handoff and excluded from `Debug`, while common diagnostics carry only safe
identities. Library-owned copies prevent a stronger erasure claim.

This implementation supplies the common authority seam only. Production
format adapters must call the read-attempt and completion gates around every
cache, request and retry, preserve their format-native closure checks, and
publish Worker-owned Sessions under the follow-on cutover. Native signing,
notarization and remote release acceptance remain separate gates.

The related decision handoffs remain:

- [Decide worker-owned Sessions and the host handle
  model](https://github.com/prisena/prisena/issues/292) owns retained host records,
  reference lifetimes, lost-epoch Tabs and explicit reopen.
- [Decide the asynchronous Worker Job model and operation
  catalog](https://github.com/prisena/prisena/issues/293) owns bounded pending
  requests, credential handoff messages, control deadlines, reserved control
  capacity and cancellation/result-retention mechanics.
- [Decide engine-neutral query routing by target
  kind](https://github.com/prisena/prisena/issues/294) owns future name-only
  remote-compute authority and compute-endpoint credentials. Do not model that
  as an empty S3 secret or implement Spark under this decision.
- [Decide worker-owned generation and helper
  processes](https://github.com/prisena/prisena/issues/298) owns the separate
  delegated output-directory and helper lifecycle.

Required evidence for the common seam and later adapter cutovers includes:

| Scenario | Required observation |
| --- | --- |
| Local file or explicit table entry | Host validates the selected scope once; dispatch and SDK reject attempts to widen it through a guessed parent, SQL path or renderer path |
| Explorer refresh/remove after acceptance | Accepted authority remains usable; later discovery follows the new generation |
| Connection/Mount edit during a Session | Later jobs retain that Session's original Revision, Binding and location |
| New job after an environment/profile change | Fresh Generation is resolved through the same Source; earlier jobs retain theirs |
| Resolver failure, device lock or revoke during resolution | No old-Generation/source fallback and no late dispatch |
| Concurrent jobs for the same bucket | No credential/provider/registry collision across grants or Generations |
| Known/unknown expiry and cached reads/retries | Known expiry blocks new attempts; unknown remains explicit; signed/cache reuse cannot bypass the gate |
| Expiry or revocation during a dispatched read | Expiry and revoke follow their distinct completion rules |
| Revoke races with grant delivery or result completion | Monotonic Worker fence and immediate host rejection prevent resurrection |
| Missing revoke confirmation | Exactly the affected Worker epoch fails, including its other Sessions; peers remain usable |
| Confirmed revoke followed by retained navigation | Zero-I/O structure remains accessible; no reading job or new source access is admitted |
| Session/Window close during running work | Host closes immediately, drops late output and sends idempotent release; slow release alone does not kill peers |
| Short jobs on a long-lived Session | Old Binding remains resolvable until its host lifetime references end |
| Table closure damage/drift or out-of-scope member | Existing format-specific rejection remains; no partial-result fallback |
| Payload/log/renderer inspection | No credential leak or unbounded payload; old epoch/grant/job references fail |

The common fake-clock, fake-credential and injected-source gates now run in the
contract, host, runtime, core and selected-Tauri suites. Retain the
format-specific remote/adversarial gates for each production adapter cutover.
