# Storage Browser architecture

> The default product uses the macOS filesystem. The opt-in development build
> uses the Host Storage Access Layer for stock HDFS, S3, SFTP and FTPS browsing.
> The later WP10–WP12 and controlled HDFS sections describe the paused branch.
> [Storage Access Layer](ARCHITECTURE.md#storage-access-layer)

### HDFS on the remote development selection

Selecting a saved HDFS Mount binds the owning Window's Root to its exact
Connection Revision, Credential Binding and literal path. The HDFS Engine uses
the same observation contract and wire as the Local Engine. It registers a
`NoCredential` Root with explicit and manual-only calibration. The Storage
Access Layer handles Kerberos sign-ins inside the Host. A Slice observes
one directory and checks its HDFS File ID before listing. The Storage Access
operation borrows the Connection's session and freezes the listing envelope
with the earlier of its deadline and the Slice's own deadline. A cursor stays
inside that operation. The traversal inspects at most 10,000 entries and
projects at most 5,000.
The large-directory measurements record how the stock NameNode's reply width
affects first-window delivery and reachable rows.
[HDFS directory measurements](research/hdfs-large-directory-measurement-20261122.md)

The Driver takes one dispatch ticket per `list` or `stat` call. Within that
ticket a NameNode RPC admits one physical attempt with a single configured
NameNode and up to three with alternatives. A Standby response or a transport
failure can select another configured NameNode in that allowance. The operation
freezes each endpoint's addresses before use. Kerberos KDC exchanges count
under the same operation envelope. The Driver records the actual logical
requests, attempts, sign-ins and source bytes in `WorkCost`. A Driver-level
retry uses another ticket under the original envelope and Slice. Clean
operations return the successful connection for later expansions.

A durable Connection Revision change enters `Rebinding(AwaitingActivation)`
and retains the Root projection for display. The next explicit browsing
gesture activates the new Binding. An admitted NameNode attempt can finish
before the original deadline while its Storage Session drains. Queued calls
lose dispatch authority and old observations cannot publish against the
rebound Root. Editing the mounted path replaces the process-local Root ID.
Deletion revokes the Connection's sessions. The Check path and
protection outcomes are documented in [HDFS Connections](HDFS_CONNECTIONS.md#check-and-browse-hdfs).
An explicit HDFS refresh checks current Storage Access admission. A successful
Connection Check can therefore recover an existing `Unauthorized` lease.
Kerberos Roots publish their own transport and direct Parquet file Open
when the development selection enables protected reads.

### S3 on the remote development selection

Connections saves AWS Regional or custom S3-compatible settings and named
bucket prefixes. Opening a saved path in Explorer binds its Connection
Revision, Credential Binding, region, bucket and literal prefix to the
owning Window. Every new operation checks that saved identity before
dispatch. A browse operation uses D2's FreshPerOperation for saved
credentials and the anonymous profile for unsigned requests.
[ADR-0235 D2](decisions/0235-freeze-storage-browser-observation-contract.md#decision-gates-and-numerical-limits)

A Slice lists one directory through a Storage Access operation. It owns its
opaque ListObjectsV2 continuation for that operation. Each response retains
raw names and distinguishes object and prefix facets, with malformed or
overlong names reflected in omissions. Compatible endpoints report unknown
consistency and no global order. The Driver starts a new traversal on the
next Slice, and its completion is server-reported. Directory buckets remain
outside the qualified scope.

An edit retains the Window's Root when the saved path is unchanged and
requires a fresh browsing gesture under the updated Binding. Replacing
credentials revokes old Binding instances. Vault Lock fences new operations
and in-progress credential acquisition. Explorer listings carry metadata.
An explicit Parquet Open checks the retained object row against the saved
Mount and binds the literal key for conditional Host reads.
[Range Channel](PLUGIN_NATIVE_LIFECYCLE.md#remote-range-sources)

### SFTP on the remote development selection

Connections stores the endpoint, username, authentication method and
literal absolute mounted path. A native sheet collects the password. For
OpenSSH key authentication, the native picker reads the selected file and
requests a passphrase when the key is encrypted. The Vault entry owns that
material. Portable Settings carries connection and mount data and requires
fresh local credentials and trust after import.

On first contact or a key change the SSH handshake ends before
authentication. Connections shows the observed key. A native comparison
sheet confirms a specific host-key observation against the current
Connection and Settings revision. The trusted pin is local to that Binding.
Connection Check validates the local Vault envelope and private-key header,
if present. Check Path uses one `LSTAT` for a named path or opens `/` and
reads one directory reply. A check can report an indeterminate path when
SFTP v3 cannot distinguish lack of visibility from absence.

The Window's Root uses `FreshPerOperation` and explicit activation. Active
Roots use the Browser's SFTP calibration floors and recovery backoff. Each
directory Slice borrows the current Vault Binding and opens one disposable
SSH connection and one SFTP channel. Its request and cleanup tickets remain
under the Browser policy. It preserves raw names and the server's traversal
order over bounded projection batches. EOF gives server-reported completion.
The entry and request ceilings keep observed rows with partial coverage.
Vault lock fences new borrows. Binding replacement and deletion revoke the old Storage Session.
A trust-epoch change refreshes the Root and requires a new browsing gesture.
For a declared Parquet file, **Open Copy** captures one regular file up to
512 MiB. The source is the currently selected name on the exact Mount.
The copy has its own content Revision. **Copy Again** acquires the current
server file through the retained Mount authority.
[ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md) ·
[SFTP Open Copy](SFTP_CONNECTIONS.md#opening-files)

### FTPS Connections and Path Checks

In the remote development build, add an explicit or implicit FTPS Connection
and save its password through the native Vault sheet. Add a literal absolute
server path. Check Connection validates the local PFTP record. Check Path
uses the Host Storage Access Layer to connect and examine the path.

The first Check Path can observe the server's TLS certificate with the Vault
locked. Review its fingerprint through the native certificate sheet. The
accepted pin identifies one exact leaf certificate for the configured
endpoint. A changed certificate puts the current Binding under review.
Connections and mounted paths transfer in portable Settings. Credentials and
trust are local to the Mac.

After confirmation, Check Path can unlock the Vault through a native
prompt. It borrows the original password and uses one control connection
for MLST and MLSD. It reports
the server's file type or one bounded directory batch with a look-ahead
name. It distinguishes authenticated completion, truncation, indeterminate
paths, interrupted transfers, trust refusals and transport errors.

**Open in This Window** binds the saved Mount to Explorer. An explicit
browsing gesture activates it. First contact can observe the original
server certificate without acquiring a password. Opening a trusted
Mount prompts for Vault unlock when needed. Each new directory operation
borrows the exact Vault Binding and opens a disposable FTPS control
connection. Active directories use the existing FTPS calibration and
recovery policy. A change to the mounted path, Connection Revision or
trust epoch retains the Root in Rebinding until another browsing gesture.

Explorer uses MLSD and delivers bounded windows in server order. Each
window checks the original dispatch and has its own plaintext-byte quote.
A legal end requires authenticated TLS close and a 226 or 250 control reply.
The coverage reports server truncation and names the client could not
represent. Cancellation drops the data socket first. A live control
connection can then use separate bounded tickets for ABOR, the NOOP
sentinel and QUIT. The session retires when the operation ends.
**Open Copy** captures a declared Parquet file through its own control
connection and protected passive data connection. The copy has its own
SHA-256 Revision. Preview, Page reads and SQL use the published descriptor.
[FTPS Open Copy](FTPS_CONNECTIONS.md#opening-files)

### SFTP and FTPS connection lifetime

Both protocols open a fresh connection for each network operation.
Operations that authenticate acquire their own Vault material for the
original Binding and recheck authorization. Lock fences later acquisitions.
Binding or trust changes revoke the old authority and fence late results.
A published copy retains its local descriptor until the Inspection Session closes.

- SFTP uses one SFTP channel. Synchronized channels can drain EOF-first.
  A canceled copy with unresolved requests retires its socket locally.
  Ending the connection with the operation bounds the lifetime of any
  channel entry russh 0.65.0 retains after client-first CLOSE (R1).
  One channel with its own read path addresses R2 and R3. The handler ends
  the operation on rekey because that exchange does not recheck the pinned
  key (R4). Cross-operation reuse still needs a bound for R1, the same
  single-channel discipline and rotation before rekey.
  [ADR-0237 item 8](decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md#decision)
- FTPS rechecks the original Binding and the pinned control certificate
  on each new connection. The TLS configuration and bounded resumption
  cache belong to that operation's control and passive data connections.
  On interruption, ABOR and the NOOP sentinel precede QUIT on a
  synchronized control connection under the cleanup allowances. Reuse
  across operations still needs proof of the original Binding, trust and
  revocation checks for every operation.
  [ADR-0236](decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md#decision)

The restart approval permits reuse after those checks are demonstrated.
The verified lifecycle for both protocols remains one connection per operation.
[ADR-0298 item 2](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md#decision) ·
[#1248](https://github.com/prisena/prisena/issues/1248)

### Observation contract and earlier implementations

On the paused remote branch, HD-10's separate Host file-preparation API uses a
fresh original
Connection/Binding operation for one `getLocatedFileInfo(false)` observation.
The NN leaf retains the paid, correlated logical response; the engine-free
file-observation leaf borrows caller-paid scratch and exposes only complete
content/location views. Core owns the immutable full content witness and freezes
all referenced main/tail mapping service endpoints to numeric tuples. It reads no
DataNode body and retains no block token. The existing process-owned HDFS driver
has typed Check/Observation results under its original 32-slot mailbox, real
producer/vault drain and current publication fences. The Host's distinct
requested-layout storage contract, bounded synchronous decode on the dedicated
HDFS runtime and allocator residual are recorded in
[ADR-0248](decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md).
Its only added graph edge is Core → file-observation (ADR-0245 decision 17);
mapped-storage and DataNode transport remain excluded from the Host. HD-15 still
owns application source/Root admission, so this internal API enables no Open.

WP0 freezes definitions under `prisena-core/src/workspace_browser/{contract,wire}.rs`
and their schema roots for downstream development; modifications after merge
require a CR. Module lists in `workspace_browser/mod.rs` and `driver/mod.rs`
are outside that freeze; each source WP adds its declaration. [ADR-0235](decisions/0235-freeze-storage-browser-observation-contract.md)
is accepted (owner D1, 2026-10-29) and is amended by
[ADR-0238](decisions/0238-revise-storage-browser-contract-v2.md), the coordinator's
CR-1 v2 contract and synchronized migration. The observation core, five Drivers
and sim use that contract; S3's network-byte obligations are a qualified v1
exception described below. [ADR-0239](decisions/0239-complete-storage-browser-native-integration-seams.md)
adds coordinator-approved CR-2 integration seams. [ADR-0246](decisions/0246-retain-prepared-work-through-storage-browser-rejection.md)
adds CR-4's native rejection ownership hook; wire and resource limits are unchanged.
[ADR-0247](decisions/0247-carry-passive-layout-hints-in-browser-status.md) adds
CR-5's optional layout-hint status contract, without enabling its producer or UI.
[ADR-0300](decisions/0300-preserve-hdfs-file-layout-refusals-in-storage-browser.md)
adds CR-7's HDFS erasure-coded and encryption-zone entry kinds and terminal
Open refusal codes. [#1220](https://github.com/prisena/prisena/issues/1220)
owns their producer and presentation.
WP-F defaults WP7's Local/S3 application path; WP-L removes the old Explorer
implementation and its fallback selection. The [gate inventory](research/storage-browser-default-path-gates-20261103.md)
retains each source-bound observation. HDFS/SFTP/FTPS keep their separate explicit
protocol opt-in, and Reader authority remains separately gated.

WP1's deterministic `sim::properties` suite now drives the real observation
core for B01/B02/B04/B05/B07–B13/B21/B22/B25/B30, judging fake-source observations
against the namespace journal and independent accounts; it supplies design
correctness only, and dirty observations remain CatchingUp/Stale until reconciled.
Run `cargo test -p prisena-core --locked workspace_browser::sim::properties`,
increase `PRISENA_SIM_SEEDS` for long runs, or use the printed
`PRISENA_SIM_SEED=<seed>` replay command with the failing test name.

Child locators come from the Driver's pure, synchronous, allocation-bounded
`child_locator`; the core retains the parent raw entry, mints the binding epoch
and carries its native-only `expected_identity`. Local dev/inode/birthtime and
HDFS fileId are checked before every operation, including probes. A replacement
found before local descriptor preparation is preserved on PreparationFailure;
there is no empty-directory substitution. Sources without object identity report
NotObservable, which never proves continuity; missing an expected identity
requires rebinding (IdentityUnverifiable). Entry observation rejects rebound
parents and independently rechecks locator depth. CapabilityFinding makes the
core re-read the directory's complete SourceTraits and apply the reported
qualifications. A different Binding is refused. Any field change, excluding
the Driver's epoch, advances the core registry epoch and retires the old Pass
and continuation. A finding delivered mid-operation that changes the epoch also
stops that operation and queues a fresh Pass of the same purpose under the
adopted epoch (WP-P): its later batches carry the old epoch, and refusing them
had paused every first Local child observation on ContinuationInvalid. This includes Local lookup/identity facts learned at prepare
on a different volume. New evidence may replace old-epoch rows; old evidence is
never relabelled. Local reports a delivered finding once, retaining the finish
fallback only when no finding was delivered. RawName exposes backing capacity.

One physical request owns one ticket. Intermediate stream cuts use
`admit_delivery` without spending another request; the final completion consumes
it. Completed local syscall read-ahead uses `admit_retained_delivery` in its new
Slice without inventing a dispatch. Stop/revoke/deadline fence both paths.
BrowserClock is shared with the core; native instances use one process origin.
Backpressure is an idle Duration starting when a Batch returns, checked on the
next next(). The core runner independently times the handoff, signals
StopHandle(Capacity) and finishes Partial(Backpressure) if polling stops. An
unsent or core-refused result requires restart and cannot transfer continuation.

Ready preparation does not prove that its grant's actor has exited. Both
`Prepared<G>` and `PreparedOperation<G>` carry a mandatory static rejection
function, `fn(G, Box<dyn RetainedOwnership>) -> Option<Box<dyn RetainedOwnership>>`.
Arithmetic refusal, effective Slice refusal and begin refusal invoke it once,
consuming the original grant and reservations. The idle helper returns `None`
only after synchronous destruction actually releases them. An actor-backed
producer requests stop and returns its real unfinished owner and original
payment in `PreparationFailure.retained`; the core charges preparation cost
once and places that owner in the existing endpoint quarantine until actual
retirement. Aggregate payment without this transfer does not make unfinished
work visible to the Scheduler. Raw Drop only provides the adapter's stop and
original-account retention fallback for a live actor; it is not an implicit
quarantine publication. The core continues driving stopped work to explicit
reject or finish and never discards an unfinished future. CR-4 supplies this
native seam; HD-5 supplies the HDFS actor implementation separately.

Driver finish returns unsettled facts and original live owners. After its
operation-specific projection and actual continuation decisions, the core
calls authority settlement exactly once and moves
remaining owners to the common paid reaper. Probe replies carry owners just like
batches; retained result/continuation payment survives finish until final Drop.
Batch omissions are deltas, End is the authoritative Pass total, and failure and
settlement expose cumulative counts; probe/retired/rebound settlement cannot
reset current enumeration totals. Cleanup calls are protocol messages, tasks
are owned-task exit waits, and bytes are bidirectional network bytes including
library traffic. Late replies use their original RequestOutcome; only extra
traffic uses cleanup credit. Local non-network close needs no ticket.

`BrowserPolicy::proposed_v1` runs in the core; each source Driver owns conversion
to its effective limits. Values are **adopted under the owner's delegated authorization (2026-10-31), revisable by measurement** (“已按 owner 授权委托采纳（2026-10-31），可由测量修正”), based on the recorded Local/S3/SFTP/FTPS measurements and existing
Root/Local baselines; the name `proposed_v1` is historical. ADR-0238 records every group and distinguishes measured
facts from chosen headroom/cadences; [WP-P](research/storage-browser-performance-20261031.md) re-measures them before the default switch. UI demand remains default 50 / maximum
500. HDFS's original aggregate ceilings and separate D3 gate remain in force.
WP-P adjusted two scheduler class rates from measurement:
`background_recognition` 16 → 256 and `background_calibration` 32 → 512
requests per 1 s interval (a 50-row window took 3–4 s to recognize, and Local
rescans cut by the class rate froze the live view through the no-progress
rule). Only a LocalVolume account (no Binding) gets these rates above the
visible-directory rate: `Scheduler::requests_per_interval` caps a remote
account at the visible rate in both background classes, and a non-gesture
Observe accepts only the visible and expanded interests (a WebView cannot
select a background or foreground class). A re-observation of an unchanged
file (same kind, identity, size, modification time and ETag, no capability
change) keeps its settled recognition (Candidates or NotTarget) instead of
returning to Unknown. PS-A repairs C1/C6/C4(a)(b) and review F6/F8 from
[WP-P](research/storage-browser-performance-20261031.md); native default-switch
acceptance remains separate.

A native ExplicitRetry may immediately attempt coverage-limited scope, without
waiting for `requalification_at`. Idle and deferred explicit refreshes use
InitialEnumeration with foreground admission, including SFTP/FTPS. The native
class and retry intent survive receipt confirmation, cached interests and
pending automatic Advance/recovery. Automatic work never receives that gesture
privilege. S3 therefore keeps a deferred foreground refresh after a cached
Visible observe, rather than rejecting it as Unauthorized under manual-only
policy. Source acquisition, foreground rate limits, original payment and finite
Slices still apply. All fallible baseline/queue/probe/acquisition checks finish
before a successful ExplicitRetry clears coverageLimited; a failed enqueue
cannot silently enable early automatic work. Automatic limited-scope calibration
still waits the existing 600 s requalification interval.

[CR-6 / ADR-0251](decisions/0251-preserve-native-explicit-retry-origin-in-preparation.md)
adds native-only `PreparationRequest.native_retry_origin`, default `None`,
with `NativeExplicitRetry` reserved for that one validated native branch after
all fallible admission/queue steps succeed. Purpose and scheduling class alone
never establish this origin. Pending and Ready preserve it; original/effective
admission refuses either direction of replacement through the existing CR-4
owner-retention path. It adds no source grant, budget or deadline and never
crosses the WebView boundary. The contract-only migration set all constructors
to `None`. Behavior adoption now has one producer: the already validated native
ExplicitRetry path after successful original funding/queue/work admission, and
only when the final request remains InitialEnumeration with ForegroundDirect.
A work item converted to Probe keeps `None`. HDFS accepts this exact triple
through its existing limited-directory preflight and rejects mismatched use;
ordinary foreground, restored, cached and automatic requests cannot infer it.
The separate RequalifyLimitedScope path and time gate remain unchanged.

No limited Driver state, previous aliases, original payments, rate/cost counters
or limits are cleared by this marker. Deferred/cached interests retain the
validated origin, while prepay/enqueue failures publish no positive origin and
keep the limited fence. A fresh HDFS Slice starts its NN listing from the
beginning; the retained UI viewport stays at the user's current position.
Existing actual-layout quotes and control limits stay in force. The
[behavior verification](research/hdfs-explicit-refresh-origin-verification-20261103.md)
records the real application/Driver regression separately from pending paired
native acceptance.

Requests is a common wire axis, not proof of shared-rate pressure. The native
authority records whether the actual dispatch refusal came from a Slice budget,
a shared request window or authentication. Only a LocalVolume shared-rate
refusal leaves progress/restart accounting unchanged and holds its next Slice
through `rate_interval`. Dirty hints cannot shorten that fence. Scheduling uses
the just-finished Slice, never a parked/sticky traversal. Slice request/attempt,
batch and input-byte bounds, and authentication quotas, keep the original B07
restart accounting. Remote Requests take at least max(rate_interval, the source
interval); SFTP/FTPS recovery remains 60/120/240 s … from the interest's floor,
and S3 keeps its normal window cadence instead of inheriting a 1 s refresh.
Exhausting a bounded S3 window refresh or a Driver/Slice request budget does not
itself pause the view: it only preserves that calibration/rate interval floor.
SharedRate/Authentication refusals and RestartOnly forward sources retain their
Requests pause and recovery. A separate pause already discovered in the same
turn keeps its original backoff; the Local shared-rate shortcut applies only
when there is no other pause.

A successful non-truncated traversal records known Local reach. Its subsequent
dirty refresh does not accumulate no-progress attempts for two or more
interruptions at the same prefix (deadline, slow consumption, resource pressure
or continuation loss). This exemption belongs only to that already-completed
Local scope; any query change or capability/verified scope change clears it.
Non-narrowing query changes do not reset the original B07 restart budget.
It does not exempt
finite Requests budgets. Every attempt still has the original finite Slice and
per-request rate/permit admission, and entries/bytes/residency/backpressure limits
still disclose coverageLimited and the 600 s automatic fence. Initial traversals
and remote RestartOnly traversals retain finite attempt/cumulative-cost bounds:
repeated finite-prefix exhaustion still becomes ProgressLimited (B07), which
neither a timer nor a dirty hint clears.

Observation leases reserve fixed binding/control state, then grow their original
payment before retaining projection, Pass baseline, hint/probe and delivery
state. They have no Pass account. Policy validates hierarchical headroom for
256 directory leases per owner/Root and two Roots in two Windows. Baseline/ACK/
staging allowances follow resident bytes (32 MiB adopted); unacknowledged
count is rows (500), event count is 128, and the 500-row snapshot uses four
chunks with two independent reset control slots. These calculations preserve
reach within actual shared byte limits; they are not new measurements.
Authenticate uses an existing grant only for the registered SFTP/FTPS profiles
and shares the adopted four-per-minute binding acquisition budget. ManualOnly
sources require a ForegroundDirect command for discovery/requalification;
automatic interests read cached projections or stay NotActivated. WP7 supplies
the native gesture provenance; retaining an interest does not permit polling.

### Large directories without an index

[ADR-0243](decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)
keeps the current projection at `ResidentWindow`. An Observe requesting
`NameWithinQualifiedIndex` returns `UnsupportedProjection` before creating a
lease or preparing source work. Ordinary navigation reports `RetainedOnly` or
`Unavailable` relocation, never an index or source-seek promise. The named
`index_projection_stays_refused_until_d9_triggers` regression exercises both
paths through the core command and delivered-status interfaces.

The following are **code-derived bounds**, not new WP13-M measurements or
guarantees that every listed item is reachable. Source response sizes, time,
permissions and the reader's paging cadence can stop a traversal earlier.

| Source | Current bounded reach and ordering |
| --- | --- |
| Local | Scan at most 10,000 native entries; the current Browser projection can retain that scanned set within its count/byte bounds. The legacy 5,000-visible-entry baseline is not an additional new-path cap. Filesystem enumeration has no global name-order promise. |
| S3 general bucket | Qualified raw-key ordering; the 20,000-row resident bound can stop forward collection if unread rows fill it. Paging while collection runs can release browsed rows, but reclaimed ranges are not source-seekable. |
| S3 compatible endpoint | Same resident bound; ordering within one returned page does not establish global ordering across pages. |
| SFTP / FTPS | Server-reported order and at most 20,000 resident rows; the generic Slice also limits 2,000 batches, 4,096 requests, 64 MiB source bytes and 45 seconds. A batch is protocol-specific, so those numbers do not promise one million reachable entries. Server truncation remains possible. |
| HDFS | Its separate discovery contract caps visible entries at 5,000 and does not continue a listing across Slices; an index cannot widen that source authority. |

The window and retained evidence are process-local; no listing or index is
persisted. Coverage, stopped-listing reasons and unavailable earlier windows
remain visible. A shown count describes retained/observed items, not an exact
whole-directory count. Resident filtering or ordering cannot establish complete
search or global ordering. [WP13-M](research/storage-browser-execution-plan-20261029.md#wp13-m-触发数据波次-4-c-线现在s)
owns fresh reach/cadence, traversal, memory and owner-workflow measurements;
historical [WP-P observations](research/storage-browser-performance-20261031.md)
retain their original source and limits. Index remedies still require their
recorded ADR-0243 trigger decision on map #912.

### Remote layout hints (WP14, ADR-0244)

WP14-1 adds optional `BrowserViewStatus.layoutHint`. Its `formats` holds
1..=64 unique `BrowserFormatCandidate` values,
strictly increasing by the format id's UTF-8 bytes; each id is nonempty and
at most 128 UTF-8 bytes. Native producers use `BrowserLayoutHint::try_new` after
funding their evidence/publication storage. The generated schema covers shape,
count and character limits; the constructor and WebView receiver additionally
reject byte overflow, duplicates and noncanonical order. They do not sort or
normalize the input, infer a format, or alter callability.

The fact belongs to the same committed view as the rest of status. It follows
Complete/Begin, Patch and standalone Status rules, including the segmented
snapshot's End commit and the standalone committed-view fence. Absence is not
a negative table claim. It is not Entry Recognition, a source grant or an Open
input. WP14-2 supplies the native producer described below; WP14-3 presentation
and WP14-4 container/native acceptance remain separate. Local, HDFS, legacy
and file-row Open behavior are unchanged.

`RecognitionCatalog::directory_layout_rules()` borrows the admitted directory
declarations without cloning their strings or marker arrays. `RemoteRecognition`
retains the existing catalog owner and version; file recognition keeps its
existing extension-only version, so marker-only changes do not reset file rows
or schedule their recognition. The application passes this metadata to the core without
issuing requests. A format whose directory rules already admit RemoteProxy is
excluded from S3 hints, including when another provider's rule has deeper
markers. CapturedCopy is file-only and does not make an SFTP/FTPS directory
callable. Eligible hint formats therefore carry native `Unsupported` callability.

`browser/layout.rs` owns a bounded marker index and evidence within each lease's
`Projection`. Only single-component admitted markers are evaluated. Names are
compared as raw bytes and kinds must match; no normalization is performed. The
S3 Driver's canonical Prefix raw key retains its terminal `/`, so its match is
the literal directory marker plus that one delimiter. The original raw key is
retained for source-range comparisons and withdrawal. Extra delimiters, literal
percent escapes, case variants, symlinks, unknown and unsupported kinds cannot
become a marker through this adaptation.

Positive evidence survives ordinary window eviction and filtering. Reconcile
withdraws it at the point a qualified range or completed server-reported scope
admits negative membership, including when the old marker row is no longer
resident. Pass membership, observation intervals, capability/directory epochs
and the original baseline cut still fence that decision. Partial or unknown
coverage makes no negative claim. Kind/uncertainty changes, capability epochs,
rebind/release and Revoked/TrustChanged fences retire the applicable evidence;
a catalog-version change recomputes only from current retained rows.

The original observation reservation pays the rule/index/evidence quote before
installation, retains bounded future raw-key replacement headroom, and prepays
the row window plus hint/status/encoding copies together before publication.
Layout payment failure drops the optional positive hint without stopping the
listing. The coordinator-approved CR-5 accounting accessor
`BrowserLayoutHint::retained_bytes()` exposes actual vector and string capacities
without changing wire fields or schemas. Delivery counts every retained view's
hint, so an ACK baseline or pending snapshot remains paid after withdrawal or
catalog replacement; only actual owner retirement releases that payment.

### Application integration candidate (WP7, 2026-10-30)

`workspace_browser/application.rs` and `application/source.rs` own a native
service per Workbench, a process-shared scheduler, typed command validation,
source preparation, bounded receipt replay and Channel subscriptions. The
facade in `src-tauri/src/host.rs` obtains the actual calling WebviewWindow's
registered Workbench. Native mints its Window identity and document epoch;
wire roots accept neither. A page-load Started callback retires the previous
document, clears its subscriptions/receipt ledger and stops its work. Old
asynchronous preparation retains its task payment and cannot publish into a
replacement document, a removed Root or a canceled preparation version.
Root removal and Window destruction fence Browser work independently of
Inspection Session/Run source ownership.

WP-L uses Storage Browser for every native Local/S3 Explorer. The old
`list_workspace_entries`, `recognize_workspace_entries`,
`accept_workspace_entry_source` and `storage_browser_enabled` commands and their
DTO roots are removed; no renderer or environment value selects an old path.
Only the protocol opt-in is process-frozen
([ADR-0253](decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)):
HDFS/SFTP/FTPS require exact `PRISENA_STORAGE_BROWSER=1` without
`PRISENA_STORAGE_BROWSER_LEGACY`. The old marker's presence continues to deny
that opt-in, even with value `0`, preserving the previous protocol refusal for
existing launch environments. `PRISENA_STORAGE_BROWSER=0`, empty or other values
leave Local/S3 Browser available and keep optional protocols disabled.
`storage_browser_opt_in_enabled` reports this narrower choice through the
Rust-defined scalar `StorageBrowserModeResponse` and generated validator.
SFTP/FTPS mutation, trust, credential, Check and Mounted Root guards, and HDFS
Check enforce opt-in independently of the Connections UI. Browser Mock supplies
a presentation-only Browser port and cannot select native authority.

`workspace_root.rs` now retains only native Root selection, presentation and
handoff: the original Local RootHandle, volume facts and bound recognizer, or
the exact mounted S3 AccessLease, plus protocol facts and HDFS activation seed.
It stores no listing, cursor or entry cache and runs no discovery operation.
Local Driver, recognition and Browser Open still share the selected descriptor;
Browser owns cancellation/drain and native row witnesses. Root removal and
Window/document retirement use the existing Browser fences. Accepted Session
and Run source owners remain independent of the Root.

Observe, gesture-observe, advance, release, ack and reset use the existing
wire roots and their validate methods. The facade receives Tauri's JSON value,
counts its encoded request without allocating another buffer, then deserializes
the bounded Browser request. This does **not** bound Tauri's earlier generic
JSON parsing allocation. Native refusals are command-return receipts; only
bridge failures reject the frontend Promise. The adapter reuses the core's
Receipts ledger across replacement of a Root's core, translating internal
request sequences without replaying an accepted command. Its additional
control/metadata reservation and Local/S3 Driver accounts use the shared
BrowserPolicy scheduler. Local Root descriptor ownership is paid separately
from the core's Slice and is attached once to the original shared handle, after
its descriptor in Drop order; reloads do not duplicate that payment and a weak
reference count never substitutes for actual descriptor closure. Native selection
opens it outside the windows lock; the browser's memory-only factory adopts it.
Directory preparation and remote client/acquisition work run in paid Slices.
Cancellation checks its captured version and leaves an already installed engine
valid. Inner request sequences advance only when the core recorded the request;
an encoding refusal cannot permanently desynchronize later commands.
`application/wake.rs` forwards Driver results unchanged and sends
a coalesced wake notification. The core's `next_deadline` supplies the next
confirmation, operation/cleanup, queue fairness/rate, credential-recovery or
automatic-calibration deadline. A live Window's pump sleeps until that deadline, capped at
5 s; with no work it backs off for 1 s. Commands notify after their state/receipt
changes, and revocation/configuration transitions do the same. The cap also
bounds missed wakes and Local suspended-clock detection. Retained-owner reaping
and joined runners whose tickets refuse retirement use the 1 s floor, preserving
payment. Reaping deadlines are scoped to the original native Window, so a peer's
retained cursor adds no 1 Hz timer. Final scheduler payment release notifies its
original Window, as well as eligible queued Windows, after releasing the scheduler
lock. Local budget payment release notifies its installed pump after releasing
the budget lock, so weak payment/output monitors can be reaped promptly.
Memory-only transfer and shared metadata release also notify eligible queued
Windows; waiting work retains a deadline fallback. These notifications do not
cover every retained monitor's transition to zero: a monitor without a payment
release notification still uses the 1 s retirement fallback. The fixed 100 ms
fallback is removed.

Root removal/switching, document replacement, Window close and fence notify after
their native state changes. A closed or fenced Window's pump keeps its original
cleanup responsibility after the engine or application adapter is dropped. It
uses the existing 1 s fallback only while that Window has retired owners; if
only task payments remain, it parks on release notifications without a timer.
An I/O task that never exits and holds only a task payment retains that payment
and a parked cleanup future, without periodic reaping turns. Fence alone also
leaves engine-owned handoffs paid until close or engine drop; it does not resume
source work. Once both task payments and retirements are gone,
the cleanup loop exits. Each payment counts its retired owners, including those
temporarily being inspected outside the scheduler lock. A concurrent collector
therefore cannot hide a live retirement or let its original pump exit early;
the Window queries traverse held payments once.

Recognition contributes a deadline only for eligible visible/pinned Unknown
candidates and their shared rate window; no idle turn spawns a speculative recognition task.
Publication invalidates the recognition scope before fallible funding, fencing
both single and batched admission until publication succeeds. Its existing
projection traversal summarizes visible, non-uncertain Unknown pins and window
rows; settled, invisible or uncertain rows alone trigger no deadline lookup.
Rate-limited recognition resumes at rate_end; resource-blocked work uses the
idle retry floor. Queue admission precedes the rate debit, so the last paid
token produces work. A locator marked Unavailable counts as progress and does
not delay the next candidate. Completion clears the in-flight flag before
notifying the next turn. The 1 s floor and 5 s sleep cap are D8: **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**.
The PS-E controlled Local tests retain event-driven pumping with an independent
120 s diagnostic watchdog. Their test-only stream backpressure budget is 240 s,
so the runner's real Tokio handoff timer cannot expire before that watchdog.
The controlled wake detector uses a frozen continuous/absolute-clock sample;
explicit injected wakes still work. Native Tracking tests retain a monotonic
clock and deadline-driven pumping. A default real-start test accepts either a
started stream or sanitized startup failure and checks teardown returns the
Local budget to its own baseline. These are test controls, not D8 changes or
new native application acceptance.
Each core runner (`settle::Launch`) also
notifies the installed pump (`StorageBrowser::set_wake`) after its Ready, Step,
Paused, Finished or PreparationFailed message is in the channel: a Driver-side
notification alone can precede the enqueue (WP-P measured S3 first windows of
~225 ms instead of ~125 ms with the former fallback). If a terminal message
arrives before its task exits, the core polls the JoinHandle with the pump's
waker; actual task exit wakes retirement, with no self-wake loop or extra polling
task (F8). An exited task with no terminal is settled as a sanitized Protocol
failure, never an expired deadline that remains perpetually ready. Outstanding
dispatch/cleanup tickets still prevent retirement and retain payment.
If panic leaves a ticket permanently in flight, the lease retains its running
slot/payment and retries retirement every 1 s; reopening the directory is needed
for new work rather than in-place retry (the existing B12 limitation).
Terminal receipt alone does not release resources. Every turn that delivers
events coalesces one immediate next wake; an idle turn does not wake itself. Each bounded turn yields,
so segmented snapshots do not wait one timer interval per event. Control,
confirmation and description commands use Tauri's async dispatch attribute:
mutex waits are off the native UI thread, as specified by the
[Tauri command threading contract](https://v2.tauri.app/develop/calling-rust/#asynchronous-commands).
There is no claimed fixed millisecond bound for all core bookkeeping; collection
and byte limits bound its work. Root I/O and Channel sends remain outside the
application state lock. A preparation task keeps its reservation until exit,
including after its caller's timeout. The owner subscription count is bounded
by `policy.projection.directories.count`; a lost receipt cannot create an
unbounded collection, and reload retires every old lease.

The frontend port is one module-level singleton per document. Each new
observation receives its own Tauri Channel; existing-lease updates retain that
sender and do not deserialize a replacement Channel. Tauri assigns an independent
transport index to each native Channel construction, so reusing one JS Channel
across observe invocations would reset indices and lose messages. The port test
uses the real Tauri JS Channel to cover this, including two leases and a passive
update. Refused/replayed new observations drop their unused sender and send the
normal terminal marker to release its callback. **The receipt precedes source
preparation and the first Channel event by construction:** after the controller
installs an observe receipt, the port calls `storage_browser_receipt_received`
with its existing BrowserViewRef. The core's idempotent receipt gate holds
initial source work and events until this actual native owner confirms it.
The port retries confirmation transport failure once. A second failure is
associated with that lease: the controller shows the translated transport
failure and Retry, retaining its ability to release. Retry releases that lease
and observes normally. Unconfirmed leases never occupy the process scheduling
queue. BrowserPolicy sets a per-owner cap of 32 and a 30-second monotonic
confirmation deadline (both D8 values, adopted 2026-10-31); expiration retires the lease,
subscription and original payments. Document reload is an additional fence. Native tests hold the confirmation and assert
zero HTTP requests/events, then release it. A frontend test asserts the lease
is already installed when confirmation runs.

The existing bounded unknown-lease buffer remains defensive: at most
`MAX_BROWSER_SNAPSHOT_ROWS + 4` events and
`MAX_BROWSER_SNAPSHOT_BYTES + 4 * MAX_BROWSER_EVENT_BYTES` bytes, from generated
envelopes, including the 42-event regression. Native sends the original
BrowserEvent through Channel with compact serde_json encoding, with no event
rewriting, JSON-text-in-JSON wrapper, extra application event queue or polling
from the WebView. Core ACK/backpressure still bounds outstanding delivery;
pending frontend releases retain their existing 64-item oldest-drop rule.

The native gesture command and a one-use native mount-gesture credit derive
ForegroundDirect and activation. The latter continues the original selection
gesture without requiring a second click or credential acquisition.
Ordinary observe rejects foreground/activation/explicit-refresh claims.
Gestures and advances pass the scheduler's foreground_direct rate gate. The
application control account's connection/endpoint/binding keys are native-Window
specific, so one Window cannot spend another's control rate or preparation quota.
Actual source credential quotas remain shared by Credential Binding.
Accepted query/pin intentions have their own measured reservation. Advance uses
those intentions to promote the existing observation through the normal observe
seam, after navigation has been validated or has met the ManualOnly authorization
gate. Invalid cursors never initiate discovery; the external receipt still replays
once, and deferred advancement keeps ForegroundDirect. After the mount credit is consumed, passive rendering only reads cached
content or shows NotActivated; Connect/refresh/expansion is explicit. Credential acquisition is charged to the real native credential Binding,
using the shared independent minute budget. WP8 enables Local budgeted calibration and lazy FSEvents on this opt-in path;
At the WP7 checkpoint S3 was ExplicitAndManualOnly; WP9 now supplies its budgeted calibration. WP10b/WP11b subsequently added opt-in SFTP/FTPS browsing, and WP12 added Open Copy. HD-3 adds opt-in HDFS Connection Check; HD-6 connects manual HDFS browsing with a separately owned native activation continuation.
The core's cursor, epoch and ACK rules remain owned by CR-1, without local
copies or modifications of those rules in this adapter.

Registry-change notifications trigger a read of the actual native registry,
never trust the event payload as configuration. A changed access revision or
Mount scope calls rebind_root, stops the old Browser generation, preserves its
projection with Rebinding(AwaitingActivation), and performs no new login.
The next gesture replaces the Root observation; old child references are
released before new parent evidence can name children. The frontend retains
one old Root projection for display until the new snapshot commits, including
a failed authorization; its old references cannot be ACKed or opened. After
reauthorization, workspace_root publishes the new native name/URI/Connection
facts as presentation. An event-driven summary read updates the heading without
changing the original Root binding or accepted Session authority. Document reload does
not bypass a pending rebind. Explicit revision fences additionally call revoke;
configuration edits do not revoke an existing Session's original AccessLease.
The SIMPLE HDFS selection uses this activation lifecycle for Connection edits.

#### Implemented CR-2 seams (ADR-0239)

- `settle::admit_preparation` preserves all identity/intent/authority fields,
  admits only componentwise narrowing of Slice/cleanup limits and reservation
  deadline, and separates changed binding (ContinuationInvalid), malformed
  intent (Protocol), increased limits/resources (Limit) and wall expiry
  (OperationExpired). The runner uses effective batch/entry bounds. Compatible
  S3 with unknown ordering admits NoGlobalOrder rows without inventing an
  ordering capability. Real S3 B23/B24 in-flight tests now dispatch and pass.
- `browser/recognition.rs` owns paid EntryWitness/RecognitionWork and
  `commit_recognition`. Its exact cache key includes directory/mount/binding,
  native row and observation evidence, capability epoch and declaration-rule
  SHA-256 rule version. Owner/view release, changed rows/bindings/epochs or rules reject
  late results. Observation space is prepaid before background work allocates
  bounded results. BackgroundRecognition uses queue/permit fairness, reserves
  resources before `admit_rate`, and resumes admission at the shared `rate_end`.
  A rejected entry witness
  becomes Unavailable until fresh rules/evidence, allowing later rows to proceed;
  it reads only current-window or pinned candidates under an explicit interest,
  never the entire resident cache, and never enumerates/acquires credentials,
  and HDFS recognition remains disabled. Results use ordinary core snapshots
  or patches; row updates/capability/rule changes reset them to Unknown.
  PS-C (WP-P card C3) processes siblings from one view/observed parent and
  structural kind in one blocking task, sharing the original task/permit
  reservation. Initial and subsequent candidates acquire their operation and
  witness resources before the single `BackgroundRecognition` debit, including
  the existing remote rate cap; resource refusal spends no token. The last
  token reaches a candidate or a deterministic locator exclusion, with no
  second queue admission after the debit. An unusable locator is Unavailable
  and counts toward batch size/progress without another worker; its publication
  joins the batch's one Patch. Completed, still-current witnesses are committed
  with that publication. The first paid candidate executes even if its
  observation changed while waiting for the blocking worker; the ordinary
  commit fence rejects late results. This preserves PS-A's last-token rule
  without a stale-start one-second retry gap. A completed or deterministically
  excluded candidate reports progress; a panicked worker releases its original
  payment and keeps PS-A's bounded retry behavior. The shared Scheduler
  supplies the exact `rate_end`, and the last reservation
  alias releases its payment before waking queued pumps. A batch
  admits at most **32 candidates**, and stops admitting another candidate after
  **20 ms**, including parent preparation. Both are D8 values: **已按 owner
  授权委托采纳（2026-10-31），WP-P 测量可修正**. The wall is checked between
  candidates using the injected monotonic `BrowserClock`; a synchronous
  filesystem call already in flight can exceed it. Constants live in
  `policy::local`. Admission traverses the current window in its displayed
  order, then off-window pins. Publication retains only the ordinary window
  IDs and invalidates the checked slots; it never scans/hashes resident rows
  for recognition. The slots and pin quote are built lazily only when a real
  recognition request needs them, then reused by siblings until invalidated.
  With no installed recognizer this work is entirely absent. Admission tests
  Unknown before other row predicates and does not scan all resident rows for
  each sibling. Batch scope checks retain lease, binding,
  observed directory, capability/rule epochs and owner authority; changing the
  first row alone does not cancel unchanged siblings. Every result still
  undergoes its own complete witness check at commit.
  Cancellation of the awaiting task, view/document retirement or Root close
  stops further work and refuses late publication. An unfinished blocking call
  retains its actual task/descriptor payments until it exits.
- Native Local selection retains one RootHandle shared with recognition and
  the Local factory. The Driver exports a bounded native DirectoryWitness
  containing the observed ancestor identities; Open checks this proof when
  opening the parent descriptor. HeldCandidate checks the original file
  identity/metadata and opens relative to that descriptor with no-follow flags.
  Accepted candidates retain the shared Root FD plus bounded ancestry, avoiding
  one extra permanent parent FD per Session. Open preparation prepays temporary
  descriptors/tasks; accepted source metadata keeps its original payment through
  every Session alias. The existing Job/FileReadLease policy funds its grant.
  Recognition reads that held candidate. `source_authority::local_held` obtains
  either the exact descriptor or FileReadLease through the held parent; the
  existing revision/size/sibling/OFD/deadline checks remain. Paths in Worker
  source descriptors are labels/bound extensions, never a replacement source
  lookup. Directory sandbox-extension issuance retains its existing identity
  checks and separate policy.
  For an offline recognition batch, `RecognitionParent` holds only the
  no-follow ancestry **below** the shared Root FD. RootHandle retains its original
  selected-Root name/identity validation; above-Root ancestors are not an extra
  recognition binding. Cached FDs and memory use the original recognition
  operation payment, with **no additional Scheduler reservation**. The existing
  6-FD file quote leaves three structural transient slots (held file plus the
  two temporary Root-validation FDs), so at most three below-Root ancestors fit;
  directory marker allowances come from the compiled LocalFd catalog. The
  marker peak is max across formats of the sum of marker path depths within
  that format: formats run sequentially, and a probe borrows its already-held
  root rather than cloning an FD. The contract still bounds four markers at
  depth four (at most 16 extra FDs), and the native runtime supplies that
  immutable, bounded quote with the rule version. Current Delta/Iceberg/Hudi/
  Paimon declarations each have one one-component directory marker, hence one
  extra marker FD and **7 = 6 + 1** total recognition FD. Root + watch + directory
  recognition + Open + Pass is **1 + 8 + 7 + 8 + 8 = 32**, preserving the Root
  ceiling. Changing compiled shapes changes the quote; a batch refuses a
  changed quote. Deeper parents use
  the original bounded directory walk at each fence, retaining one paid parent
  FD. Neither route consumes Open, Pass or watch headroom beyond the original
  recognition quote; the default single-watch/single-Pass/file-recognition/Open
  combination remains 1 + 8 + 8 + 6 + 8 = 31 of 32 FD. If a cached parent fails
  construction, walking preparation is attempted; if batch preparation also
  fails transiently, each candidate independently retries the original walking
  path instead of making the whole batch Unavailable. These candidates retain
  recognition-only isolation and individual pre/post fences.
  Each candidate has one ancestry pre-fence and one ancestry post-fence around
  the complete offline hint. Every below-Root link uses a single-component
  `fstatat(AT_SYMLINK_NOFOLLOW)` comparison; candidate opens are single-component
  `openat(O_NOFOLLOW)` and retain the observed identity, ordinary type, size and
  mtime checks. Repeated catalog opens keep independent file offsets and check
  only that leaf, without walking/rechecking ancestry again. If C is the number
  of RootHandle absolute path components (including `/`) and D is the below-Root
  depth, a cached pre/post fence each uses C + D + 1 name lookups: C Root-directory
  opens, D link stats, one leaf open. Catalog leaf reopens are additional constant
  work; there are exactly 2D below-Root link stats per candidate. Walking fallback
  each uses C + D + 2 lookups (including `.`). Parent construction and the final
  batch fence add bounded once-per-batch work. Network-volume latency still
  requires WP-P measurement.
  The final batch fence is intentionally conservative: if it observes replacement
  during an A-B-A rename interval, previously successful per-candidate results
  become Unavailable even if A is restored before publication. Fresh observation
  resets them. Recognition-only candidates cannot issue a FileReadLease or enter
  `source_authority::local_held`; successful hint validation never turns the
  temporary ancestry into Session authority. The batch drops its cache and
  original payment after actual work exits. Exclusions take effect in the engine
  immediately but normally publish with the batch; abort/panic can leave them
  pending until a later (possibly unrelated) publication.
- `prepare_open` resolves owner/view/entry; `accept_open` rechecks it after
  source preparation and immediately before installing the Opening. Final
  in-memory acceptance follows Workbench → Browser lock order, shared with
  fence/document retirement; descriptor I/O precedes both locks. Local
  and S3 use the existing Session/Run machinery. S3 uses the native row locator
  and current Binding with the existing SessionSourceAuthority path.
  SameObservedObject refuses S3's unobservable cross-operation identity.
  BrowserSourceRequest/BrowserOpenTarget carry safe selections, projections
  and Root references; Rust generates their schemas and TS. The optional
  `BrowserSourceRequest.copy: { limitBytes }` consent is required for an
  SFTP/FTPS file and must equal its current Root profile. A missing or
  mismatched consent, or any consent on Local/S3, is InvalidRequest (the
  command returns `storageBrowserInvalidRequest`) before source acceptance.
  `RemoteRootFacts.fileOpen` advertises `direct`, `copy` with `limitBytes`,
  or `none`: S3 reports `direct`, SFTP/FTPS report `copy`, Local
  has no remote facts, and HDFS mounting remains unavailable. Both copy
  limits reuse the capture policy's 512 MiB D8 cap (已按 owner 授权委托采纳
  （2026-10-31），WP-P 测量可修正). The Job wire admits `copyingSource` for
  the Host pre-submission stage only; Worker state forwarding cannot
  emit it. `OpenCopyFailureCode` exports the closed `capturedCopy` failure
  subset from `CaptureFailureCode::ALL`, plus orchestration's `vaultCanceled`;
  the extensible Job failure `code` keeps the existing operation failure
  bound of printable ASCII and 96 bytes. The Open adapter reads the
  Root-summary API separately for presentation; the Copy UI is described
  under [Explorer and Tabs](#explorer-and-tabs-wp12g).
- `application/s3_source.rs` defers HTTP-client construction and rebind-time
  acquisition to the Driver's paid prepare. Every S3 prepare also compares the
  current native registry binding/scope, so a delayed registry event cannot
  authorize another Slice under edited configuration. Initial mounting hands over its
  original AccessLease for scope/pool handoff. WP9 selects FreshPerOperation
  only for background calibration. Explicit gestures retain the valid mounted
  Generation, including after reload. Locking the vault
  does not revoke issued material. Registry changes retain old projections until a useful
  new observation, and await a real in-Root gesture before a lazy factory can
  reauthorize. The original Binding's minute quota is unchanged. Sessions
  retain their independent original Binding/Revision. The S3 subsection below
  records WP9's acquisition, window calibration and recovery behavior.

Registry read failure suspends the affected Browser Root with a bounded visible
UnknownCause issue; it never silently removes it. A failed core rebind also
suspends the old generation, preventing Open even after capacity recovers.
A stale Connection/Document revision reports ContinuationInvalid, missing
configuration NotFound, and explicit revocation Revoked. Credential acquisition
and internal settings failures remain distinct. Open preserves capacity,
revocation and changed-row codes for translated frontend recovery.

Native Root selection retains the original descriptor across Root rename;
Browser Open validates the observed ancestry. The Browser service remains lazy
per Workbench, and its registry/vault subscriptions fence the same native owner.
Candidate-directory keyboard Open uses the context-menu route (Shift+F10/menu
key, then Open); Enter and arrows continue folder disclosure.

#### Remaining parity and acceptance gates

WP-L retires the fallback after WP-F; the
[default-path gate inventory](research/storage-browser-default-path-gates-20261103.md)
retains the original default-path workflow and source/artifact identities.
Deleting the old implementation does not create another native acceptance run.
Direct file and directory Browser Open use native source-admission seams; a
plugin needing an additional metadata-file picker is conservatively refused
with translated UI text. Recognition remains a hint, with no source authority.
HDFS/SFTP/FTPS default activation, Reader file admission and release qualification
remain separate. The owner's Sleep/Wake exception stays unrun and unpassed.

D8 numbers are adopted under the owner's delegated authorization (2026-10-31), revisable by measurement. WP8 enables Local automatic
calibration and WP9 the S3 behavior below on the Local/S3 Browser path.
HDFS/SFTP/FTPS application scope remains behind explicit protocol opt-in. Owner native B20
and the Local/S3 smoke in LOCAL_ACCEPTANCE are pending. Browser Mock and Rust
component tests cannot establish that acceptance.

#### Reproducible migration comparison

Run from the worktree; fixtures, logs and child process output stay in
`target/wp7-checks/`:

```bash
cargo test -p prisena-core --locked --features storage-browser-measurements wp7_migration_comparison -- --ignored --nocapture
cargo test -p prisena-core --locked --features storage-browser-measurements review_migration_report -- --ignored --nocapture
cargo test -p prisena-core --locked review_production_pump -- --ignored --nocapture
```

The opt-in feature adds no dependency. It enables Local operation counters in
core/Host and a counting global allocator **only in the core test executable**;
it is absent from default production builds. The comparison starts six isolated
child processes: old/new Local with the same 10,000-file directory, then old/new
S3 with 500 and 5,000 keys. The HTTP fake runs in the parent, so its allocations
are excluded. Credentials, runtime and fixtures are set up before measurement;
both modes include cold Root/client construction through the first complete
50-row display. New measurements use `ApplicationBrowser::start()`, not a test
loop driving pump(). Shell/Channel transport and WebView rendering are excluded.

One debug test-environment run produced (milliseconds and bytes):

| Source | Old first 50 rows | New first 50 rows / browse phase | Old heap peak | New heap peak | New peak paid reservation | HTTP old/new |
| --- | --- | --- | --- | --- | --- | --- |
| Local 10,000 | 1.40 ms | 7.09 / 6.28 ms | 85,903 B | 468,535 B | 37,100,542 B | 0 / 0 |
| S3 500 | 346.23 ms | 355.06 / 354.92 ms | 248,351 B | 1,458,794 B | 69,860,418 B | 1 / 1 |
| S3 5,000 | 342.25 ms | 350.51 / 350.36 ms | 248,351 B | 1,821,673 B | 69,890,840 B | 1 / 2 |

The heap columns count live Rust global-allocation requested bytes, including
the reported baseline (Local old/new 53,428/53,425 B; S3 56,037/56,034 B).
They exclude allocator overhead, direct C allocations, mappings, thread stacks
and allocator-internal realloc transients: they are measured Rust heap peaks,
not RSS or whole-native heap bounds. Paid reservation is the scheduler's peak
aggregate policy ceiling, not observed heap use. The old path has no equivalent
ledger, so the comparison uses the same measured heap metric for both paths.
The instrumented allocator can affect timing; this is not native application
acceptance or a production performance guarantee.

Local counts use the same **explicit calls/entries issued or consumed by this
code** definition, including Root construction and validation:

| Mode | Directory opens | Read calls | Entries consumed | stat calls | Volume queries | Cached type queries |
| --- | --- | --- | --- | --- | --- | --- |
| Legacy | 51 | 51 | 51 | 9 | 2 | 51 |
| New, real pump | 181 | 2 | 584 | 27 | 6 | 0 |

Directory opens count explicit openat/read_dir calls; reads count ReadDir::next
or getattrlistbulk calls, and entries count consumed iterator/stream records.
Stat counts explicit symlink_metadata/File::metadata calls. fstatfs/fpathconf and
DirEntry::file_type are reported separately. These are API-operation counts,
not hidden libc/std read-ahead or canonicalize syscall totals. New traversal can
read ahead before the first display; the count includes that real work.

R6 now waits for the **full 500-row** view, not the earlier partial End. In the
recorded production-pump run it reached the final End at 31 ms, including a
partial snapshot and bounded reset; an idle-pump test proves delivery rearming
without busy waiting. All numbers are test-environment evidence. Owner native
B20 and Local/S3 acceptance remain separate.

**WP8 Local first-window re-measurement (2026-10-31, test environment).** The
same `wp7_migration_comparison` command ran five times per state, outside the
sandbox with real fseventsd, on macOS 27.0.1 (26A434), arm64, debug test build.
The WP8 WIP before this fix (`0212386d`) awaited `FSEventStreamStart` in the
first paid prepare. Temporary timing in the isolated child measured that call
alone at 192–955 ms, followed by the first window about 5–7 ms later. The
coordinator's earlier run of the same command recorded 429 ms. The fix runs
Start beside the first scan (see the WP8 subsection below):

| Local 10,000 | Old first 50 rows | New first 50 rows / browse phase | New heap peak | New peak paid reservation |
| --- | --- | --- | --- | --- |
| WP8 WIP, Start before scan | 1.05–1.52 ms | 203.04–206.08 / 202.27–205.25 ms | 437,529–497,209 B | 56,254,476–56,284,176 B |
| WP8, Start beside scan | 1.07–3.35 ms | 5.71–10.32 / 4.95–8.39 ms | 437,932–557,328 B | 56,254,476–56,468,144 B |

Ranges are over the five runs; heap baselines were 52,423/52,420 B. New-path
counts after the fix ranged over 168–194 directory opens, 1–2 reads, 292–584
entries and 25–29 stat calls, with 6 volume and 0 cached type queries.
Before, they were 182–207, 1–2, 292–584, 27–31, 6 and 0; legacy was unchanged
at 51/51/51/9/2/51. The spread follows read-ahead before the first display.
The post-start re-baseline runs after this first-window interval. S3 is not
affected by this fix (new first 50 rows: 335.06–338.61 ms for 500 keys and
335.41–342.55 ms for 5,000). Logs are
`target/wp8-checks/first-window/comparison-{before,after}-*.log`. This is not
native application acceptance.

### Local

WP4 implements the macOS `driver/local` adapter. WP7 now installs it through
the opt-in application adapter above; full UI/Open parity and native acceptance
remain pending. WP8 now enables automatic calibration on that opt-in path,
with the measured/adopted D8 limits below. The Driver adds no dependency or
wire type. Capability records keep application qualification `NotQualified`
until native acceptance.

The shared Host `root_handle` module opens one component at a time, relative to
held descriptors, and refuses symlinks. Root and intermediate directory
witnesses use device, inode and birthtime; child mtime/ctime changes do not
rebind a directory. `LocalDriver::bind_directory` compares the complete chain
and cached volume facts, obtains a fresh process-global epoch from the injected
WP2 allocator when it changes, and retires retained descendants. Weak registry
entries are bounded; `LocalDirectory` owns the paid descriptor. The public Host
export is the only preparation for WP7; existing `SecureDirectory` behavior is
unchanged. Optional stronger open flags are gated at Darwin 25/macOS 26 or
newer. Darwin rejects `O_NOFOLLOW | O_NOFOLLOW_ANY`, so the latter replaces the
former on that path; older systems retain the component-at-a-time algorithm.

`getattrlistbulk` owns a fixed 32 KiB input buffer and an independent directory
FD, with checked attribute offsets and complete raw names. The move-only
`LocalContinuation` retains the same forward stream, pass, directory, query,
payment and original read-ahead observation intervals across finite Slices.
Only an explicit `finish(Partial { restart_required: false, .. })` after a
complete successful Batch can transfer it. A Capacity/Deadline stop at that
batch boundary is a pause; Cancelled/OwnerReleased/Revoked/Rebinding stops,
failed completion admission, or any interrupted unpublished batch poison the
stream and prevent transfer. `finish(Stopped(..))` always closes it. These pause
rules are the coordinator's 2026-10-30 ruling adopted by ADR-0238.
Each refill and each later publication revalidates authority and the directory
binding. Local scan policy must allow at least the existing 10,000 scanned
entries; the core must retain the existing 5,000-visible-entry reach
(`workspace_root.rs`). Neither these baseline values nor native batch demand
establish a complete-directory snapshot or a global name order.

Exact-name probes scan actual bulk-returned spelling once for a bounded batch;
case/normalization-insensitive resolution of an old spelling is never presence
evidence for that spelling. Exhaustion, errors and truncated scans do not
produce negative findings. `fpathconf(_PC_CASE_SENSITIVE)` and `fstatfs` facts
are frozen for each directory's capability epoch, including mount crossings;
the generic layer performs no Unicode normalization. Enumeration completeness
uses `ServerReported` mirror semantics, with an explicit directory-stream-end
observation. Per-entry attribute/representation failures are skipped and counted
as client-skipped/unrepresentable omissions. Pass totals survive continuations;
nonzero omissions degrade completed coverage to `KnownTruncated`, which the
shared core reports as `Partial { UnrepresentableEntries }` when only the
client omitted names (WP11b review F2: never as a server truncation, which
needs the source's own notice). They never
invalidate the parent binding or permit an exact-name negative from an incomplete
probe scan. APFS/HFS+ local volumes have recorded identity/containment support;
other filesystem types and network volumes retain Unknown server qualification
and do not advertise DevInoBirthtime or DescriptorRelativeNoFollow as supported.

The handwritten CoreServices adapter uses a serial dispatch queue, SinceNow,
WatchRoot and file events. `subscribe` returns only after Start succeeds; the
caller must await it before starting the initial scan. One subscription per
Driver is admitted. Callback storage and pending flush requests are bounded;
overflow, RootChanged/unmount and lost event IDs coalesce to an observed-subtree
invalidation. FlushAsync followed by FlushSync runs off the callback queue and
reports only a frozen receipt, never coverage or caught-up. It is not a barrier
for an earlier write: FlushCompleted (including event ID zero) may precede that
write's event. Root callback paths match component boundaries and preserve exact
relative spelling; ordinary child changes remain Changed. Latency is an explicit
Local policy parameter (50 ms, a D8 value adopted 2026-10-31). Stop, invalidate,
dispatch fence and release precede context destruction. Non-`MNT_LOCAL` volumes
declare no hint source and use budgeted calibration. Wake handling and
periodic calibration are enabled only in the new application path; recursive
discovery and persisted checkpoints remain absent.

`LocalBudget` pays Driver-owned values; the installed core separately reserves
original process/Window/Root operation and watcher envelopes in the shared
scheduler. Neither ledger is an RSS measurement. LocalBudget pays retained
bindings, streams, buffers, callback queues and blocking work; original owners survive actual
join and continuation transfer. CoreServices internal allocations/threads are
opaque and are not a proven RSS bound. Probe results now retain their original
LocalBudget payment in DriverStep::Probe. Finish reports result/stream payment
monitors to the core; after blocking join and activity-alias release the core
fills the projection decision and settles through authority. The tests separate
Driver correctness, real OS fixtures and native application acceptance; the
latter remains WP7/8.

The ignored `apfs_volume_matrix` test creates both APFS modes under this
worktree, detaches and removes its disposable images. Run both Driver and Host
matrices (including validate/open replacement) with
`cargo test -p prisena-core -p prisena-format-plugin-host --locked apfs_volume_matrix -- --ignored --nocapture --test-threads=1`.
`native_watcher_starts_before_scan_and_flush_completes` and
`native_root_changed_is_explicit` require access to fseventsd; run them with
`cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1`.
`local_measurements` reports repeatable 10,000-entry/50-row Driver first-window
timings, reserved byte/FD peaks and a 1 ms process-FD sample. The separate native
watcher test times only a Changed hint for a uniquely named file created after
startup, and asserts its exact relative path. Earlier root hints, overflow and
FlushCompleted do not count as that event. The earlier nonempty-batch latency
measurement is invalid; this corrected measurement needs a fresh native run.
The test explicitly requests a flush and records its receipt separately, so its
Changed latency is not a measurement of natural, unflushed delivery latency.


#### WP8 Local automatic calibration (2026-10-30 candidate)

`driver/local/sync.rs` installs memory-only state; the first receipt-confirmed
paid `prepare` admits one Root/subtree watcher and returns to the initial
directory stream. Admission (its scheduler payment, LocalBudget reservations and
single-watch claim) and any stop/join of a replaced watch stay in that paid
prepare. `FSEventStreamStart` is a synchronous fseventsd IPC: in the test
environment it took 192–955 ms alone and up to 2.3 s under the parallel suite,
which had delayed the first window by the same amount. It now runs beside the
first scan, in the task that owns the original payment, handoff and real
`finish`; the pump never blocks on it. That task checks the stop and the
startup deadline both before and after Start. A watch whose owner released it,
or whose deadline passed, while its startup waited is refused before Start: it
never contacts fseventsd and returns its payment at once. A stop that arrives
during Start still holds the payment until that call and the stream teardown
return. Before this fence, the payment of a watch released while its startup
waited outlived a needless Start (one measured at 5.9 s under load) and
failed the 5 s B31 release wait. The first scan's rows are published as
ordinary observation evidence, but an ordinary Local view does not become
Observed (a tracking claim) until the started stream's post-start baseline
completes. Until then it stays CatchingUp: an internal core control flag beside
the CR-3 reason withholds Observed, with no new wire field. When Start returns
true, the observed subtree is dirtied with CheckpointExpired, as for a
replacement SinceNow stream. The pump hands that Root invalidation to the core
before releasing the flag, so only a Pass begun after it can clear the views.
That one bounded follow-up finds changes made after the first scan but before
Start returned, which SinceNow never reports. Startup failure, including the
unchanged startup-deadline fence, and network volumes keep CR-3's polling
reasons and budgeted calibration; the activated Root still makes first-screen
progress.
`application.rs` drains one paid single-slot
batch per pump turn, then the core's `local_hint` routes raw component paths to
bounded current interests (including the containing listing). This creates no
recursive source discovery. The Root/mount/native owner fence rejects retired
adapters. `RootChanged` conservatively refuses the old bindings and Open;
reselecting a displayed path never substitutes for validating the original
RootHandle. Child replacement and intermediate symlink checks retain WP4/CR-2's
identity and ancestry fences.

A watcher task owns its original scheduler payment, subscription and paid
batches through actual `finish`; a full handoff can retain one queued and one
blocked batch, while the callback queue coalesces overflow to one Root marker.
Closing the receiver and stopping the independent control wakes both waits.
One subscription serves the current Root, rather than one timer per directory.
Core automatic Local reconciliation uses BackgroundCalibration rate/permit
admission. A running watch, both Started/CatchingUp and Handed/Tracking, uses
slow visible/expanded/background fallback calibration of 60/300/600 s. An
unstarted, failed or network-volume watch uses the existing 5/15/60 s polling
cadence. The adapter exposes this watch state separately from the core's
tracking/baseline claim: a dirty CatchingUp view does not turn into polling.
Watch loss shortens the next clean fallback to the polling cadence; a feed
records loss before its terminal notification, independently of join timing.
Dirty events do not discard the current Pass or delay incremental
rows until quiescence. A follow-up is bounded by the same scan/probe, capacity,
restart and scheduler limits. Flush is requested after an accepted Local End;
its receipt never advances applied coverage or frontend ACK. Rolled-back event
IDs reset the received checkpoint with an explicit native gap, rather than
keeping an obsolete high-water ID. Dirty observations remain CatchingUp/Stale;
Observed means an observation, never an FSEvents barrier or atomic snapshot.

The Local pump compares `mach_continuous_time` (includes suspend) against
`mach_absolute_time` (excludes suspend). Bracketed reads avoid mistaking ordinary
scheduling delay for sleep. A new suspended-time offset above the adopted
100 ms tolerance injects Wake over the bounded observed subtree; the next paid
calibration revalidates it. The application pump's D8 5 s sleep cap bounds detection after system wake,
even though its uptime clock stopped during suspend; no WebView or per-directory
timer is added. Actual machine
sleep/wake remains an owner smoke gate.

#### CR-3: approved Local polling disclosure (2026-10-31)

The coordinator approved CR-3 under execution-plan §5.2 and CR-1 ruling 17.
`BrowserQualificationReason` adds exactly `LocalNetworkVolumePolling` and
`LocalWatchUnavailablePolling`, carried by the existing
`BrowserNavigation.qualification.reason`. No new wire field, source authority,
dependency or ADR is introduced; Rust schemas/types/validators are regenerated
and the generated constants are checked with them.

Non-`MNT_LOCAL` volumes (including SMB/AFP/NFS) do not start FSEvents and produce
LocalNetworkVolumePolling. An unprepared child retains Unknown locality; it does not fabricate its own
network-volume finding. The installed Root's tracking notice can still apply.
Watcher startup failure or runtime loss produces LocalWatchUnavailablePolling
and keeps budgeted calibration. An unexpectedly ended subscription task also
counts as loss. Both modes retain Unknown/NotQualified in the navigation
qualification. They neither claim complete coverage nor a source-event barrier.
The reason is persistent tracking control state, separate from a consumed dirty
hint and the row's observation evidence. The common status builder includes it
in standalone Status, Complete/segmented snapshots and patches, even after
multiple calibration rounds become Observed. The recorded network-volume
reason takes precedence for a directory on that volume.

There is no automatic watcher restart. The next accepted native activation
credits one retry, consumed by the next admissible paid prepare; a cached
activation uses the existing explicit-retry gate. Passive observations, paging
and periodic calibration cannot mint this credit or bypass quota, identity,
requalification or receipt-confirmation fences. Before a replacement stream
starts, the old control is stopped, the bounded handoff is drained and its task
is joined; original payment remains until actual exit and last retained batch
release. Only successful FSEvents startup clears the unavailable reason. Every
successful SinceNow start, first or replacement, dirties the observed subtree
with CheckpointExpired for a fresh bounded baseline; removing the notice does
not assert caught-up, and the view stays CatchingUp until that baseline ends.
A network volume remains polling when rechecked at activation. A new selection
still has to pass its original RootHandle/identity admission.

The current application registers only the `en` catalog. Its `storageBrowser.*`
copy describes periodic checks and unavailable live updates in user language;
the exhaustive reason mapping shows the explanation even for an Observed view.
No protocol names, paths, event IDs or provider handles are added to UI copy.
Real SMB/AFP/NFS behavior and native application recovery remain owner smoke
in LOCAL_ACCEPTANCE; Rust synthetic locality/failure tests do not qualify those
volumes.

#### Local D8 values and test-environment measurements

All values below are **已按 owner 授权委托采纳（2026-10-31），可由测量修正 / adopted under the owner's delegated authorization (2026-10-31), revisable by measurement**
([WP-P](research/storage-browser-performance-20261031.md)).
The new source cadence is selected locally; S3/HDFS policy is unchanged.

| Limit | Value and basis |
| --- | --- |
| Local scan/probe reach | 10,000 actual inspected entries per traversal/probe; at least 5,000 visible reach, preserving workspace_root's baseline. A retained forward directory stream and read-ahead keep their original FD/byte payment across Slices. |
| Recognition batch | 32 candidates / 20 ms between-candidate admission wall, including parent preparation; **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**. `policy::local::RECOGNITION_BATCH_ROWS` / `RECOGNITION_BATCH_WALL`; in-flight synchronous I/O can exceed the wall. |
| FSEvents latency | Keep the existing 50 ms setting from WP4; the coordinator's real WIP adapter test below measured p95 58.116 ms. The earlier raw flushed-hint timing is a different measurement. |
| Dirty follow-up | min(100 ms, the foreground scheduler's max wait), coalescing completed batches under background rate/permit limits. Basis: twice the 50 ms FSEvents setting; the coordinator's WIP adapter measurement below reached p95 58.116 ms. This is a fixture result, not a general SLA. |
| Periodic fallback | Running FSEvents during CatchingUp/Tracking: visible/expanded/background 60/300/600 s; unstarted, unavailable or network-volume watchers: CR-1's 5/15/60 s. The slower watch fallback is D8, **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**. Existing permission/capacity/restart bounds remain; these are not measured safe network-volume cadences. |
| Wake tolerance | 100 ms suspended-clock offset, above paired-read noise and below a normal human sleep cycle; adopted heuristic, with actual sleep/wake acceptance pending. |
| Watcher/map reservation | `6 × hint_batch.bytes + binding_bytes + 16 KiB + directories.count × (2 × locator_bytes + 64 × depth + 1024)`; 8 FD / 2 tasks for startup, subscription, handoff and real cleanup. This funds fixed queue/copy/map headroom before allocation; it does not bound CoreServices internal allocations/threads. Existing process/Root limits and LocalBudget remain independently enforced. |

Reproduce from this worktree (all disposable data/logs are under
`target/wp8-checks/`):

```bash
cargo test -p prisena-core --locked --features storage-browser-measurements wp8_million_directory_memory -- --ignored --nocapture
cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1
```

The million-entry test creates real regular-file directory entries (hard-link
groups below the per-inode link limit), then measures each cohort in an isolated
child. Fixture creation is outside the counting allocator interval. The real
application `start()` pump includes cold Local installation, first 50-row
projection and the policy-limited 10,000-entry scan; it stores only the current
50-row test consumer projection. The allocator counts live Rust requested bytes
including its baseline, excluding direct C/CF/libc allocations, allocator
metadata, mappings and stacks. This is neither RSS nor a whole-native heap bound.

The pre-CR-3 WIP (`db167ede`) debug test-environment run on macOS 27.0.1
(26A434), arm64, produced (this is not a new CR-3 heap measurement):

| Directory entries | Rust heap peak (includes baseline) | Peak paid reservation | Entries consumed / bulk reads | FD reservations at scan ceiling |
| --- | --- | --- | --- | --- |
| 10,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |
| 100,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |
| 1,000,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |

The retained set was 10,000 rows in each cohort; the test sink held only 50.
The adopted scan/resident/batch limits constrain growth independently of N;
this test does not promise a complete million-entry listing. All three children
reported `watching=false`: FSEvents startup was unavailable here, so the numbers
cover the real Local adapter and budgeted fallback plus attempted watcher
startup, not a successfully running CoreServices stream. The separate fake
handoff test verifies that queued batches retain process FD payment after a
watch task exits; successful real stream/platform evidence is recorded separately below.
Paid reservation is a policy envelope, distinct from observed heap and actual
OS descriptor counts. Logs are `target/wp8-checks/million-memory*.log`.

The ignored application latency test uses 30 uniquely named writes after the
receipt-confirmed view is tracked: its first rows can precede watcher startup,
so it waits for Observed after the post-start re-baseline. It times
write syscall through the sink's core event **before Channel delivery**, without
a per-write test flush (the normal adapter End flush remains enabled).
Channel/WebView rendering is excluded.

On **2026-10-31 the coordinator supplied these outside-sandbox WIP test results**:

| Command | Test-environment result |
| --- | --- |
| `cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1` | The three WIP tests passed: `native_wp8_fsevents_adapter_latency`, `native_wp8_root_changed_refuses_replacement`, `native_wp8_spelling_refresh`. Real FSEvents → application core event, n=30; **p95 58.116 ms**, min 48.437 ms, max 254.775 ms. This is write-to-event, includes the syscall, and uses no per-write flush. |
| `cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1` | Both Driver tests passed: `native_root_changed_is_explicit` and `native_watcher_starts_before_scan_and_flush_completes`; flush_ms=0.230. Flush completion is not coverage or a barrier. |

These are **test-environment performance and platform/library evidence, not
native application acceptance**. They replace the earlier sandbox-only absence
of p95 data. This worktree's sandbox startup failures remain historical logs;
they are not substituted for the coordinator's real-stream result. The record
applies to the supplied WIP tests, not a claim that the new CR-3 activation
recovery test or full UI latency was measured. The additional ignored
`native_wp8_activation_retries_tracking_and_clears_polling_reason` exercises
recovery with a synthetic initial failure and a real replacement stream; its
first outside-sandbox run is recorded below.

After the first-window fix, **this worktree's outside-sandbox run on 2026-10-31**
(macOS 27.0.1 (26A434), arm64, debug test build) produced:

| Command | Test-environment result |
| --- | --- |
| `cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1` | All five passed, including `native_wp8_activation_retries_tracking_and_clears_polling_reason` and the new `native_wp8_held_watcher_start_rebaselines_after_stream_start`. That test held FSEventStreamStart. The first window arrived in 6.553 ms while held, and the view stayed CatchingUp. Exactly one bounded CheckpointExpired follow-up found a file written before Start returned. Real FSEvents → core event, n=30: **p95 73.140 ms**, min 47.708 ms, max 257.137 ms (an earlier run that day: p95 63.686 ms). |
| `cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1` | Both unchanged Driver tests passed; flush_ms=0.278. That capability test still subscribes before enumerating, so its first_window_ms=585.040 includes FSEventStreamStart. |
| `cargo test -p prisena-core --locked --lib`, three consecutive runs | 847 passed, 0 failed, 25 ignored each time. Under that parallel load, the WP7 regressions `review_registry_read_failure_keeps_rows_and_publishes_recovery` and `review_unconfirmed_receipts_do_not_starve_another_window` got first rows in 5.6–8.3 ms; this was measured with temporary, uncommitted timing. Before the fix, FSEventStreamStart took 225–2,344 ms in that suite (median about 1.3 s), and one run in four failed the 2 s window. |

Native sleep/wake, network volumes and the owner workflow remain in
[Local Acceptance](LOCAL_ACCEPTANCE.md#storage-browser-wp8-local-auto-calibration--owner-smoke-pending).

### S3

The native Root binding retains the original mounted AccessLease directly;
WP-L removes the old listing client/runtime and entry cache. The native-only
[`driver/s3`](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/crates/prisena-core/src/workspace_browser/driver/s3/mod.rs)
NamespaceDriver owns listing and WP9 window calibration. Explicit gestures
still use the original mounted-root lease, while background calibration keeps
its separate fresh-acquisition policy. Independent Session/Run source authority
is unchanged. The shared SigV4 query canonicalizer retains raw percent-decoded
bytes instead of substituting UTF-8 replacement characters.

`S3Driver` accepts decided protocol/locator/page limits, the original directory
and Binding, a monotonic clock, and an original-account reservation callback.
The shared v1 policy is runnable and adopted under the owner's delegated authorization (2026-10-31), revisable by measurement. Preparation reserves the entire Slice,
including sparse batches' unused Vec capacity, both copies of range evidence,
parser working space and correlation copies. A checkpoint separately reserves
its actual token capacity, last key and scope before copying them; the Slice
also admits the bounded overlap of old/new checkpoints. An idle continuation
therefore retains its small original-account reservation, not the entire Slice.
Transferred batches retain their preparation reservation. When only observation
data/checkpoints remain, settlement reports `TransferredToObservation`; after
their actual final Drop it can report zero live ownership. `Released` requires
no remaining payload owner. Neither state claims pending I/O is draining.
The authority's own unfinished owner is preserved alongside these data owners.
Every attempt, including retries, obtains an `OperationAuthority` ticket and
passes the original AccessLease gate. Every outcome consumes its ticket, and
publication additionally checks WP3's `admit_completion`. Stop drains the issued
attempt and prevents another dispatch. Explicit revocation rejects late results;
natural credential expiry blocks subsequent attempts without recalling an
already dispatched result. The finite operation deadline still applies.
Retries use bounded equal jitter within the existing attempt policy; every
retry still rechecks stop, lease, budget and the original deadline.

`access::AccessLeaseSource` supports both acquisition modes. Native browsing
uses MountedRootGeneration for explicit work and FreshPerOperation only for
background calibration (D2), resolving from the original SessionAccessIntent,
never mutable current Connection settings.
The Host resolver must call `begin_reacquire_session` under its short registry
lock and await resolution outside that lock. Fresh Generations reuse the Root's
HTTP/TLS connection pool while installing new signing material and gates;
original Binding/target and transport facts must still match.
MountedRootGeneration retains the valid mount's AccessLease for gestures. The Driver exposes
`lease_acquisition()` for the existing `BrowserFreshness.lease_acquisition`
Status field. Native WP9 retains MountedRootGeneration for explicit browsing and selects
FreshPerOperation for background calibration; Status names the selected finite
operation mode. A vault lock blocks
fresh acquisition; it does not revoke already issued material. Offline tests
exercise the real AccessLease adapter with an in-memory credential store,
including access edit separately from explicit revocation. The opt-in behavior
change is also recorded in the S3 and Credential Vault guides; it does not
change independent Session/Run authority.

ListObjectsV2 always requests `encoding-type=url` and delimiter `/`. The
incremental parser uses the already selected `quick-xml` **0.39.4**, with a
bounded lexical-unit buffer and structural stack; body, element, aggregate text,
depth, collection, raw-name, metadata and token growth are checked before
application allocation. There is no response-body collect. URL decoding follows
the AWS SDK's form semantics: `+` becomes space and `%2B` becomes literal `+`,
while percent escapes retain exact bytes, including controls and non-UTF-8.
`CommonPrefixes` names retain their trailing `/`, including the raw name `/`
for an empty path segment, so batches, StartAfter and the frozen unsigned-byte
comparator agree. Size, LastModified and ETag remain optional source metadata;
ETag supplies no object identity. Invalid key encoding or names beyond the
accepted bound increment unrepresentable counts and degrade completeness.
Malformed XML, including invalid XML characters in a key, rejects the entire
200 response as `Protocol`, without publishing an empty directory.
NativeBatch reports published deltas and End reports the whole Pass total.
BrowserFailure and SettlementFacts carry cumulative omissions, including the
rejected final attempt on failure. Successful End remains authoritative, so a
retried rejected page cannot inflate published coverage. The old private
`diagnostics()` handoff is removed. Actual work still charges every attempt.
DTDs, extension entities, non-UTF-8 XML
documents and timestamps outside the frozen time representation are refused.

**WP7 parity limit:** this Driver requires an explicit `EncodingType=url`
response, including from compatible endpoints. The current Root path does not
request URL encoding. A compatible endpoint that omits the echo will therefore
fail with `Protocol` after migration. Treating that response as unencoded is
unsafe: `a+b` could mean a literal plus or an encoded space, and lowering
completeness would not prevent selecting the wrong object. Such endpoints need
an explicitly qualified decoding profile before admission; there is no implicit
fallback or qualified empty-directory result.

AWS general buckets use unsigned raw-byte ordering, bounded StartAfter windows,
and move-only native tokens bound to owner, directory, Binding, query, Pass and
policy/capability epochs. A changed scope or rejected/repeated token rebuilds the
Pass; no token becomes a UI cursor or snapshot guarantee. `IsTruncated=false`
is legal end evidence for the declared AWS general-bucket profile. An ordered
window whose upper boundary has been reached uses `BoundedResponseEnd` for that
range only. Omissions degrade either basis to `KnownTruncated`. Unqualified
compatible endpoints keep ordering and consistency Unknown and can report at
most `ServerReported`. AWS directory buckets have client `Unsupported` and
configuration `NotQualified`, distinguishing their v1 exclusion from ordinary
AWS buckets whose client/configuration are `Supported` while application
acceptance remains `NotQualified`. AWS directory buckets are refused
before credential acquisition or HTTP: their unordered listings, lack of
StartAfter and multipart-upload CommonPrefixes are not admitted as this profile.
A `--x-s3` bucket is refused as a directory bucket on AWS regional endpoints
and on custom endpoints whose host is still under `amazonaws.com`; on other
custom endpoints a similarly named bucket remains compatible/Unknown. S3 transport
facts are mapped into browser capability types inside the Driver, keeping the
discovery module independent of the browser contract.
Exact-name probes and application qualification remain separate; the Driver
does not add a body-read path.

The fake HTTP prototype separates actual attempts, native batches and UI window
consumption (B16; complete design §11). These are deterministic test observations,
**not** D8 policy values, latency targets, allocator peaks or native acceptance:

| Fixture / demand | Logical requests / actual attempts | Native batches / 50-row UI windows | Sampled parser retained capacity |
| --- | --- | --- | --- |
| 500 entries, native demand 500, one scripted 503 then success | 1 / 2 | 1 / 10; first window causes both attempts, the remaining nine reuse the batch | 90,878 bytes |
| 50 entries, native demand 25, two successful responses | 2 / 2 | 2 / 1 | 16,782 bytes |

Reproduce with `cargo test -p prisena-core --locked workspace_browser::driver::s3::tests::d8_ -- --nocapture`.
The injected transport delivers 17-byte chunks; the first fixture delivers
75,149 response-body bytes. Capacity sampling counts the parser's owned buffers,
stack, entry Vec, raw names and ETags at lexical-unit boundaries. It excludes
short-lived allocation overlap, allocator overhead and HTTP/TLS buffers; it is
not a measured allocation/RSS peak. Source-byte accounting counts delivered body
chunks, including late chunks, rather than socket/TLS/header read volume.
CR-1 applies the Slice connection budget to TCP plus TLS establishment through
reqwest's connector timeout. The browsing client explicitly receives and records
that timeout at construction; WP7 supplies the Slice `connect` policy, and
prepare refuses a client configured with a larger timeout. Each attempt keeps
its total timeout at min(ticket remaining time, `REQUEST_TIMEOUT`), so an
established connection may wait longer than `connect` for a LIST response.
Connector timeouts are EndpointUnavailable; only the Slice wall is
OperationExpired. The handshake-input ceiling and network-layer reservation are
a qualified v1 exception for S3
([ADR-0238](decisions/0238-revise-storage-browser-contract-v2.md#s3-transport-bytes-qualified-v1-exception)):
the reqwest seam does not expose socket/TLS/header bytes, which stay bounded
only by time and finite library limits, and S3 cleanup is a local close with
zero metered calls or bytes. No hard network-byte bound or application
qualification is claimed.
Local fake HTTP servers additionally exercise NativeHttp chunk delivery,
Content-Length refusal, header/body timeout mapping and keep-alive across fresh
Generations with changed signing material. A test combining real AccessLeaseSource,
S3Driver and injected HTTP proves revocation after dispatch refuses a late page.
Request, scope, omission, stop/revoke/expiry and resource tests provide Driver
design/protocol evidence for B16/B24. Live endpoint and native application
acceptance belong to WP7/WP9 and remain unclaimed.

#### Window calibration and endpoint recovery (WP9)

On the opt-in path, an activated S3 observation uses the process budget scheduler
for visible, expanded and background calibration. A retained foreground gesture
is scheduled as VisibleDirectory for automatic calibration. There is no timer
per directory and no whole-directory restart on every refresh. For AWS general
buckets the core derives a native `(after, through]` range from the current
window and its predecessor, then uses StartAfter. Raw object/prefix names share
that source ordering while their resident identities remain distinct. New
positives are inserted in the declared S3 source order. Already ordered
projections do not sort again at every publish.

Each calibration admits one logical LIST, at most three actual attempts and
one native page of at most 500 entries, independently of the 50-row default UI
window. A second bounded handoff can deliver End without another request. If
insertions or omissions prevent completing the range in that budget, only
returned observations apply: no completed-range claim or inferred whole-directory
absence follows. `lastCalibration` names only a completed scope and its actual
wall-clock display interval; scheduling/authority still use monotonic time.
This is neither a snapshot nor caught-up evidence. Compatible endpoints retain
Unknown ordering/consistency: they can refresh a bounded prefix, but cannot
automatically re-list an arbitrary later window or claim a completed key range.
An encoding echo is still required; no decoding fallback is added.

The user's forward EnumerationPass and continuation are parked during a window
calibration and restored afterwards. Published coverage continues to describe
that parked forward traversal; temporary calibration counts never replace it.
Revoke/stop/capability change restore the parked reconcile without its token,
and late calibration outcomes cannot overwrite forward coverage. If a forward
Pass has no checkpoint and requires restart (or never started), due S3 work
queues a budgeted forward restart/requalification instead of another window
refresh. Temporary endpoint failures therefore recover forward navigation
without a manual refresh. The new baseline/boundaries are prepaid
while the old baseline remains live. S3's idle token owns memory, not an I/O
permit: only after actual runner join and successful authority retirement does
the core narrow its transferred reservation to the reported memory-only owner.
The token's original payment survives until actual Drop. A later forward Slice
reserves its full envelope again under the original Pass. The Root separately
reserves one idle HTTP pool FD/socket before client construction and retains
that reservation with the source owner; the browser client caps idle connections
at one. Removing checkpoint I/O credit does not remove the pool's payment. Local/other stream
continuations retain their existing reservation rules. This avoids all Root
slots being occupied indefinitely by idle S3 checkpoints.

`EndpointHealth` shares only paid, credential-free failure state for one native
Connection Revision across its mounts/Windows. Its pure metadata has a
process-level reservation until the last Driver drops, independent of the
first Root's retirement. It never shares transport or
credentials. Three consecutive endpoint/throttle failures open the circuit;
after the bounded delay one finite probe is admitted. Other Connections can
continue, and successful HTTP/parser/completion admission clears the circuit.
429/503 respect valid Retry-After delay seconds or HTTP dates up to the backoff
cap, combined with existing equal jitter. If the wait cannot fit the frozen
Slice, the operation ends and the endpoint not-before fence remains. An
oversized fixed/chunked 429/503 body is bounded/dropped without erasing its
throttle classification or Retry-After. A refusal at the second dispatch gate
consumes its unused ticket with zero network cost; it does not increment
EndpointHealth, retry or double backoff. Stop can
interrupt a retry timer, without dropping an unfinished HTTP/acquisition future.
Every attempted request and delivered body chunk, including refused/late work,
remains chargeable; the S3 transport-byte exception above is unchanged.

D2 covers background calibration only: it uses fresh original-Binding
acquisition with no native prompt. Expansion, explicit paging/refresh and Open
retain WP7's valid mounted Generation/existing source path until it is invalid;
a new Root/rebind acquisition is separately admitted as foreground work. Vault lock pauses later acquisition as CredentialUnavailable, while
issued operations retain the original S3 completion rule. A native vault-change
hint rereads vault state and wakes credential-paused S3 interests after unlock,
subject to the original shared quota. Without a hint, bounded retry remains
possible. PermissionDenied uses the independent 300-second recheck; temporary
endpoint/throttle errors use bounded backoff. Unauthorized does not automatically
retry: without a credential change/explicit action the browser cannot discover
that authentication has recovered. Edit/rebind and revoke remain independent
fences; neither vault lock nor natural expiry retroactively revokes a dispatch.

#### S3 D8 values and test-environment measurement

All following operational values are **adopted under the owner's delegated authorization (2026-10-31), revisable by measurement**
(“已按 owner 授权委托采纳（2026-10-31），可由测量修正”). The effective S3 conversion lives in `driver/s3/refresh.rs`,
not shared BrowserPolicy fields. One LIST / three attempts / 500 native entries
uses the existing WP5 page/attempt baseline; two handoffs permit Batch + End.
The visible/expanded/background cadence floors are 30/60/120 seconds, derived
from the existing four acquisitions per Binding per 60 seconds. Cadence alone
does not reserve credit: the scheduler enforces background use at most
`credential_acquisitions_per_binding - 1` (three with the adopted value), reserving
one for foreground acquisition/rebinding. A healthy mounted gesture needs no
new acquisition. Failed preparation with zero actual authentications refunds
only its original minute/rate interval. Quota waiters wake on available credit
and retain their queue age, so a repeated early window cannot starve later
leases/classes. The quota remains shared across interests, Roots and Windows;
these intervals are not per-window freshness guarantees. The circuit
threshold reuses the three-attempt baseline; equal-jitter probe backoff starts
at 2.5–5 seconds (the common 5-second calibration baseline) and grows to the
existing 60-second cap. Retry-After shares that cap. Health records use the
existing 256-directory capacity; Retry-After parsing accepts at most 128 header
bytes (the existing reference-size envelope), independently of unmetered HTTP
header transport. One idle pool connection with one Root FD/socket reservation
uses WP5's single-connection keep-alive baseline; active operations retain their
separate envelopes.
No new dependency, handshake allowance or HDFS value changes.

The following **test-environment measurements** (2026-10-31), on macOS arm64
with the Rust debug profile and a loopback fake S3 service, use the real core,
NativeHttp and parser with a synthetic AWS-general declaration. Setup retains
one forward checkpoint per 50-row window; native pages are 500 entries. Each
quota turn advances the injected clock by 120 seconds. After the first turn,
ten UI advances cross the cached page boundary and require one explicit LIST,
without a fresh acquisition. No throttle is scripted. A fair sweep means each
interested lease completed at least one calibration; early windows may be
revisited while later ones get their first turn.

| Keys | Windows | First-turn background LISTs | Fair-sweep background LISTs | Quota turns | Explicit Next LISTs |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 1 / 2 / 4 / 6 / 8 | 1 / 2 / 3 / 3 / 3 | 1 / 2 / 6 / 6 / 9 | 1 / 1 / 2 / 2 / 3 | 1 each |
| 50,000 | 1 / 2 / 4 / 6 / 8 | 1 / 2 / 3 / 3 / 3 | 1 / 2 / 6 / 6 / 9 | 1 / 1 / 2 / 2 / 3 | 1 each |

Measured whole-scenario durations (including cached paging and the explicit
LIST) were 125.791/136.746/204.884/214.020/272.775 ms for 1,000 keys and
125.634/139.802/206.221/211.591/273.213 ms for 50,000. The shared quota clamps a
single turn to three background acquisitions; the complete sweep scales with
windows and remains independent of directory size in this fixture. These are
injected-quota-turn measurements, not a wall-clock polling or latency SLA.

Reproduce with `cargo test -p prisena-core --locked wp9_measure_window_refresh -- --ignored --nocapture`.
These are request-scaling measurements, not allocator/RSS peaks, real-provider
qualification or native application acceptance. Loopback tests separately cover
B11/B15/B16/B24, four idle checkpoints, permission/authentication recovery,
chunked oversized input, Retry-After and revocation during a retry wait. Owner
native steps remain pending in [Local acceptance](LOCAL_ACCEPTANCE.md#storage-browser-wp9--s3-owner-smoke-pending).

WP9 also repairs a WP7 application issue: a valid AWS-general End previously
became Protocol when application qualification was NotQualified. The core now
validates the original profile/scope/end first, then reports ServerReported
membership until application acceptance; it does not promote Qualified.

The shared pre-launch reservation-deadline branch affects every source: it
returns any unstarted continuation rather than poisoning its Pass, reports
OperationExpired and calls schedule_next. Budgeted sources retry a new Slice
after the recovery delay; the expired Slice is never renewed. ManualOnly
sources keep the checkpoint but still require a new explicit gesture. These
non-S3 behaviors have separate Local-declaration core tests. An unstarted work
owner remains retained through asynchronous preparation and is consumed only
by begin; preparation refusal cannot silently drop it.

### HDFS

This section records earlier controlled-cluster implementation checkpoints.
Current HDFS discovery uses Storage Access.
[HDFS Connections](HDFS_CONNECTIONS.md#check-and-browse-hdfs)

WP-H1 supplies the native `NamespaceDriver`; HD-5 adds its production
`NativeRuntime`/`NativeNameNode`. HD-6 connects them through
`workspace_browser/application/hdfs_source.rs`, an HDFS `BrowserRootSource`,
and the opt-in native Mounted Root Check/Open Root commands. The Root holds
configuration and accounting only; native browsing qualification remains open.
Host names still return `DnsNotImplemented` before vault IO (HD-9); only the
configured numeric KDC/NN endpoints can be used. No Host DN or file-source
storage dependency is added (ADR-0245 decision 17).

The Tauri registry uses an async mutex. HD-6 therefore retains only a read-only
original-Binding budget view synchronously; the paid `HdfsDiscoveryBegin`
future awaits that mutex within the original deadline. Its `begin_native`
checks the current Connection Revision, Binding, typed Mount scope and native
Window/Root epoch before any vault read. Lock contention is a bounded wait,
not a fabricated authority failure. The scheduler queries the Host budget and
debits only ordinary request rate, with `authentication=false`.

ADR-0250 gives only the NN constructor a fixed 1 MiB application receive
plaintext profile, advertised as 1,048,648 protected-token bytes. Application
frames and decoded/scratch owners retain 2 MiB and 3 MiB original Kerberos/Job
payments; all total budgets, handshake/send caps, DN's default profile and
cryptographic checks stay unchanged. Frame-bound refusals retain the protocol
input limit reason. The NN source guide owns exact geometry and source gates;
Host/Reader quote recomputation and contract BUILD_ID include the changed source.


Open Root and Root Check capture their original paid Mount scope in the same
registry critical section as the initial configuration snapshot, before native
vault unlock. The unlock future retains that opaque capture; completion checks
the same owner, and the Core checker receives it explicitly. It never mints a
new scope after the wait. A path edit, including A→B→A during unlock, therefore
refuses before HDFS keytab acquisition or KDC/NN activity. Open Root transfers
the original capture into its seed and binds the actual Root ID later.

Native Mount scope owners distinguish A→B→A from an unchanged path. The existing
1024-Mount ceiling bounds a process-paid fixed slot table; each owner, key and
typed path is paid by its original Root account. Mutations synchronously
invalidate affected owners and wake in-flight control; indeterminate commits
invalidate conservatively, while confirmed precommit failures and successful
presentation-only edits preserve the scope. The last external alias removes
its slot before releasing its original payment. No weak allocation or unbounded
history remains.

An accepted native Open Root carries a typed, paid activation seed through
`PreparedWorkspaceRoot`; presentation text is never its authority. The seed is
bound to the actual Root ID/generation. An accepted native Gesture or the first
matching Open Root observation issues a private activation continuation tied to
Window, Root generation, Mount epoch, Connection Revision/Binding and the exact
scope owner. Document replacement retires its old leases and work, then may use
that same original continuation once in the new document. It preserves the
Root account and Mount epoch but acquires fresh credentials and a fresh native
operation nonce. Saved configuration and mere Engine existence cannot issue a
continuation. Edit/rebind/revoke/removal clears it; scope equality alone cannot
restore a fenced owner.

`HdfsMountedRootCheckResponse` contains only request/Mount/Revision echoes,
literal path, observation/elapsed/retry times and a typed result. Success means
one location-free `getFileInfo` plus the first `getListing` batch, at most 4096
statuses, with `ServerReported` basis and the reported remaining count. A native
observer keeps distinct `NotDirectory`, `NotFound`, `UnresolvedPath`/direct
symlink and permission failures before generic Browser projection. The check
uses the ordinary Driver launch/settlement path, stops after its first batch,
drains and revalidates current scope before publication. Its DTO/string payment
survives Tauri serialization. It grants no directory traversal or file authority.
The sidebar separately fences historical proof on actual Connection registry
change events. Each result records the registry revision seen before its Check;
newer mutation events retire it even if refreshes coalesce past A→B→A. Delayed
older events preserve newer Checks, and appearance-only settings refreshes do
not invalidate them. This presentation barrier grants no native authority.

HDFS uses one Driver per Root. The Root fixes owner, mount and Binding; each
operation routes through its core-issued DirectoryBinding locator within that
Root, with its own frozen directory, capability/policy epoch and StopHandle.
Directory scheduling state is separately bounded and paid in the original
Root account through its last operation alias, independently of the first
visiting Slice. Its shared owner destroys Arc/mutex backing before payment
retires. Opening a directory checks its expected fileId: a changed or missing
required identity reports IdentityChanged/IdentityUnverifiable and refuses
listing. The Driver reserves an aggregate child-account channel before starting
the Slice, then charges fresh credential preparation and all subsequent work to
the original deadline. Its policy clamps to the existing 15 s, 64 batches,
192 physical attempts and 64 MiB stream-byte ceilings; connect uses 5 s from
actual connect dispatch. Every NN dispatch/completion uses the registered
authority ticket and the earlier operation/Generation deadline. Late output
is refused without refunding work. Retirement retains unresolved owners and
delivered projections' payments; it makes no remote cancellation claim.

`LeafListing` uses `prisena-hdfs-nn::ListingBatch::into_pages`, its 500-entry
public pages and consuming `ServerCursor`; the Driver neither decodes NN
protobuf nor reconstructs markers. A retained batch can supply smaller demands
without another request. Java signed-byte order applies within and across
batches. SourceTraits declares `RestartOnly`/`ForwardOnly`, `ServerReported`
evidence and `NotQualified` interval re-listing. This is the current HDFS
contract; the complete design's §§6.1/8.1 cross-operation assumptions await
HDFS owner revision. No cursor escapes a Slice. Only exhausted traversal
request/batch, entry or source-byte ceilings, or a wall deadline with actually
observed server remaining entries, limit ordinary restarts. Generation expiry,
UI backpressure, funding and projection-capacity failures do not establish an
unreachable directory: explicit retry can acquire fresh same-Revision
authorization. Limited-scope requalification can start over, and any legally
completed traversal clears the limit, including an already-admitted ordinary
operation. After delivering the retained public pages, a continuation whose
next batch (the smaller of the reported remainder and the last batch, since
the NameNode returns min(remaining, dfs.ls.limit)) would pass the Slice's
visible-entry ceiling is refused with `Entries`, retaining that coverage limit.
This avoids prefix rescans when the 5000-entry ceiling is not divisible by the
server's batch size while still listing 5000 entries at the default 1000-entry
batch; exactly 5000 remains completable. If the directory grows between
batches, the leaf's typed `VisibleEntries` limit identifies that ceiling;
inspected statuses stay charged even when the batch cannot be retained.
Remaining counts remain ServerReported evidence, not qualified absence or
snapshot evidence.
No single-name/marker probe, disk index or persisted discovery reference is
implemented.

The locations prohibition is structural: `NameNode` exposes only open/list/
retire, and the leaf fixes `getListing(needLocation=false)` and uses
location-free `getFileInfo` for its initial kind check (ADR-0245 D-H3).
HD-5 calls those exact leaf methods; a mock's constant flag does not prove
actual RPC behavior. The ignored HD-8 mixed-directory test is the coordinator's
protocol-library check; it is not application acceptance. Its `NotDirectory` result means replacement; null/missing means
absence. All special directory observations have `Unknown` completeness basis
and never establish an empty directory. `InvalidScope`/`InvalidBinding` refuse
the operation's scope, without marking the whole Binding revoked.

HD-4 separates the leaf's fixed failure reasons (ADR-0245 D-H4, B-HD8/B26).
A validated singleton empty-name file status from getListing, with no remaining
entries, is `NotDirectory`, just like the direct getFileInfo file result, and
yields `ReplacedByNonDirectory`. Contradictory file listings remain `Protocol`.
RPC UnresolvedPath/UnresolvedLink share `UnresolvedPath`; direct unsupported
kinds retain `UnsupportedEntry(kind)` and yield `RefusedPath`. Invalid child
names (empty non-file, slash/control/dot/dotdot) are `InvalidChildName` and map
to `Protocol`. Missing status stays `NotFound`. Listed unsupported kinds,
including reserved children, remain typed entries. Direct reserved paths are
refused before RPC by HdfsAbsolutePath; a nonempty direct status name remains
`Protocol`.

`Limit(reason)` preserves inspected/visible-entry counts (`Entries`), batches
and connection calls (`Requests`), connection stream/logical allowances
(`Bytes`), and retained quotes or connection resources (`ResourceCapacity`).
`Funding` also maps to `ResourceCapacity`. Per-response status counts,
frames/protobuf/private-record bounds and child name/path length or depth
bounds map to `ProtocolInput`; the frozen Browser contract has no separate
length/depth axis. These do not establish a traversal coverage limit. The
Driver never reclassifies a typed leaf reason from unrelated counters;
`NnError::Traversal` still carries independently verified caller limits.
All errors contain fixed categories without peer text, paths or identities;
the existing ceilings are unchanged.

Child entries retain nonzero fileId; the core copies it into
DirectoryBinding.expected_identity and owns every child epoch. The Driver's
pure identity finding never mutates an epoch. Replacement by a
file returns `ReplacedByNonDirectory`; unsupported/unknown targets return
`RefusedPath`. WP2/WP-H2 must retire that binding and its descendants/cursors
under the sole committer, not retain a directory identity for the replacement.
A zero/missing fileId on a directory supplies no identity-change proof.

HD-5 constructs one `begin_root` account per native Runtime/Root generation and
one `begin_discovery_operation` per Slice, after reserving an NN channel.
The aggregate's shared reservation adapter covers ordinary `begin_nn` callers
as well: background holds at most one channel across Windows, cannot take the
last free channel, and queued Activation/preparation/Reader work has priority
over foreground browsing, which has priority over background. Check takes its
Binding preparation hold before queuing at Priority, in the same order as
browsing; neither performs vault/KDC work before its channel reservation.
Reader escrow channels participate in the same
effective occupied count; they cannot hide behind a second four-channel cap.
An immediately available channel needs no queued-operation slot. The bounded
pre-Slice wait is cancelable and has the request's separate reservation deadline;
it does not consume or renew the later Slice wall clock. Root controls, request
copies, projections, the actor future/selected boxed Tokio Cell and the fixed
mailbox have original payments. Projected data can retain its original account
after NN retirement without retaining the channel. The NativeAccount monitor
reports only external projections; AccountHold reports only an untransferred
reservation. Their own control/payment bytes never keep a Scheduler owner alive.
Projection Drop decreases the monitor, so observation and quarantine owners can
reach zero and be collected without manually dropping the account.

The production Runtime queries only HD-1's `hdfs_kdc_budget` snapshots. The
private shared Check/discovery acquisition path alone debits and records the
Binding budget, after the native vault hold and NN-only AS/TGS preparation.
`AuthPaused` refuses browsing before a vault read. A bounded native preparation
hold closes the gap before private debit: it synchronizes acquisition but
spends no window attempt and contains no credential. Before a recorded success,
later Slices and accepted Checks wait before vault IO and channel reservation.
Full preparation slots use the same bounded wait. Read-only notifications wake
waiters when a hold becomes an acquisition and on settlement or cancellation;
success and AuthPaused are observed without an extra KDC request. Canceled
Checks release their preparation hold before awaiting a late vault producer,
while the producer's actual payment remains live;
`retry_at` remains the fallback for an unknown dispatched KDC outcome. Each
wait uses its own reservation deadline and reports Deadline when it expires,
while exhausted acquisition windows remain Authorization. Registry authority
and the private debit recheck every actual acquisition. One frozen Tick/Instant
start supplies the account, Driver Slice and NN attempt deadlines. `max_calls`, NN stream and
physical assignments are clamped to the original Slice's remaining allowance;
actual KDC/NN callbacks provide socket-byte costs, including errors and late work.

A genuine foreground explicit HDFS Refresh may reconsider its retained
Unauthorized issue only with the attached original Host budget matching the
lease's Connection/Revision/Binding. The queued operation rereads that budget,
and NativeRuntime still reserves/acquires under the original native gates:
AuthPaused refuses before vault/KDC work until a successful same-Binding Check.
Check alone does not restart the paused view; its first explicit Refresh retains
the original lease and activation. Vault unlock, unrelated Binding success and
a synthetic Driver without that native budget cannot recover Host AuthPaused.
Cached Revoked/TrustChanged issues receive no exception. HDFS remains manual;
this repair adds no automatic calibration or retry policy. The
[manual recovery regression record](research/hdfs-manual-first-refresh-fix-20261105.md)
separates test evidence from the new artifact's pending native smoke.

Each actor owns configuration, Control and Funding and constructs its borrowed
`NnClient` internally. Its one-slot typed command/reply exchange moves original
Directory/ServerCursor/LeafListing owners, never raw markers. A fresh native
scope nonce on every acquisition prevents cross-Slice cursor reuse, while the
Root generation stays frozen. Stop wakes the same acquisition/NN Control.
Local close sends no protocol traffic. A typed directory refusal closes NN
transport immediately but keeps projection admission until finish, so the
Driver can still pay its terminal directory observation. Retirement joins within its cleanup
allowance or returns the actual unfinished owner/payment to quarantine. The
single-use reservation releases on confirmed local client close, independently
of join/reap. An actor stopped before NN construction releases its unused
reservation before draining a late vault producer, including at its operation
deadline. Unjoined work reports actual NN socket/FD claims and stays paid. A fixed
32-slot process table (the existing queue ceiling) also retains the sole join
handle if a caller drops its future or idle Grant; it is reaped by later Runtime
queries/reservations or a retained owner's liveness check. No cleanup task is
detached and timeout never reports release. HD-6 keeps the closed
`HdfsHostRuntime` continuously driven through
`shutdown_discovery_until(deadline)` before runtime teardown; successive bounded
cleanup waits retain supervision and original payments until actual join. Tokio scheduler/timer/I/O-driver backing,
allocator overhead and last runtime-waker residence remain the ADR-0245 D-H2
residual, not an RSS, secret-erasure or native-allocation bound. The process
Check task and fixed tables remain process-paid; per-Slice actor payments retire
at confirmed join and actual owned-handle destruction.

HD-5 selects CR-4's `HdfsGrant::reject` policy for every Ready grant. Explicit
rejection, arithmetic refusal and begin refusal close the native NN locally
and return its actual Closing owner plus original reservations to the Core.
The one handoff Box is prepaid before acquisition with the original account's
control payment, never a projection payment. It remains visible in Scheduler
quarantine until actual join; its own control storage cannot keep its report
nonzero. Synchronous close returns no retained work. Successful begin releases
the unused rejection quote after its own admission/payment succeeds. This also
covers stop/expiry discovered immediately after acquisition. Raw Drop remains
only the native stop/table fallback and publishes no Scheduler settlement;
ordinary Core paths must explicitly reject or drive begin/finish.

HDFS remains `ExplicitAndManualOnly`; HD-5 refuses automatic browsing. HD-7 owns
the provisional `driver/hdfs/policy.rs` automatic interval correction and native
calibration. The old constant-space automatic count/cadence and jittered
backoff remain synthetic WP-H1 policy, not the production acquisition budget.
Native NN TrustChanged/WrongCredential/Revoked and reachability failures stop
that Slice with their exact category; they do not mutate the KDC Binding pause
or the old synthetic backoff. D-H5's authentication pause is driven only by the
private KDC outcome, and D3 admits no automatic retry. Native operation paths
therefore skip synthetic failed/succeeded state and entropy sampling. NN
permission refusal still retains its separate directory pause.
CR-1 still requires **explicit = ForegroundDirect** to come only from an
authorized native gesture; a renderer interest is no authority. NN permission
refusal retains the existing per-directory pause and explicit retry behavior.
A successful complete traversal clears that permission pause only if no newer
refusal occurred since its source request. In the synthetic policy only, Binding
recovery freezes its failure epoch; a native NN success never clears the Host's
KDC failure state. No automatic timer is enabled; native acceptance and HD-7 calibration remain
separate.

The mock tests cover B25/B26/B27/B28/B30, including charged retained remainders,
foreground contention, expiry/no new dispatch and no successful End on late
results. They provide design-correctness evidence and the inputs for a Partial
projection. The optional leaf-source fixture is ignored in ordinary test runs.
Its explicit invocation uses Cargo's public `compiler-artifact` JSON plus
`metadata` resolve graph to locate the selected dependency artifacts; it neither
reads `.fingerprint` nor guesses hashed filenames. It compiles unchanged leaf
sources and the same `leaf_pages.rs` adapter in disposable checkout-local output,
then constructs synthetic responses through the real preflight/materializer.
It exercises 4096-entry paging, one-use cursors, payment retirement and
locations-field refusal. The leaf now provides optional `test-support`
constructors for paid directories and first/continued batches from bounded
synthetic responses. They reuse the real parser, materializer, claims and
opaque one-use cursors, with no socket or credential. Leaf unit tests cover
their paging, original traversal counts/deadline and owner release. Migrating
the ignored adapter fixture to this feature remains separate; neither kind
of synthetic test supplies native qualification.
Run the optional component fixture from the repository root:

```sh
cargo build -p prisena-hdfs-nn --lib --locked --message-format=json > target/wph1-leaf-artifacts.jsonl
cargo metadata --locked --format-version=1 > target/wph1-leaf-metadata.json
PRISENA_HDFS_LEAF_ARTIFACTS="$PWD/target/wph1-leaf-artifacts.jsonl" \
PRISENA_HDFS_LEAF_METADATA="$PWD/target/wph1-leaf-metadata.json" \
cargo test -p prisena-core --locked workspace_browser::driver::hdfs::tests::leaf_fixture::leaf_listing_uses_real_synthetic_batches_and_paid_cursors -- --ignored
```

These are separate protocol-component checks, not a live authenticated
transport. Actual WP2-to-wire Partial
projection, Hadoop interoperability, NN audit/atime, no-DN native execution and
performance acceptance remain unverified here.

### SFTP

WP10b ([ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md),
[SFTP Connections](SFTP_CONNECTIONS.md)) wires the crate-private Driver on the
opt-in path only (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending.
Without explicit protocol opt-in, the owner-accepted refusal (2026-10-31,
#912) remains: SFTP rows stay read-only; every mutation touching an SFTP Connection or Mount
(`ConnectionMutationRequest::touches_sftp`) and every SFTP command refuse as
`unsupportedConnectionProtocol` through the pure gate
`connection_runtime::sftp_gate(enabled, targets_sftp)`, and opening an SFTP
Mount refuses as `{"code":"unsupportedProtocol","subject":"sftp"}`.

- **Root.** `open_mounted_root` binds `RootBinding::BrowserRemote` (summary kind
  `remoteDirectory`, transport `sshPinnedHostKey`): registry facts only, no
  client, lease or secret. `BrowserRootSource::Sftp` carries recognition
  declarations; this handoff grants no independent source authority.
- **Source.** `application/sftp_source.rs` installs one `StorageBrowser` over
  `SftpDriver<ApplicationSftpSource, RusshTransport>` per Root
  (`FreshPerOperation`, `BudgetedWhileActivated`). `ApplicationSftpSource`
  implements `SftpBindingSource`: `acquire` first runs the MountCheck (live
  Revision, Mount scope and trust epoch; a change fences the Root into
  Rebinding), then `BrowserMountAccess::acquire_sftp`, which reserves under the
  registry lock (`begin_sftp_acquisition`: exact Connection, Revision, Binding,
  epoch, and no current unresolved observation) and reads the PSSH envelope
  outside it, never prompting. `report_host_key` records natively in
  `sftp_host_key::SftpHostKeyObservations` (bounded, unpersisted, opaque
  references): one observation per Connection's current Binding, synchronized
  with the registry after every commit, import and reset; reviews (Changed,
  CertificateRefused) stay until confirmed or dismissed; stale reports change
  nothing; capacity evicts only first contacts, and a store full of reviews
  makes `begin_sftp_acquisition` refuse (`ObservationCapacity` → Limit). The
  last match is kept per (Connection, trust epoch) with a per-Connection
  throttled hint. The change hint is emitted on the async runtime, never on
  the reporting thread. The registry listener passes each Connection's trust
  epoch to `registry_configuration`; a new epoch is a configuration change
  (D4).
- **Budget.** `policy::sftp` holds calibration floors (visible 60 s, expanded
  300 s, other 600 s; D8 values) and the owner-accepted (2026-10-31, #912)
  exponential recovery `sftp_recovery_interval`: min(floor × 2^(n−1),
  max(floor, 30 min)) after n consecutive failures
  (`Lease::recovery_interval`), reset on success. The one-attempt foreground
  reserve and the Mounted Root Check's 20 s / one-batch cap are D8 values
  (adopted 2026-10-31, revisable by measurement).
  `Scheduler::admit_sftp_operation` debits only the request rate at launch;
  `Authority::admit_request` debits each connection attempt at the Driver's
  Authenticate admission, before DNS/TCP/handshake, through
  `Scheduler::admit_sftp_login`, whose non-foreground cap leaves the reserve:
  4 connection attempts per Connection per minute (owner-accepted), first
  contact, key change and failure included.
- **Check.** `check_sftp_mounted_root` runs one Driver operation through the
  core's `Launch`, `Authority`, reservation and `Reaper` outside any Window:
  a `PathResolvable` LSTAT of the mount path in its parent, or one
  OPENDIR/READDIR batch for `/`. An LSTAT/OPENDIR refusal STATUS
  (UnknownCause/PermissionDenied) is `indeterminate`; connection-phase
  failures and a refused admission are `refused`.
- **Commands.** `confirm_sftp_host_key` (native sheet with observed facts
  first and renderer-supplied name and user after them, escaped; frozen facts;
  OCC commit with epoch + 1), `clear_sftp_host_key_observation` (no trust;
  fences the Connection's Roots), `check_sftp_mounted_root` (its reply echoes
  the Mount's `absolutePath`); SFTP mutations reuse `apply_connection_mutation`
  with the native SFTP credential sheet. The frontend reads SFTP from the
  `sshPinnedHostKey` transport; recognition uses declaration hints only.
- **Open.** An SFTP Root reports `fileOpen` `copy` (512 MiB). Browser Open of
  one of its files is the explicit captured copy of
  [Captured copies](#captured-copies-wp12) (WP12, ADR-0242): only
  `CurrentNameBinding` on a regular file, never a directory, a direct read or
  live remote ranges. The Explorer offers **Open Copy** only on rows a
  `capturedCopy` plugin declares (Parquet alone).

Driver behavior, from WP10a: D6 route B
([ADR-0237](decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)):
russh 0.65.0 with only `ring` (defaults, `rsa`, compression and aws-lc off)
carries Prisena's bounded SFTP v3 browse codec (INIT, OPENDIR, READDIR, CLOSE,
LSTAT, REALPATH). Browsing never opens a file; the bounded OPEN, READ, FSTAT
and DATA codecs that WP12b added serve only the separate capture transport
([Capture kernel and transports](#capture-kernel-and-transports)).
`prepare` reserves a connection permit
and admits the Binding's vault-static material without I/O: Ed25519/ECDSA
OpenSSH keys (optional passphrase, bcrypt-pbkdf at most 128 rounds) or a
password; RSA, DSA, security-key and certificate keys are refused before any
connection. `next` opens one SSH connection per operation with explicit
algorithm lists, decides the host key against the Binding's pin (first contact
and change stop as TrustChanged and are reported for explicit confirmation),
decrypts a key on a task that stays paid until it ends, authenticates, and
browses on one channel. Replies are attributed by request id and local handle
incarnation and delivered in request order. Read-ahead is a window of request
sequence numbers: an overtaking reply frees no slot, and out-of-order replies,
decoded entries and delivered batches count against the Slice's retained bytes,
and each outstanding request reserves what its reply holds once it has arrived;
a reply is decoded only after its decoded size is measured and fits. An EOF ends
a pass only after every
earlier reply (B06) and is ServerReported, never Qualified (B21). LSTAT probes
are PathResolvable; NO_SUCH_FILE is an ambiguous Indeterminate, never absence
(B22). The SSH stream never reads past its input allowance (the Slice's handshake input limit during its connection budget,
then outstanding reply reservations plus 64 KiB of control traffic within the
Slice's source bytes); more ends the connection as ProtocolInput. A request's fixed cost is charged when it is sent. A READDIR reply split into
several batches keeps its original ticket: every cut passes the non-consuming
delivery fence and the final cut consumes completion. Probe results retain
paid owners; a finish with retained values reports TransferredToObservation. `finish` collects every reply, CLOSEs and
awaits STATUS, retires the channel EOF-first, disconnects and joins the
operation's tasks, each step under its cleanup ticket's deadline (no message
after it), calls and bytes within the Slice's cleanup allowance; the stream holds
cleanup's reads and writes together, russh's automatic replies included, to that
allowance, and is paused while no ticket is live (from the start of `finish` and
between tickets). Short of allowance, or once a bound has ended it, the
connection ends locally with nothing more sent, and work that has not exited
stays paid with the connection permit. The permit remains in one shared owner:
each unfinished work holds an exit share, and `OperationRemainder` retains one
fixed report independently of per-watch task/socket counters. The report never
moves between watches, so concurrent exits cannot omit or double-count it.
The last exit share destroys the actual owner under the report's lock before
the report becomes zero; dropping the report early does not release live work.
These reservation destructors release only local payments and permits.
No continuation crosses a Slice
(RestartOnly). Limits are prototype values pending D8. Evidence, the russh
issue list and the harness: [WP10a verification](research/storage-browser-sftp-driver-verification-20261029.md).

### FTP

WP11b ([ADR-0241](decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md),
[FTPS Connections](FTPS_CONNECTIONS.md)) wires the WP11a Driver on the opt-in
path only (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending. The
Local/S3 default keeps FTPS disabled. Following the SFTP rule the owner accepted
on 2026-10-31 (#912), FTPS rows stay read-only without protocol opt-in: every mutation touching an
FTPS Connection or Mount (`ConnectionMutationRequest::touches_ftps`) and every
FTPS command refuse as `unsupportedConnectionProtocol` through the pure gate
`connection_runtime::ftps_gate(enabled, targets_ftps)`, and opening an FTPS
Mount refuses through `remote_roots::ftps_open_gate` as
`{"code":"unsupportedProtocol","subject":"ftps"}`.

- **Root.** `open_mounted_root` binds `RootBinding::BrowserRemote` (summary kind
  `remoteDirectory`, transport `ftpsPinnedCertificate`): registry facts only,
  no client, lease or secret. `browser_source` returns
  `BrowserRootSource::Ftps` for that transport; the core's per-operation Root
  field (`remote_root`, shared with SFTP) keeps its locator through rebinding
  and routes Browser Open to the captured-copy branch
  ([Captured copies](#captured-copies-wp12)).
- **Source.** `application/ftps_source.rs` installs one `StorageBrowser` over
  `FtpDriver<ApplicationFtpsSource>` per Root (`FreshPerOperation`,
  `BudgetedWhileActivated`, at most two concurrent operations per Binding, a
  D8 value). The Driver is built per Binding with the pin of its trust
  epoch (`FtpsTrust::PinnedLeafSha256`) or, before one exists,
  `FtpsTrust::Unpinned`, which refuses every control certificate as
  TrustChanged. A pinned operation calls `ApplicationFtpsSource::acquire`: the
  MountCheck (live Revision, Mount scope, trust epoch and pin), then
  `BrowserMountAccess::acquire_ftps`, which reserves under the registry lock
  (`begin_ftps_acquisition`: exact Connection, Revision, Binding, epoch, no
  current unresolved observation, store capacity) and reads the PFTP envelope
  outside it, never prompting; the returned pin must equal the Driver's. An
  unpinned operation calls `admit_first_contact` instead
  (`BrowserMountAccess::admit_ftps_first_contact` →
  `ConnectionAuthority::admit_ftps_first_contact`: the same checks, a pin
  must not exist, no vault access), so a locked vault or a missing password
  never hides a first contact. `ApplicationFtpsReporter` (a
  `FtpsCertificateReporter`) records each control decision in
  `ftps_certificate::FtpsCertificateObservations` with the SFTP store's rules
  (one current-Binding observation per Connection, changed certificates stay
  until resolved, stale reports change nothing, capacity evicts only first
  contacts, throttled match hint emitted on the async runtime). Certificate
  facts come from the Driver's bounded, display-only DER reader
  (`driver/ftp/certificate.rs`), which emits one safe text form (printable
  ASCII, single interior spaces, `\u{…}` and RFC 4514 escapes) that the trust
  record's admission requires. The registry listener passes the certificate
  trust epoch to `registry_configuration`; a new epoch is a configuration
  change (D4).
- **Budget.** `policy::ftps` holds calibration floors (visible 60 s, expanded
  300 s, other 600 s; D8 values) and the SFTP recovery rule the owner
  accepted on 2026-10-31, `ftps_recovery_interval`: min(floor × 2^(n−1),
  max(floor, 30 min)). `Scheduler::admit_ftps_operation` debits only the
  request rate at launch; `Authority::admit_request` debits each connection
  attempt at the Driver's Authenticate admission (before DNS, TCP and TLS)
  through `Scheduler::admit_ftps_attempt`, which leaves the one-attempt
  foreground reserve (D8 value) to explicit work: 4 connection attempts per
  Connection per minute, first contact, certificate change and failure
  included. SFTP and FTPS share the scheduler's internal fresh-connection
  admission with their own reserves.
- **Check.** `check_ftps_mounted_root` runs one operation of its own Driver
  (`mlst_root_probe`, reply lines bounded like MLSD lines) through the core's
  `Launch`, `Authority`, reservation and `Reaper` outside any Window: `MLST`
  of the Mount path (`RootProbe`), then for a directory one MLSD, cut after
  one native batch plus a look-ahead name (`ftps_root_check_limits`: 20 s,
  500 + 1 names, two batch steps; D8 values). `classify_root_check` reads
  the steps plus the Driver's last sanitized failure (`FtpDriver::last_failure`)
  and probe: an End is `directory` by `completed_basis()`, omissions included
  (`serverReported`/`knownTruncated`, with `omittedNames` and
  `serverTruncated`); the check's own `Limit(Entries|Requests|Bytes)` after a
  batch is `firstBatchOnly`; a failure while listing is `interrupted`; MLST
  naming another type is `notDirectory` with its entry kind; 550/530 are
  `indeterminate`; a qualification reason is `notQualified` with the Driver's
  `FtpQualificationFinding`; everything else is `refused` with a closed
  `FtpsCheckRefusalCause` (the source's acquisition refusal, the Driver
  detail, then the code; a `Requests` limit is the attempt budget only when
  `Scheduler::fresh_connection_attempts_exhausted`).
- **Commands.** `confirm_ftps_certificate` (native sheet: server, TLS mode and
  fingerprints first, then the certificate's own fields, then the escaped
  Connection name and user; wrapped values hang at column 17 through
  `macos_trust_sheet`, shared with the SFTP host-key sheet, whose zero-size
  Escape button clicks Cancel; frozen facts; OCC commit with epoch + 1),
  `clear_ftps_certificate_observation` (no trust; fences the Connection's
  Roots), `check_ftps_mounted_root` (its reply echoes the Mount's
  `absolutePath`); FTPS mutations reuse `apply_connection_mutation` with the
  native FTPS password sheet. The frontend reads FTPS from the
  `ftpsPinnedCertificate` transport.
- **Open.** As for SFTP: an FTPS Root reports `fileOpen` `copy` (512 MiB),
  and its file rows offer **Open Copy** through the captured-copy branch
  ([Captured copies](#captured-copies-wp12)); FTPS has no live remote read
  (NotQualified, ADR-0242).

Driver behavior, from WP11a ([ADR-0236](decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md)),
with WP11b's trust seam: a hand-written client on the Host's existing tokio,
tokio-rustls and rustls (ring) identities, with no FTP library. Browsing
never retrieves a file: the `TYPE I`, `SIZE` and `RETR` commands WP12c added
serve only the capture transport
([Capture kernel and transports](#capture-kernel-and-transports)).

- **Connections.** One Driver serves one FTPS endpoint, trust decision
  (explicit roots with the configured name, a SHA-256 leaf pin, or the
  unpinned first-contact mode) and original Binding. In the leaf modes each
  operation builds its own `LeafVerifier` (`tls::operation_config`): it
  decides only in the TLS 1.2/1.3 signature callbacks, after the provider
  verified the handshake signature; its first full handshake is the control
  connection, whose Matched/FirstContact/Changed decision goes to the optional
  reporter, and every later one is a data connection that must present the
  matched pin and never reports (`DataCertificateMismatch`, a NotQualified
  finding). A signature that does not verify or a certificate webpki cannot
  use is `CertificateKeyNotProven`/`CertificateUnusable` with no report (WP11b
  review, ADR-0241). `prepare` reserves a control-plus-data permit, starts the
  Slice clock and takes vault-static material into a move-only Grant (an
  unpinned operation calls `admit_first_contact` and takes none); `begin`
  admits only a whole-directory listing from the beginning (no marker,
  continuation or probe). Each operation opens its own explicit or implicit
  TLS control connection, sends `PBSZ 0`/`PROT P` before `USER`/`PASS`, and is
  never reused: the permit returns only after both sockets close.
- **Listing.** A FEAT reply without MLST, or MLSD answered with
  500/502/504, makes the endpoint NotQualified with a bounded wire reason code and a
  CapabilityFinding; the core mints the new epoch. The storageBrowser i18n
  catalog supplies user-facing copy; LIST is
  never parsed. A configured host name resolves on a blocking task the
  operation owns. EPSV comes first, PASV only
  when EPSV is not implemented, and the data connection always dials the
  control peer. Data TLS resumes the control session through a per-operation
  cache, runs concurrently with the wait for 150, and streams MLSD through
  one fixed buffer into raw-byte entries with `NoGlobalOrder` keys,
  connection-scoped `unique` identity and file-only sizes.
- **Evidence.** One MLSD stream owns one physical dispatch ticket. Intermediate
  windows pass the non-consuming delivery fence; only the final result consumes
  completion. UI/native window counts never debit extra physical requests.
  Stop and the Slice wall are checked before each dispatch, before buffered
  lines are parsed and before publication. A window cut by the Slice's
  entry or byte limit publishes the entries read within it and then fails
  with that limit; a window whose transfer failed publishes nothing (a
  conservative choice). Data reads are capped by the remaining window quote
  and Slice source bytes, control reads by the remaining Slice bytes.
  End requires the data connection's TLS `close_notify` plus a 226/250
  reply and is ServerReported (mirror semantics) or KnownTruncated (Pure-FTPd
  notice, client skips, unrepresentable names); a bare FIN or 426/451 after
  the data end fails without End. The shared core then reports a Pass whose
  only omissions are the client's as `Partial { UnrepresentableEntries }` and
  only the server's notice as `Partial { ServerTruncation }` (WP11b review F2,
  every source). A paused stream beyond its demand's
  backpressure budget ends as a Backpressure limit.
- **Cleanup.** A stop closes the data connection, returns Stopped, and
  `finish` sends ABOR, reads replies to a 2xx/5xx and requires the NOOP
  sentinel; each step spends no more commands or reply bytes than its
  cleanup ticket and the Slice's remaining allowance permit. Socket-layer
  accounting includes TLS records, handshake input and bidirectional cleanup
  traffic, including close_notify; cleanup waits are additionally clamped to
  the configured timeout. Only an in-step
  connection gets QUIT, others are retired. A resolver task still running
  is joined within the allowance or settled as Quarantined: it takes over
  the connection permit and releases it itself as it exits, so the
  quarantine's live resources reach zero on their own. Finish returns that
  owner to authority; Driver-private post-settlement owner merging is removed.
  Delivered batches also retain monitored payment until the core releases them. Otherwise the permit
  returns once both sockets close. Protocol input limits are the
  prototype's structural ceilings narrowed by the resolved policy until D8,
  and the application qualification axis stays NotQualified until WP11b's
  native acceptance. The
  [container harness](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/storage-browser-ftp/README.md) drives this
  Driver against vsftpd, Pure-FTPd and ProFTPD as protocol-library evidence.

### Captured copies (WP12)

[ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
qualifies one read profile for SFTP and FTPS files, the explicit captured
copy. The Host transfers one regular file once, sequentially, into an
unlinked local copy bounded by its Session; the Format Worker reads only that
copy's read-only descriptor, through its local descriptor path. It receives
no SFTP/FTPS credential, pin, endpoint authority or user name, and its network
profile is unchanged. Open, Preview, Page detail, Page bytes and read-only SQL
all read the same copy. Live remote ranges are not qualified: SFTP's are
deferred (ADR-0242's R4) and FTPS's are NotQualified.

What exists, and where:

| Part | Package | Owner of the detail |
| --- | --- | --- |
| Kernel, store, quota, runtime (WP12a) | `prisena-core/src/captured_copy/` | [Capture kernel and transports](#capture-kernel-and-transports) |
| SFTP and FTPS transports (WP12b, WP12c) | `workspace_browser/driver/sftp/capture.rs`, `driver/ftp/retrieve.rs` | the same subsection |
| Private `captured_copy` source (WP12d) | contract, Host, Worker runtime | [plugin guide](PLUGINS.md#bounds-and-authority) |
| Parquet copy Sessions and labels (WP12e) | `plugins/formats/parquet/` | the plugin guide |
| WebView wire (WP12f0) and Host orchestration (WP12f) | `host_api.rs`, `application/captured_open.rs`, `src-tauri` | [Host Open Copy orchestration](#host-open-copy-orchestration-wp12f) |
| Explorer, Opening and File Tabs (WP12g) | `src/` | [Explorer and Tabs](#explorer-and-tabs-wp12g) |

Everything above runs only on the opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`), where the native Host creates the copy store at
startup; the default Local/S3 mode has no SFTP/FTPS Root to copy from. Evidence so
far is design correctness (unit and in-process command tests), protocol
library (the SFTP and FTPS container harnesses) and the M1 fixture
measurement, recorded in the
[WP12 verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md).
Owner native acceptance has not been run; its checklist is
[SFTP/FTPS Open Copy](LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending).
WP-F's default-path candidate and its merge/native gates are recorded in
[the gate inventory](research/storage-browser-default-path-gates-20261103.md).
SFTP/FTPS, and Open Copy with them, stay behind explicit protocol opt-in until
their own native acceptance passes.

#### Explorer and Tabs (WP12g)

The Explorer reads each Root's native `fileOpen`. On a `copy` Root it offers
**Open Copy**, never Open, on a file row whose declared-extension candidate
belongs to a selected plugin that declares `capturedCopy` for a file target:
row action, context menu, Enter, double-click and drag to a Pane. The row says
"Copies {size} to a temporary file on this Mac, then opens the copy". A row
without a listed size, or above the Root's `limitBytes`, is disabled with its
reason ("Larger than the 512 MiB copy limit ({size} bytes)"); a file exactly at
the limit stays copyable, and directories offer nothing. The request echoes
`copy.limitBytes`; native checks it again. The Root summary says "files open as
a temporary copy on this Mac (up to 512 MiB)".

An Opening Tab shows `copyingSource` progress as exact bytes ("Copying from
{server}… {done} of {total}", then "Opening copy…" holding the last count) with
Cancel. Every `OpenCopyFailureCode` has its own sentence and an unknown code a
general one. A `focusSession` reply focuses the existing Tab without a dispatch.
File Tab, Document, Properties and Revision show "Copy · SFTP" or
"Copy · FTPS" and the copy's `sha256:<hex>` Revision only from the typed
`sourceAccess: capturedCopy`, never from path or revision text. **Copy Again**
replaces Open Latest on copy Tabs: it captures into a new Session and keeps the
old one. The Browser Mock scenario
`?storageBrowser=mock&storageBrowserScenario=openCopy` (`&openCopyProtocol=ftps`
for FTPS) replays a recorded copy Document, progress, a failure, Copy Again and
focus; it is presentation evidence only.

#### Host Open Copy orchestration (WP12f)

`application/captured_open.rs` owns the process capture service and retained
capture intentions. The native Host opens
the private store after installing the application settings registry and its
lifecycle lock, cleans leftovers, then creates the policy's two-thread capture
runtime and quota. Initialization failure emits only the fixed diagnostic
`captured-copy-initialization-unavailable` and copy admission fails closed.
An accepted file retains its original Connection, Mount, Binding, trust epoch,
raw relative locator and original metadata payment. `CurrentNameBinding` is
the only accepted intention; directories, `SameObservedObject`, unconfirmed
pins and pending trust review refuse before unlock or body reads. Local and S3
retain direct Open. The selected plugin must declare `capturedCopy` for its
file Open; otherwise admission returns `unsupportedPath` before capture.
The frozen Namespace contract is unchanged.

The dispatch sequence is:

1. Revalidate the accepted capture authority, then await the native vault
   unlock sheet inside the dispatch future. Its cancellation belongs to the
   pending Opening from acceptance onward. Closing/canceling that Opening or
   its Window drops the unlock future, dismisses its sheet and releases the
   presentation mutex. There is no capture slot or Worker Job during unlock.
   User dismissal returns `vaultCanceled` under the `capturedCopy` subject.
   Once a submitted password starts the blocking vault mutation, that producer
   owns the state notification: it still emits the completed vault state if
   the Opening's waiter is canceled.
2. Make the selected Worker epoch ready, without submitting a Worker Job,
   revalidate authority and reserve Host capture concurrency and a position
   in the release queue. A full queue returns `captureBusy` before capture,
   never after transferring the file. Mint the Host Job id and publish `submitted`.
3. Acquire an operation permit from the Driver of the currently mounted Root
   for that Binding. FTPS consumes that exact permit in its capture constructor;
   SFTP's adapter retains it through cleanup and quarantine until the work exits.
   Dispatch also checks the exact Browser mount/engine generation accepted
   before unlock. If it was removed or remounted in the meantime, the first
   capture returns `connectionChanged` and requires a new accept. Copy Again
   resolves the current Root when installing its new Opening. Permit queueing
   consumes the capture wall; insufficient remaining connect time returns
   `captureDeadline`.
4. The kernel acquires material once, debits one foreground attempt, checks
   observations, then reserves quota and disk space before accepting data.
   Host progress forwards exact decimal bytes at the capture policy's 250 ms
   interval (`copyingSource`, at most four per second).
5. After settlement, recheck cancellation, owner liveness, quota, original
   Binding/trust and Worker epoch. Inside `captured_copy`, `content.into_delivery()`
   and `CapturedCopyDelivery::seal` pair the descriptor with its witness.
   The reserved release position becomes an epoch hold before the copy is
   attached to the Opening. An unpublished-delivery guard requests owner
   release on every pre-Submit exit, including a close between registration
   and attachment; a disappeared Opening yields `canceled`. The lease stays
   with the Host Session; `DelegatedSource::captured_copy` consumes the delivery.
   Its capture fence applies only to the first Open's
   descriptor handoff, including grant preparation and Submit.
6. Submit Worker Open with the same Host Job id, release the Browser Open
   preparation reservation, and hand its Channel to the Job hub without a
   second `submitted`. Worker Open has its own deadline, starting here.

Copying occupies no Worker Job slot. The process owns the running future:
caller loss requests stop and retains settlement. Job cancellation, Window
close, explicit revocation/deletion, deadline and application exit stop capture;
late results cannot publish. Shutdown stops captures and awaits settlement
before dropping the kernel. Connection registry reads and Worker route resolution
stay outside Workbench locks; installation rechecks closed under its lock. Issued captures
may finish across Connection edits or changed trust epochs, but delivery fails
with `connectionChanged`; pending trust review yields `trustChanged`. Vault lock
stops subsequent acquisition only. Every failed Opening is closed and releases
its preparation payment; retry requires a new accept with a new `openRequestId`.
A caller must not retry dispatch on the failed Opening's id.

Published copies have no remote credential authority. Preview, Page detail,
Page bytes and SQL do not repeat the capture fence or require the vault; lock,
Connection edit/deletion/revocation, Mount deletion and pending trust review
cannot revoke published bytes. Copy Again retains only capture authority and
metadata payment, never a Driver or its permit pool. It needs current authority
and a currently mounted matching Root, then uses that Root's current Driver
for a new capture id/source reference and Session. If the Root is absent or
stale it refuses, and the UI should ask the user to open from the current Root.

Focus matching uses Connection, Mount, raw relative path and pre-observation
size/mtime (including precision); it provides observational matching, not object
identity. `accept_browser_entry_source` and `reopen_session_source` return the
Rust-defined `SourceAcceptance` union: `opening` carries `sourceReference`,
`openRequestId` and `sourceAccess` (`direct` or `capturedCopy` with protocol and
limit); `focusSession` carries the existing Session attachment, so the caller
can focus that Tab without dispatching. Explicit Copy Again always creates a
new Opening. `HostSessionAttachment.sourceAccess` and Session presentation
carry either `{ kind: "direct" }` or `{ kind: "capturedCopy", protocol,
sizeBytes, contentRevision, lengthBasis }`; the revision is `sha256:<hex>` and
length basis is `exact` or `streamEnd`. No copy path, descriptor, credential,
pin or user name enters these types. Fresh copies acquire their final facts
only at attachment; an Opening cannot state uncaptured bytes. Default Open
Latest for direct sources retains its existing unqualified reopen path; only
copy Sessions add implicit current-provider selection. An explicit operation
selection for a direct source retains its existing qualified path.

Quota is released on Worker Session/owner-release acknowledgement (including
`NotFound`) or epoch loss, once Host descriptor preparation/Submit finishes.
This is an accepted accounting approximation: release acknowledges retirement
of that source authority, while physical blocks can remain until the last
Worker descriptor alias closes. The free-space floor is independently measured
with `fstatvfs` at each capture admission. Missing acknowledgement retains the
lease even after Host references disappear. Failed/unclaimed Worker Opens
request owner release through the same queue.

The process owns one bounded release queue, with independent monitors for
Worker connection epochs. Each uses `EPOCH_MONITOR_INTERVAL` (250 ms) and
reclaims Worker handles off async threads. The existing 256-position bound
includes reserved captures and live copy records, so concurrent captures
cannot overbook a position or encounter capacity refusal after transfer.
A round drains each Worker's ready batch; the existing total queue capacity
also bounds that batch, without a separate numerical policy. A control call
runs outside the queue lock, and an unanswered Worker cannot block another
Worker's monitor. Its own retries use exponential backoff capped at 30 s;
epoch liveness is still checked every 250 ms. Missing acknowledgements retain
quota. No per-copy retry thread is created. The existing 250 ms interval,
256-position bound and 30 s backoff cap remain D8:
已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正.
The cap, byte quota, free-space floor, concurrency and runtime sizes retain
WP12a's D8 values. Capture failures expose only fixed `OpenCopyFailureCode`
values under `capturedCopy`, without diagnostic detail.

Native command tests use the core's non-default `host-test-support` feature,
enabled only by the Tauri dev-dependency. They call the actual accept and
dispatch command bodies with a Mock Tauri caller, real kernel/store, simulated
namespace/capture transport and an in-process Worker. They verify ordered
Host/Worker events, `captured_copy` descriptor scope and single failure/cancel
termination. These fixtures add no shipping entry point or wire shape and do
not qualify a protocol or native application acceptance.

#### Capture kernel and transports

- **Seam (WP12a0).**
  - `CaptureRequest` freezes the retained capture authority: Connection,
    Revision, Binding, a user-free endpoint display, a confirmed trust epoch,
    the Mount, a bounded raw target and the limits. The authority and
    admission derive from the request.
  - Each protocol implements `CaptureTransport::prepare` (local, no network)
    and `CaptureOperation::run` and `finish`.
  - `capture()` runs them once each under the wall. It skips `run` when a
    stop arrived during `prepare`, refuses late completions, and seals.
- **Authority.**
  - `CaptureAuthority` debits exactly one foreground connection attempt.
    `SchedulerAttempts` calls `admit_sftp_login` or `admit_ftps_attempt` as
    `ForegroundDirect`. The refusal is `connectionAttemptLimit` only when
    `fresh_connection_attempts_exhausted` holds, otherwise `captureBusy`.
  - It admits FTPS's one data connection, and refuses attempts and data
    connections after a stop or the wall.
  - It issues single-use cleanup tickets whose deadline is one grace after
    the run. An overrun or an unfinished ticket settles as Quarantined.
- **Sink and witness.**
  - Admission checks the profile (a regular file, a size within the cap, a
    modified time). With the store it then reserves quota, against the copy
    file and free-space measurement staged before the transport connected,
    all before any data byte.
  - Writes are accepted in any order inside the reorder window, and hashed
    and written in offset order.
  - A write counts only once its future completes with `Ok`. Dropping a
    write future earlier abandons the capture: the sink is poisoned, and
    every later write, revalidation and the seal fail with
    `captureIncomplete`. A stop ends a write's wait for its write job at
    once, so a transport awaits a write rather than dropping it.
  - SFTP revalidations must match each 64 MiB boundary inside its window.
  - The seal requires the attempt, each protocol's checks, the data
    connections, and equal before and after observations.
  - The witness is non-secret and observational. The copy's `sha256:<hex>` is
    the Session Revision.
- **Store.**
  - `CaptureStore` opens `prisena-captured-copies` under the process's
    canonical `$TMPDIR` (`CaptureStore::default_parent`) without following
    links.
  - Ownership is proven by uid, never by `fchmod`. The parent must belong to
    the effective user and have no group or other mode bits, so a shared
    `$TMPDIR` such as `/tmp` fails closed. The store directory must belong to
    the effective user, is checked before it is changed or opened, and is
    kept at mode 0700; a directory created without the owner's bits by a
    restrictive umask is repaired.
  - A directory another user created first is refused whatever ACL it
    carries. Such an ACL could grant this user `writesecurity`, which lets
    `fchmod` succeed without ownership. ACLs are not parsed: on a directory
    this user owns, only this user or root (or a process one of them granted
    `writesecurity`) can set one. That includes an inheritable entry that new
    copies would carry, so it is inside the trust model.
  - Every open holds a shared `flock` on the store directory for its life.
    Only an open that takes the exclusive lock (no other store of this user
    open anywhere, whatever its bundle identifier) removes leftover `copy-*`
    names: regular files or links, never followed. A name that cannot be
    removed is skipped and counted; the store stays usable.
  - `CaptureFile` creates each copy with `O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`
    and mode 0600, and matches a read-only twin's identity; the twin opens
    with `O_NONBLOCK`, so a name swapped for a FIFO cannot block a runtime
    thread. It unlinks the name before any byte and requires `nlink == 0`,
    so a crash leaves no name holding data. When the new descriptor cannot
    be checked, the name is removed if it still refers to the entry just
    created.
  - Sealing closes the only writable descriptor and checks the twin's length,
    on the blocking pool. `CapturedContent::into_delivery` hands over the
    read-only descriptor with its quota lease. WP12f pairs that descriptor
    with the same capture's witness through `CapturedCopyDelivery::seal`
    (WP12d), inside the capture module, and keeps the lease with the Session;
    the [plugin guide](PLUGINS.md#bounds-and-authority) states the captured
    copy's delivery rules.
  - There is no `F_PREALLOCATE`. The free-space floor and the `ENOSPC` mapping
    to `captureDiskSpace` cover the case.
- **Quota.**
  - `CaptureQuota` holds two capture slots per process and one per Binding
    (`captureBusy`), 2 GiB of live copies (`captureQuota`), and a 2 GiB
    free-space floor (`captureDiskSpace`). The floor is measured with
    `fstatvfs` and must hold beside every unsealed reservation.
  - Staging runs on the capture runtime's blocking pool before the transport
    is prepared. It measures the volume, refuses a capture with no room for
    one byte (`captureQuota` or `captureDiskSpace`) before its connection
    attempt is debited, and creates the copy file.
  - After the pre-observation, a copy reserves its exact size, or the 512 MiB
    cap for an FTPS stream end, shrunk at the seal. The floor is judged
    against the measurement staged at the capture's start.
  - A lease stays charged until it is dropped: on the Worker's source-release
    acknowledgement, or at its epoch's end (B-R21). A write job still running
    after its sink was dropped keeps the lease until it exits.
- **Runtime and memory.**
  - `CaptureKernel` spawns each capture on `CaptureRuntime`: two worker
    threads named `prisena-capture` and four blocking threads. A capture's
    blocking work runs in sequence: address lookup (SFTP resolves on this
    pool, and FTPS's resolver never runs on the async workers either), key
    decode, staging and seal, and its one write job. So each capture holds
    at most two blocking threads at once, and a lookup that never returns
    leaves its capture quarantined with its slot. Dropping the runtime never
    blocks.
  - Copy writes go through a one-deep queue on the blocking pool, in
    `pwrite`s of at most 256 KiB. Each write returns only after its bytes are
    written, so the reorder buffer and the queue hold at most 4.25 MiB
    together.
  - The capture's envelope is reserved in the Browser scheduler while the
    capture runs: 8 MiB plus a Browser Pass's envelope for the same
    transport (8 descriptors, 2 sockets, 4 tasks, 1 permit). While
    quarantined work or a copy write that outlived its sink has not exited,
    the envelope stays retained there with the capture's slot. After the
    settlement, the sealed copy's read-only descriptor lives on with its
    Session, paid by its quota lease rather than the scheduler.
  - Shutdown (WP12f) stops every capture and awaits its settlement before it
    drops the kernel. Dropping the kernel earlier would drop the captures'
    payments and slots while blocking work may still run.
- **SFTP transport (WP12b, `driver/sftp/capture.rs`).**
  - `SftpCaptureTransport` reuses the installed browsing Driver's russh
    transport and host-key decision, engine and codec, cleanup tickets and
    quarantine, but always makes a new connection: it never shares a browsing
    connection (russh R2, one busy channel stalls its connection). Its
    operation holds one of the Driver's two per-Binding connection permits
    through cleanup and quarantine.
  - `prepare` does no I/O: it admits SFTP only, a wall within
    `REKEY_SAFE_WALL` (50 min) and the original Binding's vault-static
    material, acquired once; material without a pin is refused as
    `trustChanged`, so a copy never performs first contact. Its rekey budget
    counts both directions (requests and control frames out, DATA and replies
    in, handshake, window adjustments, keepalives and cleanup) and is checked
    again after `LSTAT` with the real size and the server-narrowed chunk; the
    connection's total stays below `REKEY_SAFE_BYTES` (768 MiB), and a
    server-initiated re-key ends the capture as `protocol`.
  - `run` debits the attempt before DNS/TCP, sends `limits@openssh.com` with
    the first `LSTAT`, refuses a non-regular file before `OPEN`, opens for
    reading only and admits the `FSTAT` that must match `LSTAT`, then pipelines
    `READ`s within the 2 MiB window and the channel queue, attributed by
    request id and re-requested on short replies. Each 64 MiB boundary waits
    for its own `FSTAT`; `READ` at the size must return EOF; the final `FSTAT`,
    `CLOSE` (OK) and `LSTAT` must agree. A stop ends dispatch at once; `finish`
    collects replies (a late `HANDLE` is closed), sends `CLOSE`, retires the
    channel EOF-first and joins, each under its ticket. Secrets are dropped
    when `connect` returns.
  - D8 proposals: `ReadLimits::PROPOSED` (32 KiB reads, 32 in flight, 4
    re-requests per read and 1,024 per capture), a 4 KiB control-reply
    allowance, a 128-byte SSH packet overhead, 64 KiB of handshake output and
    the last four captures' counters kept for diagnostics.
- **FTPS transport (WP12c, `driver/ftp/retrieve.rs`).**
  - `FtpCaptureTransport::new` takes a permit from the installed browsing
    Driver's own Binding pool and refuses another pool's, so browsing and
    copying together never exceed the Binding's two operations. One control
    connection per capture, with browsing's TLS-only setup and per-operation
    leaf verifier.
  - It sends `TYPE I`, then `MLST` (a file with size and modify; `unique`
    kept as a digest when present; a missing modify is refused, with no `MDTM`
    fallback) and `SIZE` when FEAT offers it, admits the sink, opens exactly
    one EPSV data connection (no PASV) that must resume the control TLS
    session and present the pinned leaf, and sends one `RETR` from offset 0
    with no `REST`. Completion requires `close_notify`, EOF, then 226/250,
    and exactly `SIZE` bytes when `SIZE` exists; otherwise the length basis
    is the authenticated stream end, and the reservation is the 512 MiB cap
    until the seal. The final `MLST`/`SIZE` and `unique` must match.
  - Cleanup closes the data connection first, then `ABOR`, the NOOP sentinel
    and `QUIT`, or retires the control connection when it cannot be
    synchronized (ADR-0236 item 7). A stop during FEAT, TYPE, MLST or SIZE
    takes the same sentinel route.
  - D8 proposals: the 64 KiB read buffer, clamped to the 256 KiB write
    bound, and a ciphertext allowance of twice the admitted body limit plus
    the handshake allowance (`ftps.cipherBudget`, reported as `protocol`).
- **Bounds.** D8 proposals adopted under the owner's delegation
  (2026-10-31); WP-P measurement may revise them. `policy::captured_copy`
  holds:
  - 512 MiB per copy, a 2 GiB quota, two concurrent captures per process and
    one per Binding, a 2 GiB free-space floor;
  - a 10 min wall, 5 s connect, 1 MiB handshake input;
  - 256 KiB writes, a 4 MiB reorder budget, 8 MiB of paid memory, 64 MiB
    revalidation;
  - cleanup of 8 messages, 1 MiB, 4 joins and a 5 s grace. These and the
    connect and handshake values repeat the Browser Slice's proposals, and
    a test keeps them equal to `BrowserPolicy::proposed_v1`;
  - two worker and four blocking runtime threads, the envelope above, and at
    most four progress events per second.

  The module's structural bounds:
  - 4,096-byte capture paths, 256-byte identifiers and 512-byte endpoint
    displays per request;
  - a 128-byte charge per out-of-order chunk against the reorder budget
    (`PENDING_CHUNK_OVERHEAD_BYTES`);
  - eight fresh names per copy creation;
  - at most 4,096 directory entries inspected by one startup cleanup
    (`MAX_CLEANUP_ENTRIES`);
  - 200 tries, 10 ms apart, for the store's shared lock.
- **Evidence.** Design correctness: the in-memory fake transport, a real store
  in a temporary directory, child-process crash models, the real scheduler,
  the scripted SFTP server and fake FTPS server, and in-process Host/Worker
  command tests. Protocol library: the SFTP harness's 21 `capture-*` runs
  (plus its baseline) against OpenSSH 10.3p1 and the FTPS harness's 17
  capture cases against Pure-FTPd 1.0.54, ProFTPD 1.3.9c, a no-`SIZE`
  Pure-FTPd variant and vsftpd.
  Performance: SFTP throughput at 0/25/50 ms injected delay and the M1
  remote-Open read ratio. The
  [verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md)
  binds each to its commit and lists what is not measured. No native
  acceptance exists yet.

### IPC

WP7 installs the commands and lifecycle adapter described above over WP2's
native observation core in `prisena-core/src/workspace_browser/`; its
[core guide](../crates/prisena-core/src/workspace_browser/README.md) describes
WP1's injected-clock/fake-Driver API and WP7's integration seams. No new
source-read authority is installed. WP0's frozen generated
observe/advance/release/ack/reset roots are now wire v2. Rust schema metadata
also generates `src/generated/wire/constants.ts`; the frontend imports its
limits/reference pattern and renders bounded qualification reasons through i18n.

Native supplies owner/document identity. A document epoch owns a bounded
complete-payload receipt window and a constant-space request high-water mark;
retired documents cannot replay or recreate leases. Document replacement keeps
Root activation; Window destruction frees control/Root reservations and moves
unjoined operations to a separately paid retirement collection. Query changes/reset advance
the delivery epoch; independent leases and owners retain separate projections.
Child bindings come from native source resolution, never a display-path join.
D4 preserves NotActivated and Rebinding(AwaitingActivation) until a gesture.
The current window starts at the retained prefix and does not follow the scan
tail. Next pages cached rows before source work; navigation.anchor is only an
earlier retained-window position, including for unordered sources. AtAnchor
moves backward. An anchor is offered whenever the earlier window is retained
or can be relocated; relocation describes recovery after reclamation, so
RetainedOnly still permits retained navigation. Reclaimed anchors return
AnchorEvicted with that relocation. Bounded native window records register and
consume navigation capabilities once, mint fresh IDs on revisits, and filter
spent references from later events. They preserve sent cursor boundaries while
the latest target grows; no historical cursor map is kept.

Delivery retains one outstanding transaction, an acknowledged baseline and a
latest target. Slow updates coalesce against the actual ACK baseline, including
ACKs arriving after a newer target; excessive differences latch one reserved
ResetRequired. Segmented snapshots preflight totals, then emit Begin/ordered
Chunks/End or Aborted. Partial snapshots cannot be acknowledged. Status names
its committed content version; old-epoch ACKs cannot release new-epoch state.
Snapshot/reset reservation failures preserve the old projection and report
capacity. Every new delivery epoch starts with Complete/Begin. A missing-view
Status requires no ACK before that first snapshot. Reset's lastAppliedSequence
is diagnostic, and ID-less abort/gap recovery can satisfy the native latch.
Chunk ordinals start at zero and totals count compact serde_json Chunk event
bytes; WP7 must preserve that encoding and deliver receipts before first events.
UI reset does not restart a valid EnumerationPass. Wire ceilings are
encoding envelopes, not measured D8 defaults. Native input-root validators and
generated output validators remain separate from these live authority checks.

WP6 implements the WebView half, now connected to WP7's candidate native port:
`src/workbench/workspaceBrowserReducer.ts` applies one lease's events,
`storageBrowserWire.ts` proves events and receipts, `storageBrowserCommands.ts`
sends commands through an injected port, `useStorageBrowser.ts` reconciles
the Explorer's intent into them, and
`src/components/explorer/StorageBrowserTree.tsx` presents the projection.
Older epochs and consumed sequences are ignored. A new epoch opens with a
Complete/Begin snapshot, as required by the native v2 delivery contract. A Patch needs its
exact, contiguous base; a gap, base mismatch or incoherent content keeps the
view, marks it stale and latches one reset. The latch ends when a snapshot
commits in a later epoch, or when a fresh same-epoch snapshot supersedes a
latch whose request never left or was refused or failed; it is never
re-sent on its own. The reset reports the last event actually applied. A
Status applies only to the committed version it names. Begin, Chunk and a
Status during a pending or aborted snapshot are never acknowledgeable; ACKs
follow application, one in flight per lease. One monotonic request sequence
per port orders all commands, sent one at a time; a lost reply is replayed once
with the identical request, and SequenceOutOfOrder realigns once. A retry of
an observe whose reply was lost twice first re-sends it under its original
sequence; any answer but another lost reply ends that replay. An observed
receipt adopts the lease; RetryWindowExpired or PayloadConflict (the receipt
is gone, or the request never arrived and its number now holds another)
leads to a fresh observation; any other answer is that request's own outcome.
The queue holds 256 data commands (observe, update, advance) and,
reserved apart, 192 delivery-control commands (ACK, reset, release); a full
class refuses without settling, drops commands no longer needed and wakes
refused owners once room appears. A failing owner callback is reported
through the port and never stops the stream or another owner's wake-up. An
advance refused for room stays visibly busy and leaves once there is room;
it stays busy until native moves past the cursor or anchor it spent, or
refuses it. Expansion, focus and
selection are keyed by display IDs and pinned through observe updates; when
their row leaves, they close with a stated reason. Ordered sources select an
anchor plus a key range in the source's byte order; unordered windows select
only resident rows. Only a qualified traversal of the whole folder with
nothing omitted is called empty. The WebView's own retention bounds (64
observed directories, the generated-envelope receipt buffer above, 64 remembered and 64
pending releases, one unasked lease recovery in a row and eight in all) are
not D8 policy. The Browser Mock's `?storageBrowser=mock` preview remains
presentation evidence only; it does not qualify the Tauri port.

### Scheduler

WP2 provides a process-shared pure budget scheduler, independent Window/Root
operations, source-specific finite authority tickets and a single synchronous
projection writer. Direct foreground, visible, expanded, calibration and
recognition work have priority/age fairness, scoped concurrency/rate limits and
reserved foreground-read capacity. There is no cross-owner network merging.
All policy sections must be explicitly Decided; PendingD8 is not runnable.
CR-1 supplies BrowserPolicy::proposed_v1 for the core, with source-specific
effective limits derived by each Driver. These values are adopted under the owner's delegated authorization (2026-10-31), revisable by measurement;
ADR-0238 records their numeric provenance. They grant no new source capability.
HDFS uses the existing ceilings and still requires its original aggregate
subaccount and native qualification; the core grants no additional RPC scope.

Observation reservations have no Pass id. They grow before retaining actual
resident/pinned rows, bounded baselines/cursors, realized latest/acknowledged
windows, staged snapshots, serialization, controls and dirty/probe/negative
queues. Empty leases do not reserve the sum of every policy maximum. Full raw keys retain IDs only while resident or pinned;
optional metadata loss does not erase the last identity witness, and Unknown
kind is not replacement evidence. Confirmed incarnation replacement clears the
previous identity witness. Batch membership records full returned keys even
when attribute admission refuses a late positive; that cannot create absence
or revive a newer negative. Batch basis/omissions are validated before range
reconciliation. End cannot erase truncation evidence; an omission-free Unknown
End preserves contents without claiming truncation or a capacity limit.
Negative evidence uses intervals/generations, including a conservative floor
when bounded negative history is retired. CoverageLimited survives ordinary
timers; finite requalification/restart budgets prevent repeated prefix scans.
Temporary failures do not spend that traversal budget. Permission recovery uses
its independent recheck interval, and network/throttle recovery uses capped
exponential backoff for both preparation and running failures. Ordinary change
hints may make dirty work urgent but cannot shorten recovery's not-before fence.
Source receipt, native applied observation and delivery ACK advance separately.

Driver prepare/next/finish run as owned tasks outside native commit locks. A
StopHandle exists before prepare; pending futures are never aborted or dropped
for cancellation. Fully consumed Slice pauses request Partial finish with
restartRequired=false; drained Capacity/Deadline stops do likewise. Hard
cancellation/revoke/rebinding is latched and never requests continuation
transfer; a late commit refusal cannot downgrade revoke to Capacity. A Driver's
OperationExpired terminal result takes the soft-pause path and preserves the
Pass until settlement decides whether a checkpoint can transfer. S3 permits
this explicit Partial handoff after soft stops, with its hard-stop and original
completion fences still enforced. Vault Lock gates new acquisition, expiry gates new dispatch
with frozen source completion deadlines, and revoke/owner release independently
fence late projection commits. Cleanup has separate registered tickets. Tasks
and returned resource owners retain original payment through actual join/live
zero, including after a drain deadline; quarantine first pauses the affected
Connection/endpoint. Resource-owner queries and final payment release run
outside scheduler locks. Normal TransferredToObservation resources, including
S3 checkpoint payment watchers, remain paid but consume no quarantine allowance.
Outstanding dispatch/cleanup tickets still prevent this transfer classification.
Isolation caused by delayed draining clears only after actual runner exit and
successful authority retirement; resource-envelope violations remain isolated.
These are fake/scripted-HTTP design proofs; application
integration, production policy measurements and native acceptance remain WP7,
D8 and the source-specific work packages.
