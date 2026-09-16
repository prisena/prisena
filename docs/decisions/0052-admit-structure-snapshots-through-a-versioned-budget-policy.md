# ADR-0052: Admit structure snapshots through a versioned budget policy

> [!WARNING]
> **Host audit and process admission partially superseded by
> [ADR-0141](0141-own-inspection-sessions-in-format-workers.md).**
> Supported Open/Session limits are enforced in the Worker. Retained Account
> is a scope-labelled Worker report; the host owns no structure-resource
> reservation, independent audit or cross-Worker count/byte admission ledger.
> The historical implementation and exclusions below remain evidence of that
> baseline, not acceptance of the new model. Required completeness and fixed
> parser/projection bounds remain. The selected native lifecycle seam now
> implements Worker-local enforcement/reporting; production adapters remain
> pending.

- **Status:** Host audit/process admission partially superseded by ADR-0141 on
  2026-09-15. Accepted baseline; the centralized and frozen policy, common and
  format-specific limits, future-Open-only replacement, Session/process
  admission, and Retained Account are implemented in the working tree on
  2026-08-14 and pass the current automated gates. The complete measured
  100,000-Page/20,000-file/60-MiB acceptance fixtures, exact final
  representation-vector audit, typed multi-axis diagnostic ordering,
  loop-level deadline/parallelism acceptance, settings presentation and
  persistence, and native WKWebView acceptance remain pending.
- **Implementation follow-up:** The 2026-09-06 work below places the published
  Session ledger at process scope and connects local Parquet reads to common
  admission. The dated automated acceptance claim above remains historical.
- **Amends:** ADR-0010's missing open-Session limit, ADR-0015's independent
  Page and Offset Index limits, ADR-0023's walk-byte and admission bounds while
  preserving its unbounded-decoder residual risk, ADR-0024's retained-value
  truncation, ADR-0028's validated-prefix behaviour,
  and ADR-0050/ADR-0051's otherwise-unspecified admission envelope
- **Preserves:** complete Open-time Structure Snapshots, terminal Structure
  Availability, atomic Session publication, no eviction/refetch/spill, bounded
  WebView projection, format-native evidence, and the documented path-based
  TOCTOU limitation
- **Evidence:** `docs/research/open-time-structure-snapshot-capture-costs.md`

## Implemented boundary on 2026-08-14

The current implementation centralizes every adjustable Open capacity in one
validated `OpenBudgetPolicy`, freezes one version for an attempt, passes typed
sub-policies into the format Modules, seals one common Retained Account, and
admits that account together with the Session against independent process byte
and count limits. Replacing the policy affects later attempts only; closing a
Session releases its account. Current tests cover invalid policy replacement,
per-attempt freezing, required budget breaches with no publication,
retained-value windows, provider-path limits, process Session count, account
release, and optional Offset Index exhaustion at both the per-subject limit and
the Session-wide pool. Replacement under a concurrent attempt is argued from
the frozen policy rather than exercised by a test.

Accounting is deterministic policy accounting, not allocator or RSS
measurement. The current retained-byte audit measures serialized normalized
projections plus known retained paths, witnesses, flags, native large values,
retained optional Offset Index content, child subjects, and explicit
opaque-handle counts. Format-specific axes are
enforced inside the owning format Module, while `prisena-capture` seals the
shared retained/source-read/count vector; the runtime does not yet expose every
format axis as one exhaustive representation vector. The normative fixture,
diagnostic-order, deadline-drain, checked-boundary, and final-layout acceptance
matrix below remains accepted follow-up work rather than evidence already
claimed by the current gate.

## Implementation follow-up on 2026-09-06

Multi-Window composition had retained the admission maps inside each Window's
`Workbench`; those maps alone could not enforce this decision's aggregate
process allowance. `ProcessWorkbenchRuntime` now shares
[`ProcessSessionAdmission`](../../crates/prisena-core/src/session_admission.rs)
as well as Query serialization. Under one synchronous ledger lock, publication
checks and reserves the candidate's Session count and retained bytes against
that Open Attempt's frozen policy. Session lookup and evidence remain in each
Window's registry. The published account owns one permit, released by Session
close or Workbench drop without an asynchronous cleanup task. The existing
cancellation/publication claim still governs insertion of the Session and its
account together. This implements the existing process scope; it does not
change default limits, share evidence across Windows, or add eviction.

### Attempt-start headroom for independent local Parquet Opens

The second 2026-09-06 iteration takes one additional read-only process ledger
snapshot when an independent local Parquet Open Attempt starts. If the frozen
process Session-count allowance is already full, Open fails before source
capture. Otherwise `remaining_at_open` supplies the nonnegative difference
between that attempt's process byte allowance and the currently published byte
sum. This hint occupies no process slot or bytes: concurrent candidates can
observe the same capacity, and final atomic `admit` remains authoritative.

The hint stays frozen for the attempt and bounds required Parquet retention
alongside the format's subject limit. A concurrent close does not enlarge it.
Consequently an already-started Open can be conservatively refused even if a
different Window frees enough capacity before final publication; an explicit
new Open observes the new headroom. This accepted tradeoff avoids completing
capture that could not fit when it began, without introducing a reservation
queue or changing the final admission contract.

The scoped entry point is
[`stage_standalone_parquet_session`](../../crates/prisena-core/src/parquet_open.rs):
native-picker Open, local Explorer activation, local Open Latest, and an admitted
local Parquet table member opened as its own new Session use it. Capturing
physical children as part of a whole table does not give each child another copy
of the process headroom; those children retain their table-owned capture and
admission budgets. Remote and other-format Opens retain their existing byte
capture policies; the later common Session-count preflight below applies to them.

Published permit destruction now saturates both ledger decrements and releases
the ledger lock before a debug-only invariant check. When already unwinding it
skips that check so cleanup cannot turn an earlier panic into a double-panic
abort. This affects cleanup diagnostics, not normal admission arithmetic.

### Shared count preflight and typed local capture in the third iteration

All format builders now enter the same `begin_open_attempt_with_runtime`
Session-count preflight. It runs after request validation and the Window's
busy/terminal-request checks, before a format capture is started. A full process
therefore refuses a new Parquet, ORC, Avro, CSV, Paimon, Iceberg, Delta or Hudi
Open without first completing that target's capture; prepared remote Opens use
the same gate. This does not replace source authorization or Workspace
recognition that precedes the Open lifecycle.

Only `LocalParquetOpenAttempt` retains the returned byte-headroom value. This
private concrete type is required by `stage_standalone_parquet_session`; the
generic `OpenAttempt` has no optional headroom field and cannot be passed to
that seam accidentally. The typed attempt converts back to the common attempt
for publication and terminal cleanup. Whole-table children and remote or
non-Parquet capture do not receive a standalone copy of the byte hint. Both
process axes are still checked atomically at final publication.

The controlled local Parquet lane now admits each actual `Read` before it
begins through [`parquet_open.rs`](../../crates/prisena-core/src/parquet_open.rs)
and the leaf's [`CaptureFile`](../../crates/prisena-parquet/src/capture.rs).
The common ledger reserves the requested byte count before the read and
`finish_metadata_source_read` returns the unused part when the read completes.
Short reads retain only delivered bytes, and a failed read returns its entire
reservation; completion remains callable after cancellation. While a read is
pending its requested bytes occupy the allowance. After drain the settled
counter and the subject's independent observation both count delivered bytes,
preserving the source-read semantics below. Core does not charge the subject's
observation again after capture.

Local Page-header capture now reads a stack prefix of at most 64 bytes, then
continues the same decoder through the remaining bounded source if needed.
The fourth iteration wraps that continuation in a 256-byte `BufReader`, with
`Take` inside the buffer so prefetch cannot exceed the source end or header cap.
All bytes delivered by that read-ahead count toward metadata-source reads,
including any Page payload or following header inside the Column Chunk. Parser
consumption determines the retained `headerBytes`; it cannot be substituted for
delivered source bytes in this account. Read-ahead stays inside both the source
end and header cap, but it can use more source budget than byte-at-a-time header
reads. The prior measurement's delivered-byte total is historical, not a fixed
expected value for this implementation.

Before required Row Group, Column Chunk and Page records enter their vectors,
local capture applies a serialized-record lower bound against the subject
allowance. Complete final accounting still includes container overhead and the
other retained owners, using a streaming counting sink rather than a temporary
arena-sized JSON buffer. A record can already have allocated its own strings
before this check, and dependency decode allocations remain outside an exact
allocation ledger. These guards do not establish a hard working-memory, RSS,
or syscall-duration bound.

Focused cross-Window regressions are in
[`process_admission.rs`](../../crates/prisena-core/tests/process_admission.rs).
This note records implementation and test locations, not new passing results;
the normative representation, diagnostic-order, deadline/parallelism and native
acceptance matrix remains separately required.

## Context

ADR-0050 requires every successful Open to publish a complete structural
outcome, and ADR-0051 retains that outcome in normalized immutable arenas until
the Session's final close. That moves physical Page and active Paimon-child work
to Open and makes native snapshot residency a deliberate product cost.

The pre-decision implementation had only independent local bounds: 100,000 Pages
per Column Chunk, 16 MiB of optional Offset Index data, 20,000 Paimon Manifest
Entries, and 64 MiB of files visited by the Paimon walk. It had no aggregate
snapshot-byte allowance, process allowance, or Session-count admission. Those
independent values do not form a safe envelope. Their allowed cross-product can
describe billions of Page records, while exceeding a Paimon walk bound then
published a validated prefix that the complete-snapshot contract forbids.

The measurement spike established three independent cost axes. In the measured
pre-normalization representation, 100,000 Pages retained 31.35 MiB, 20,000
small active Paimon files retained 111.80 MiB, and one 60 MiB embedded index
retained 120.03 MiB with a 186.04 MiB sampled peak. The spike predates the
implemented ADR-0051 arenas, so these figures cannot honestly become an RSS or
final-layout guarantee. They support conservative limits over the current
representation-accounted resource vector, followed by the still-required
fixed-layout measurement of the implemented representation.

The capacity values also need to be adjustable later without turning a settings
panel into a new format interface or letting it bypass parser safety. Therefore
the numbers below are one versioned default policy, not scattered semantic
constants.

## Decision

### Freeze one typed policy per Open Attempt

`prisena-core` owns one typed **Open Budget Policy** composed from lifecycle,
Parquet, Paimon, and process-admission sub-policies. The default profile below is
defined once. Format Modules receive only their typed sub-policy and cannot read
shell state or invent new axes from user input.

An Open Attempt freezes the complete policy and its version before
`bindingRevision`. Progress, terminal diagnostics, and a successful Retained
Account identify that version. Replacing the process policy affects only Open
Attempts started afterward:

- an active attempt completes or fails under the policy it froze;
- an existing Session keeps its Retained Account and is never resized or
  evicted;
- lowering a process limit below current usage blocks later Open Attempts until
  enough Sessions close; and
- each new attempt compares aggregate existing accounts plus its candidate
  against that attempt's frozen process policy at publication.

Policy validation requires positive checked integers and these relationships:

```text
Parquet-subject retained bytes <= Session retained bytes
Session retained bytes         <= process retained bytes
Session retained bytes         <= Open accounted high-water bytes
1 <= blocking-task permits     <= 32
1 <= open-subject permits      <= 32
```

An invalid replacement is rejected atomically and leaves the prior policy
active. No capture begins under an invalid policy.

This route adds the typed policy, validation, default-profile injection, and
policy-version freezing. It does not add a settings command, settings panel, or
persistence. A future settings panel must use this same validator. Persistence
still requires the repository's deferred settings-persistence decision.

### Use one conservative default envelope

All byte values below use binary units: one KiB is 1,024 bytes, one MiB is
1,048,576 bytes, and one GiB is 1,073,741,824 bytes.

| Axis | Default | Meaning |
| --- | ---: | --- |
| Parquet subject retained bytes | 192 MiB | Maximum audited retained representation for one standalone or Paimon-child Parquet subject |
| Session retained bytes | 256 MiB | Maximum final Retained Account for one Inspection Session |
| Open accounted high-water bytes | 512 MiB | Maximum simultaneous candidate-retained reservation plus observable transient decode/work reservation |
| Open metadata source-read bytes | 512 MiB | Maximum cumulative metadata bytes actually delivered from local subjects to capture decoders |
| Process retained bytes | 1 GiB | Maximum sum of published Session Retained Accounts |
| Published Sessions | 32 | Maximum Sessions in the native registry |
| Capture deadline | 60 seconds | Cooperative deadline from entry into `bindingRevision` through admission |
| Blocking-task permits | 4 | Default shared blocking-work concurrency for one Open Attempt |
| Open-subject permits | 4 | Default maximum simultaneously open file subjects for one Open Attempt |

The Open accounted high-water is a joint constraint, not 512 MiB of transient
work in addition to an uncounted candidate. A process at its full 1 GiB retained
allowance may temporarily coexist with one attempt using up to the 512 MiB Open
high-water; the process retained limit intentionally governs published
snapshots, not that transient overlap. None of these values claims to bound
allocator overhead, dependency-global state, operating-system cache, WebView
memory, DataFusion execution memory, or process RSS.

Metadata source-read bytes count bytes actually returned to footer, Snapshot,
Schema, Manifest, Offset Index, and Page-header capture. Stat calls and seeks
do not charge the target file's whole length, and row payload bytes not read by
structure capture do not count. Buffered over-read performed for metadata does
count because the source delivered those bytes. The counter is cumulative,
whereas accounted high-water measures simultaneously live reservations.

The 60-second deadline starts after native target selection, when revision
binding begins. Capture checkpoints the deadline between bounded units of work.
On expiry it stops scheduling and drains every worker and open subject before
returning. Picker time and cancellation drain time are not part of the 60
seconds, so this is not a promise to kill an uninterruptible local filesystem or
dependency call at exactly the deadline.

### Apply a complete Parquet-subject budget

Every standalone Parquet target and every unique active Parquet child of a
Paimon Session uses these defaults in addition to the shared byte envelope:

| Axis per Parquet subject | Default |
| --- | ---: |
| Footer bytes | 64 MiB |
| Schema fields | 8,192 |
| Row Groups | 16,384 |
| Column Chunks | 262,144 |
| Physical Pages across all inline Column Chunks | 500,000 |
| One decoded Page header | 64 KiB |
| Optional Offset Index bytes | 16 MiB |

`Schema fields` counts every non-root schema node retained by the normalized
Parquet arena. Row Groups, Column Chunks, and Pages count complete retained
records including terminal Page-collection dispositions; a Page collection
that is unavailable does not invent records for Pages whose headers could not
be decoded.

The old 100,000-Page limit on each Column Chunk is removed. A single Column
Chunk may use the subject's aggregate 500,000-Page allowance, while all chunks
together remain constrained by that same count, 192 MiB subject retention, 256
MiB Session retention, the 512 MiB Open high-water, source-read bytes, and the
deadline. Exceeding any required axis refuses the entire Open instead of
publishing a truncated Page inventory.

The 64 KiB Page-header value is a validated Open Budget field frozen for an
attempt, matching the owner's requirement that capture values be adjustable by
a future panel rather than duplicated in scanners. The maximum 500 records per
structure projection remains a fixed IPC protocol rule. A format failure under
the selected Page-header guard uses ADR-0050's terminal Structure Availability
rules; policy replacement affects only later Opens and never creates an
unbounded response.

### Keep Offset Index explicitly optional

Offset Index content remains optional evidence because physical Page inventory
does not require every Offset Index to be retained. Its default allowance is 16
MiB per Parquet subject and 64 MiB across one Session. Paimon allocates the
Session-wide optional pool in stable active-identity order; a standalone
Parquet Session has only one subject and therefore reaches the per-subject limit
first.

Required closure has priority over optional Offset Index evidence. Capture
reserves optional content only when it fits the subject allowance, the remaining
Session-wide optional pool, and the remaining general retained/high-water
budgets. Otherwise it retains a small terminal `notRetained` disposition with
the declared size and limiting axis. Optional exhaustion never rejects an Open
and never allows an earlier optional allocation to crowd out required evidence.

The per-subject and Session-wide Offset Index allowances are adjustable policy
fields. The fact that this evidence is optional and becomes `notRetained`,
rather than a partial or failed Session, is not adjustable.

### Apply a complete Paimon-Session budget

A Paimon Session uses the shared 256 MiB retained and 512 MiB Open high-water
allowances, the per-child Parquet limits above, and these table-wide defaults:

| Axis per Paimon Session | Default |
| --- | ---: |
| Raw selected Snapshot JSON | 8 MiB |
| Raw exact Schema JSON | 8 MiB |
| One encoded Paimon Manifest Artifact | 64 MiB |
| All encoded Paimon Manifest Artifacts | 128 MiB |
| Manifest Occurrences | 8,192 |
| Paimon Manifest Artifacts | 8,192 |
| Manifest Entry Occurrences | 20,000 |
| Paimon Data File Identities | 20,000 |
| Unique active files | 20,000 |
| File References | 20,000 |
| Witnessed subjects | 32,768 |
| Provider-readable paths | 32,768 |
| Complete retained large text/binary value bytes | 64 MiB |
| One Retained Value projection window | 64 KiB |
| Row Groups across all active Parquet children | 65,536 |
| Column Chunks across all active Parquet children | 262,144 |
| Physical Pages across all active Parquet children | 500,000 |
| Optional Offset Index bytes across all children | 64 MiB |
| Opaque pinned-query handles | 1 |

Manifest Occurrences and Manifest Entry Occurrences retain every occurrence,
including duplicate, inactive, rejected, and conflicting evidence, within the
complete normalized graph. The identity and File Reference counts apply after
format-native merging. Repeated occurrences charge their shared Manifest
Artifact, Data File Identity, File Reference, child arena, and large immutable
payload only once at the unique owner.

Snapshot and Schema raw bytes are required evidence. A root above its limit
refuses Open; it is never silently truncated. One encoded Manifest Artifact
must fit both its 64 MiB local bound and the 128 MiB table aggregate. Encoded
artifact bytes also charge the Open metadata source-read counter. Decoded
records, strings, and binary values charge their count, retained-value, subject,
Session, and high-water axes rather than relying on compressed input size.

The policy does not pretend that a reservation can intercept allocations hidden
inside the adopted Paimon 0.3 decoder. Its Avro decompression and declared-count
preallocation remain capable of allocating before Prisena can audit decoded
records. Encoded, source-read, retained, and final seal limits prevent an
oversized result from publishing, but do not by themselves prove a hard peak
memory bound for hostile compressed input. A release claim still requires a
proven bounded decode path; until then ADR-0023's denial-of-service exposure
remains an explicit prototype limitation.

The 64 MiB retained-large-value pool includes complete shared text and binary
payloads such as embedded indexes and statistics whose ordinary DTO uses a
bounded preview and Retained Value Reference. One retained-value projection
defaults to a 64 KiB byte window with total length and effective offset. The
window is stored in the frozen Session policy, so a future panel can adjust it
for later Opens; the frontend sends zero to request that native default instead
of hard-coding it. Projection remains bounded and performs zero source I/O.

The existing 20,000-entry behaviour changes from “publish a validated prefix
and disable Query” to “capture all required occurrences or refuse Open.” The
old 64 MiB walk-file limit is replaced by the required root/artifact limits,
the 128 MiB encoded-artifact aggregate, the 512 MiB actual metadata-read
counter, and decoded representation budgets. No successful Session is labelled
validated-through-N, and no incomplete active set can mint a usable File
Reference.

Missing, corrupt, rejected, inactive, conflicting, ORC, Avro, and partitioned
children keep ADR-0050 and ADR-0051's terminal Structure Availability rules.
Those format outcomes are not budget prefixes. A required root, graph,
coherence, or capacity failure still refuses the whole Session.

### Audit all retained Session-owned state

The Retained Account independently recomputes and charges:

- immutable format arenas and complete raw evidence;
- each fixed record and boxed-slice payload;
- strings and binary values once at their unique owner;
- opaque-reference registries;
- canonical live-read paths, Revision Witnesses, and Live Read Availability
  state required after publication; and
- terminal Structure Availability records, including `notRetained` evidence.

Allocator headers, allocator fragmentation, operating-system page cache,
WebView state, immutable Run snapshots, Preview and Page Detail results, and
DataFusion execution allocations are outside this structure account. The
pinned Paimon `Table` is charged as exactly one opaque pinned-query handle, not
assigned a fabricated byte size. A future dependency that requires several
opaque handles must add an explicit policy axis rather than hiding them.

Capture reserves before retention, rolls back discarded branches, and uses
checked arithmetic regardless of configured values. Seal recomputes the final
resource vector from the frozen target and rejects any reservation/audit
mismatch. The Retained Account enters the registry in the same atomic
publication operation as its Session. It remains until the final File or Run
Tab reference closes, then leaves process accounting with that Session.

### Admit against current accounts without eviction

At the Session Publication Point, under the registry accounting lock, core
checks in order that:

1. the audited candidate is within its 256 MiB default Session allowance;
2. existing Retained Accounts plus the candidate are within the attempt's 1 GiB
   default process allowance; and
3. the published Session count plus one is within the attempt's default count
   of 32.

The numeric values in that list come from the attempt's frozen policy. Existing
Sessions may therefore block a new Open. Prisena does not evict, close, spill,
refetch, share across Sessions, or silently increase a policy to make room. The
typed admission error tells the user that closing an existing Session can free
capacity. Failure or cancellation drops the candidate, reservations, pinned
handle, references, and evidence without a registry entry; existing Sessions
remain unchanged.

Session count and retained bytes are independent. Thirty-two tiny Sessions may
reach the count first, while four 256 MiB Sessions may reach the default byte
allowance first. A fifth Session whose candidate needs only a small account may
still fit bytes, and a thirty-third may fail count even when almost no retained
bytes are used. File and Run Tabs do not each add another structure account;
they only keep the owning Session alive.

### Select failures and diagnostics deterministically

When independent conditions coexist, the terminal result uses this precedence:

1. an accepted user cancellation;
2. Revision Witness, root binding, format identity, or closure-coherence
   failure;
3. capture capacity or cooperative deadline failure; and
4. final process retained-byte or Session-count admission failure.

Final root validation still runs after a candidate has recorded a capacity
breach when it can do so safely, so root drift is not hidden behind admission.
Cancellation that has already won makes the candidate permanently
non-publishable and remains the terminal outcome after drain.

Concurrent task completion cannot choose a different capacity error. Capture
records bounded breach facts and selects the primary breach by stable subject
ordinal, then this fixed axis order:

```text
required encoded bytes
Schema fields
Row Groups
Column Chunks
physical Pages
Manifest Occurrences
Paimon Manifest Artifacts
Manifest Entry Occurrences
Paimon Data File Identities
active files
File References
witnessed subjects
provider-readable paths
retained large-value bytes
Parquet-subject retained bytes
Session retained bytes
Open metadata source-read bytes
Open accounted high-water bytes
capture deadline
```

Checked-arithmetic failure is a non-configurable safety failure and does not
wrap into a smaller observed value. Optional Offset Index exhaustion is absent
from this required-breach ordering because it produces `notRetained` evidence.

A typed capture or deadline diagnostic carries:

```text
code
policyVersion
phase
scope
axis
observed
attempted
limit
unit
```

It may carry at most eight secondary breaches in the same deterministic order.
It names an opaque scope or stable structural ordinal and does not expose a
complete canonical path. A process-admission diagnostic additionally carries
`retainedUsed`, `candidateRetained`, and `sessionCount`; its byte and count
limits remain distinguishable. Progress and terminal diagnostics never claim
that representation-accounted bytes are RSS.

## Implementation and acceptance

The complete acceptance gate must remeasure the final ADR-0051 normalized
arenas against the fixed-layout representation audit below. The exact
representation-accounted vector is normative; allocator/RSS sampling remains
diagnostic. A more compact final representation does not automatically loosen
defaults, and a representation that exceeds them does not silently raise the
policy. Either the implementation fits or a new product decision changes the
default profile.

In addition to ADR-0050 and ADR-0051's acceptance, tests must prove:

- the measured 100,000-Page fixture opens under the default profile;
- the measured 20,000-small-active-file Paimon fixture opens completely under
  the default profile;
- the 60 MiB embedded-index fixture retains the value once, remains below the
  default Session and Open high-water budgets, and projects it only through
  bounded retained-value windows;
- 500,001 aggregate Pages fail the correct subject or Paimon-session axis with
  no Session registration;
- required evidence cannot be displaced by optional Offset Index data and
  optional exhaustion produces stable `notRetained` outcomes;
- four maximum-size Retained Accounts can consume the default 1 GiB process
  allowance, a further byte-consuming candidate is rejected, 32 tiny Sessions
  reach the independent count limit, and closing one atomically frees its
  account;
- lowering a policy below current use preserves old Sessions and blocks only
  later Open Attempts;
- a policy replacement during capture does not change that attempt's limits or
  diagnostic version;
- deadline expiry stops scheduling, drains workers, and publishes nothing;
- the same concurrent breaches choose the same primary and secondary
  diagnostics under varied task completion order; and
- every default and adjusted-policy boundary uses checked arithmetic, exact
  units, complete closure, and independent seal audit.

Tests and non-shell consumers construct a Workbench with an injected policy.
The maintained Tauri application initially constructs it with the centralized
default. Adding the future panel is a separate presentation and persistence
slice, not a reason to duplicate numeric constants in Tauri, React, or either
format Module.

## Consequences

The conservative envelope is derived from ordinary and adversarial
measurements, while its joint count, representation, read, time, and process
admission prevents an unsafe cross-product. The complete final-representation
fixture matrix above is still required before claiming that every measured
adversarial axis fits the implemented arena. Successful admitted Sessions keep
all supported structure navigable without later source I/O and the native
registry is bounded by independent process byte and Session-count admission.

The defaults are intentionally conservative and can reject a large but valid
local target. The user must close Sessions or, after a future settings surface
exists, deliberately choose a larger validated policy. Raising a capacity
policy accepts greater memory and latency exposure but never relaxes parser
safety, bounded WebView transfer, containment, revision consistency, or atomic
publication.

This is still a prototype limit, not a production resource manager. Accounted
bytes do not cover the whole process, the deadline cannot preempt an
uninterruptible filesystem operation, the local path witness retains its
documented TOCTOU limitations, and Query has separate resource-control debt.

## Alternatives considered

### Keep independent hard-coded format limits

Rejected because they permit an unsafe cross-product, cannot bound the process,
and would force a future settings panel to reach into multiple Modules.

### Use measured RSS or a percentage of physical memory

Rejected because RSS includes allocator, dependency, cache, WebView, and timing
effects that the snapshot contract neither owns nor reproduces. Automatic
hardware scaling would also make the same target open on one machine and fail
on another without an explicit policy change.

### Publish a prefix when a target exceeds a budget

Rejected because a prefix cannot satisfy the Open-time Structure Snapshot
closure, cannot safely resolve a Paimon active set, and recreates the
navigation-time uncertainty this route removes.

### Evict, spill, refetch, or share snapshots across Sessions

Rejected for this slice because each choice adds persistence or cache lifetime,
cross-Revision ownership, and new failure semantics. The accepted model keeps
one Session's complete account until final close.

### Fail Open when optional Offset Index data exceeds its pool

Rejected because Offset Index contents are explicitly optional structure
evidence. A stable `notRetained` disposition preserves the complete required
closure without allowing optional bytes to consume required capacity.
