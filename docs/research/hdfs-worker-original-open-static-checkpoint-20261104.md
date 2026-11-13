# HDFS original Worker Open implementation checkpoint

This branch checkpoint is implemented source with the scoped compile/unit
checks below. It is not Reader-role qualification, a captured-metadata
allocation census, or native acceptance.
The existing application has no compiled HDFS Open profile or ReaderRange
plugin declaration. This checkpoint alone enables no product source.

The original runtime Job now owns a separate HDFS execution/import capability.
It does not borrow the Query or Local account and creates no DataFusion Task,
CaptureRuntime, anonymous pool, runtime or replacement producer. The existing
registered blocking callback reads the exact caller-prepaid metadata FD outside
the runtime lock, verifies the complete token-free witness, then repeats the
current original Job/Window/source/opaque revision/Worker epoch/revocation fence
under the lock before installing a retained source and distinct readiness.

The retained source independently preserves actual connection ID, opaque
revision, Binding ID, source reference and the nonzero source-bound correlation
epoch of ADR-0254. Incoming partition/FD values cannot supply their own expected
identity. The account/control and complete witness are SourceRoot-paid; Parquet
captured metadata remains a distinct original Format values/P loan. Minimum
compiled requirements do not prepay or replace the existing 192 MiB semantic
subject policy. A smaller actual original operation share returns Limit.

The ordered private partition request and the later descriptor continue one
original supply attempt. Refusal burns it, subsequent descriptors are still
claimed and closed, and no fresh nonce/ticket can retry that Job. SDK HDFS range
storage consumes the move-only actual runtime input and reuses the exact backing
and private Bytes anchors with the same original loans. It creates no Query
TaskContext. ReaderDone and local lane close only enter AwaitHostCompletion;
success additionally consumes the original Host receipt before publication.

Original work, values/quarantine and witness retirement remain separate. The
registered JoinHandle's actual completion closes the attempt and destroys its
real gate/readiness controls before emitting WorkRetired. Prepartition failure
uses OpenImportWorkRetired with actual Job/epoch/source/pregrant identity. Held
values keep their original loans; their last physical backing destruction emits
AliasesReleased independently of terminal, ACK and expiry. Private source and
account Arc wrappers physically deallocate their backing before SourceReleased.
The independent fixed subscription table continues after the Job leaves the
channel's snapshot set. Channel loss is Unknown and supplies no release proof.

Subscription control consumes and moves one checked subshare of the SAME
original native pregrant; it performs no refund/re-reservation. The subscriber
contains immutable identity and that detached original control only, with no
Source/Job/Task/runtime/account-loan back-reference. The observed account holds
only a Weak subscriber. Faulted/unknown accounting cannot fabricate Source zero.

Scoped verification (2026-11-04, shared target/jobs2/incremental0):

- Contract `cargo test -p prisena-format-plugin-contract --locked reader_`:
  14 passed, including the unchanged 1024-byte widest pending-descriptor bound.
- Runtime `cargo test -p prisena-format-worker-runtime --locked hdfs_`:
  40 passed, including nine original-account/late-retirement cases and two
  actual registered Open callback cases. First compilation found only the
  old widest-result snapshot's missing exhaustive readiness field; the fix
  explicitly asserts absent readiness after actual join, preserving its bound.
- `cargo check -p prisena-plugin-sdk --locked`: passed.
- Direct rustfmt and git diff --check: passed. Strict gates remain pending.

The private proto's descriptor pin was regenerated with protoc 33.4 and its
actual include-source-info descriptor; no descriptor bound or validation was
relaxed. The above unit fixtures provide no native Host payer qualification.

A subsequent source review identified an additional concrete sender gap:
`ReaderRetirement::take_event` currently copies frames/IDs into Vec/String DTOs,
then tonic 0.14.6 copies the consumed message into its own encoded BytesMut and
HTTP body Frames. The observer's Self/Arc/Mutex quote alone is not complete
payment/custody for those live copies or the actual writer's final aliases.
Their original control ownership must be carried through the real codec/body
writer, with exact overlap and retirement gates, before a native positive source
can be enabled. Replacing DTO bytes with Bytes alone would not cover tonic's
second copy. This checkpoint does not claim that sender path or account-zero.

HD14 must still close actual Parquet allocation and raw
metadata/schema alias ownership; HD15 must register the explicit source and
intent. Host startup/custody/census and the paired native C2 gates remain
independent requirements, not facts established by these Worker unit fixtures.

Subsequent static control correction (not yet recompiled): the sealed range
driver borrows the complete selected fixed WORK subdivision, with its actual
Client/header inline Layout as a refusal floor. It does not reserve the semantic
metadata policy maximum. Original Host WORK still waits for the real producer
join. Both account mutexes, the Reader source-resource mutex and the gate's
Mutex/Condvar pair initialize their already-paid selected native backing before
publishing aliases, avoiding a concurrent lazy-initialization overlap. The
sender/encoded-body gap above remains open and prevents native enablement.

Subsequent static IPC correction (not yet recompiled): fixed WORK and late
quarantine/Bytes reserve disjoint simultaneous IPC subshares of the same
original grant. The private readiness requirement adds `control_ipc_bytes`;
the existing 528-byte partition and 1024-byte pending-descriptor bounds do not
change. Too little WORK IPC or value/quarantine IPC refuses the import before
mutating any domain. A quarantine loan retains both its byte and IPC debit
through the actual last alias. Metadata-FD delivered bytes now have their own
counter, separate from the range lane's actual sent/received stream counters.
Two added units exercise exact/one-over refusal, late IPC ownership and failed
partial-import conservation. No resource ceiling, native qualification or
application registration is added by this correction.

Further static actual-caller corrections (not yet recompiled):

- Source descriptions move from the decoded Submit into their import plan;
  re-decoding no longer deep-clones their native String/Vec payloads.
- A typed producer state distinguishes Registered/Joined from an actual
  never-launched original owner. Queued cancellation consumes the latter only
  while its real plan/private request remain and no slot was ever reserved;
  it removes the queue entry and destroys its FD/gate/control before reporting
  prepartition work retired. It never sets `producer_joined`. This necessary
  native event-6 semantic extension is Joined-or-proved-NeverLaunched, not
  terminal/ACK inference; Host coordination/review remains required.
- The actual Client and native kernel divide one original fixed WORK loan in
  a private shared control scope. Its own Arc/Mutex construction is prepaid,
  subloan sums are bounded by that same share, and forgotten holders retain
  real WORK. The account holds only Weak scope identity. Scope backing dies
  before its original loan; no VALUES or unrelated Query/Local account pays it.
- The native adapter can consume ReaderDone's sealed `complete()` token before
  inserting a subject into its Session store. It waits for the real Host receipt.
  Source I/O is then closed; same-original bounded CPU/value projection may
  continue until real join. Generation expiry remains enforced through Runtime
  result preparation and final publication, not merely receipt arrival. A failed
  Host fence cleans the provisional unambiguous Session on the same original
  registered callback before join; an ambiguous owner fences the epoch.

Independent read-only review found one concrete WORK Arc-shell defect in the
static control-scope change: the account's Weak identity kept Arc backing alive
after `Arc::into_inner` moved the value. The correction consumes the sole
matching Weak and physically drops that shell before the moved Scope/mutex and
original WORK loan; refusal finalizers run outside the identity mutex. The
existing scope test also asserts the weak identity was consumed before zero.
The reviewer found no second definite issue in the scoped funding/identity/
readiness/partition/late-IPC/producer/publication paths; no compilation or native
checks were part of that review.

WORK retirement additionally waits for both sequential actual producers: the
adapter's registered blocking callback and the existing result-preparation
blocking task. The same original task/WORK reservation spans them continuously;
there is no refund/new reservation between their joins. These latest corrections
remain static and await the next exclusive compiler window.


Second exclusive verification window (2026-11-04):

- Contract Reader tests: 14 passed.
- Full Runtime `--lib`: 266 passed, 5 existing ignored; metadata FD kernels and
  original Local/S3/captured-source behavior were included.
- First full run preserved a real non-HDFS finalization-lock regression:
  the new HDFS join observer locked ordinary Jobs before the existing
  finalization hook. The fix conditions this observer on actual HDFS execution,
  preserving the original non-HDFS ordering, timeout and assertions. The same
  full suite passed twice afterward; this is a behavior correction, not merely
  a compile-fixture update.
- SDK check and all-target warnings-denied Clippy for Contract/Runtime/SDK passed.
  Strict's first run found three conditional-style lints and the deliberate
  Box-consuming physical-deallocation barrier; conditions were simplified and
  only that necessary barrier carries a local explained `boxed_local` allowance.
- Affected-package formatting and `git diff --check` passed. No external
  fixture, feature matrix, native application or credential action ran.

Source/log hashes and exact command results are retained in the private
second-window manifest. These broader automated checks do not close the
explicit outbound sender/writer ownership, Host native qualification, HD14 raw
capture ownership, HD15 registration or paired native C2 acceptance gates.

Reverse-lane control-retirement proposal (static, Native CR not frozen):
`reader_control_retired::ControlRetired` is one fixed 523-byte datagram, no
SCM_RIGHTS, amount, deadline, source permission or new FD. It binds actual
Job/Worker epoch/source/pregrant/source-readiness/original release nonce and
strict build/version/extent/zero-padding. The intended producer is after the
actual final encoded-frame anchors and application-owned controller backing
have retired; it uses only fixed stack storage and the existing descriptor
transport boundary. Arrival alone proves no Host-local Slot retirement. The
Host must consume its matched original paid Slot, destroy local receiver and
callback backing, then create its native opaque local-control proof. Codec tests
are static and the actual sender/body/Host integration remains unfinished.


Pre-Submit read-only description (new static delta, not compiled):

- Private `ControlLane.DescribeHdfsOpen` accepts only bound actual CallContext
  and operation key. It reads the immutable startup resolution; it never
  re-enters the adapter or creates a Job/Source/FD/task/account/qualification.
  Unknown, unselected, non-Open and profile-absent operations fail closed.
- The response independently binds actual BUILD_ID, operation contract/catalog,
  target OS/architecture/pointer width and metadata/execution digests. Named
  account, source, import gate, readiness and retirement-observer Layouts come
  from the actual selected Runtime types. Host must check its native peer and
  independently selected qualified profile; arbitrary peer numbers are not
  qualification, payment or a source grant.
- Contract `reader_open_requirements::import_quote` adds exact metadata bytes,
  schema-bounded accepted String capacities and exact readiness payload bounds
  using checked arithmetic. SourceRoot witness and original Open control remain
  separate; Format WORK/P/Q and control IPC remain in the frozen requirements.
  The observer Layout does not claim to cover unfinished tonic/body ownership.
- Runtime checks actual SourceInfo capacities before constructing the original
  account. Repeated protobuf strings can retain larger backing than their final
  lengths; such backing is refused above the accepted schema bounds. The same
  actual readiness Layout helper feeds both its preflight and the description,
  and the initial Open control floor includes gate, readiness and observer.
- Added static units cover source-free/frozen descriptions, original context,
  unknown/profile-absent refusal, backing capacity, domain arithmetic, overflow
  and the unchanged control-message bound. Only pinned protoc 33.4 descriptor
  generation, direct formatting and diff checks ran; no Cargo/native/fixtures.
- Host owns the selected source-identity closure update and the fake server's
  explicit unsupported RPC stub. The new method alone activates no profile or
  product source. Reverse-control Native CR, complete sender funding and HD14/
  HD15/native acceptance remain separate open gates.
