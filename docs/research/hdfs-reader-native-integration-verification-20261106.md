# HDFS Reader native source integration — verification in progress

This record distinguishes implemented source components from the unfinished
application Reader. It does not accept an HDFS Source, Some profile, complete
native account-zero, distribution or default product activation. PR #986 remains
a draft. P2 #988 and the sole Browser path #987 are separately merged and retain
their own verification records.

The source checkpoint is `0b66706f6e2f29e20df729f9d575e6b927e0400e`.
It selects the already accepted Bytes 1.12.1, HTTP 1.4.2, h2 0.4.15,
Hyper 1.11.0 and Tonic 0.14.6 source patches at unchanged versions. All five
complete archive/file/mode/exact-patch verifiers pass. The h2 published archive
omits its HPACK fixtures; the 418 added fixture files are bound to exact upstream
commit `21211d065f8acd96827414020b5f53b63653f406` and Git tree
`a015651742269d2749a97d52499797c434c20abe`, with every blob and mode checked.
The provenance is retained beside the independent source tests.

## Completed component checks

| Component | Actual result and scope |
| --- | --- |
| HTTP | 132 library, 7 native, 7 tagged-header, 35 HeaderMap, 1 fuzz, 8 status and 228 documentation tests pass; primary implementation strict check passes at the existing API floor. Real fresh compiled before-payment and early-credit mutants fail. The original std-only no-default compile error is preserved, not reported as a supported no-std mode. |
| h2 | 437 source tests pass, one original test remains ignored. Native HPACK/never-index/original-table isolation checks and primary strict check pass. All missing upstream fixtures were installed and retested; their earlier missing-file failures were not suppressed. |
| Connection origin | Four h2 public checks and three actual Tonic forwarding checks pass. Tokens refer to the existing actual h2 connection; equal epoch/stream numbers on another connection fail. Channel capture adds no HTTP request. |
| Tonic | 79 library and 125 documentation tests pass; seven original documentation tests remain ignored. Primary strict check passes. Native raw unary uses the existing RPC and retains its exact paid encoded bytes. |
| Current/control components | Original current, pending-node, ledger and Host/Core physical-free tests pass in their recorded cohorts. These do not qualify the still-disconnected production base importer. |
| Native cancellation candidate | Four actual allocator/lifecycle/wakeup checks pass; ordinary and native primary checks/strict checks pass. Two fresh-source compiled mutants fail for premature credit and missed wakeup. The ordinary token/child tree is unchanged. The original cancelled-preparation negative case still passes without weakening its assertion. |
| Version-2 pregrant candidate | Five codec/ordinal tests pass, including more than 64 sequential ordinal admissions, gaps, stale/zero values and exhaustion. Four actual Host preparation tests pass for full-tuple 144/512-byte demultiplexing, replay/refusal, cancellation and real Arc/loan-Box free ordering. Production Worker registry/Submit integration remains pending. |

The Tokio 1.53.1/native Notify, tokio-util 0.7.19 and four native UI source
candidates are tested in isolated source/build cohorts. At this checkpoint they
are **not selected by the application's root dependency patches**. The temporary
validation source combines current candidates for real cross-module compilation;
it is not the application's native acceptance source.

## Public native UI boundary

The owner explicitly accepted [ADR-0267](../decisions/0267-bound-development-native-ui-through-public-apis.md).
The original strict CFAllocator test remains failed evidence: internal CFURL
strings and runtime metadata bypassed its allocator. An initial implementation
also caused a real NSHTTPURLResponse crash when a later Foundation copy received
NULL from a finite custom allocator outside its construction phase. That failure
is preserved; it was not classified as an allowed framework residual.

The repaired source uses public copying metadata APIs with the system allocator,
while actual response bytes remain paid, immutable and NoCopy. A deallocate-only
byte context holds their original owner through native aliases. A fresh native
probe passes the actual NSData pointer/length, delayed native retain, controlled
physical-free ordering and last-owner checks. The two actual callback adoption/
refusal tests pass separately.

An allocation observer records every observed request. In the separate clean
measurement window, only test autorelease-pool bookkeeping and the observer's
own TLS are initialized before observation; no Foundation classes or CF values
are warmed. Pool drain stays inside observation and the C observer is unchanged.
The run records 127 requests: all 13 controlled requests physically retire;
114 first allocation paths are system metadata/runtime internals (CF 25,
Objective-C 56, C++ ABI 2, CFNetwork 1, Swift 5 and ICU 25). No outside Rust
allocator path remains in that window. This is controlled-subset evidence only,
not a framework heap/RSS or complete account-zero assertion. The original larger
window, original strict failure and crash evidence are also preserved.

## Remaining application gates

The one admitted original pre-Job must flow through the actual Worker registry,
144-byte ordinal pre-read, typed 512-byte base binding and authenticated Submit
without another import/account/token. The base requires a real aggregate
predebit and independent compiled structural profile, with physical outside
keepers. Current error/early native registration and the single existing paid
blocking runner must be connected and tested. Missing production gates remain
closed; no received amounts, response echoes or codec results create payment.

After source/caller closure, the exact selected application source must pass
all affected Rust/frontend/generated/source checks, fresh paired Reader native
qualification, isolation, the 15 mutation/barrier cases and required measurements,
then independent review. The owner's actual Sleep/Wake test is skipped. The
owner declined a fresh vault-lock test; its separate HD-7 gate is not passed or
waived by the Reader work.

Detailed local compile/artifact/binary/source hashes and logs are retained in
`/private/tmp/prisena-storage-completion/`. They are supporting run evidence;
passing component records do not authorize the still-unfinished application
Reader or a merge.

## Runtime build-integration follow-up

[ADR-0273](../decisions/0273-select-inventoried-runtime-cancellation-sources.md)
subsequently selects the two existing-version runtime sources in the actual root
workspace. Locked metadata proves exactly two source/checksum removals, with
all versions, dependency edges and package count unchanged relative to the
pre-pin working graph. The existing raw sender/current bridge also adds the
already-resolved direct Host tonic-prost and Runtime Bytes dependencies. Root
Contract 117 tests, Host/Core/Runtime all-target checks and formatting pass.
The actual repository-path independent Tokio 5 and native cancellation 4 tests
pass, together with ordinary/native primary strict checks for both libraries.
Check-only same-package aliases were canonicalized with matching source paths;
normalization preserves unrelated registry identities. All seven source
archive/patch/mode/inventory verifiers pass. These build/component results do
not qualify the still-unconnected persistent mixed slots, caller profiles or
paired native Reader workflow.

## Caller validation follow-up, 2026-11-06

These later results belong to the temporary combined source-validation tree,
not to a completed application source commit. The actual application root still
selects the seven previously inventoried transport/runtime sources; the new
Tower and four native UI sources have not been adopted by the root patches.
The Reader qualification remains closed and PR #986 remains a draft.

The actual h2 source now carries a dedicated current-owned PING/PONG value,
prepaid selector staging, original-bound ACK handling and the existing single
source wake slot. Its complete source suite passes 447 tests, with one original
ignored test unchanged. Ten public source tests pass, including partial reads
across Pending, same-owned-value ACK, known-ended discard without a constructor,
unknown refusal without a constructor, actual source-origin identity and the
original writer. A separate regression passes for unfinished HEADERS followed
by PING: rejection occurs after the 24-byte preface and two nine-byte prefixes,
before the eight opaque bytes are read. These are finite source fixtures, not
application original-budget or native Reader qualification.

The Host caller now derives three distinct selectors from its same frozen
144-byte metadata, 512-byte base Prepare and 1024-byte current prelude. It
uses the actual existing h2 source instead of a generic Tonic request. An
independent source-family check precedes the original task's allocation/IPC
charges. The six existing preparation tests and the new source-family refusal
test pass. Core/Host/Runtime/native-shell all-target compilation passes for
the caller before the later family-fence change. Worker receipt/adoption,
the true paired funding workflow and the final combined strict checks still
require verification. The SDK's eight session-admission tests pass, including
actual index Box free before credit, last-alias retention, generation mismatch,
130 sequential cells and refusal under the same original cap.

The true Core/Host financial pair exposed an ordinary dual-lane handshake race:
a temporary failure to acquire the existing BindingState mutex was returned
as an identity failure and rejected an ordinary response frame. The captured
whole-pair failure and repeated cached-binary failures are retained. A
deterministic regression against the actual old resolver fails at its intended
assertion in 0.02 seconds. The production mutex/lock-order and physical-owner
repair, green regression and whole-pair rerun remain pending; a later successful
retry alone cannot close this defect. Two test-input errors were separately
corrected: a 30-second fixture deadline exceeded the unchanged 15-second
operation cap, and an unused Host-only negative case incorrectly demanded
Worker-reap debt when no Worker lease, metadata or replay storage had been
issued. Its replacement requires exact return to the physical baseline; the
positive issued-lease case still requires retained debt until real process reap.

The native development component also exposed a known-refusal cleanup defect.
A budget refusal before the CF Info/allocator constructor was incorrectly
treated as unknown destruction. Sol's repair and the unchanged physical-free
observer pass in fresh processes: all five controlled allocations retire on
known refusal, and all seven retire after the last retained native string alias
on the positive path. The actual public late-copy operation remains non-null.
The logs contain 4,590 and 2,076 complete allocation records, without dropped
records. A fresh unknown callback-panic run still retains all seven actual
allocations and their original debt (8,672 live bytes and 8,192 IPC bytes),
with the original poisoned and the owner retained. The earlier timeout/failure
records remain available. These results do not qualify full Channel adoption,
event delivery, End, Reader isolation or framework heap/RSS.

The actual native counter's four source tests and four tests against the
selected Tauri JavaScript bundle pass. The dependent-package compile check is
not a run of Tauri's two new internal Channel unit tests: Cargo refused that
non-workspace dependency's development tests. An attempted separate test
manifest also lacks inactive upstream optional dependencies in the offline
cache. Those two tests remain unrun; no stub or mirrored Channel implementation
was substituted. The complete early original-task grant, captured Channel
ownership, event/terminal/End path and paid Release entry remain in progress.

Detailed receipts are retained under `/private/tmp/prisena-storage-completion/`,
including `reader280-ping-whole-source-tests-r1-20261106-status.json`,
`reader280-ping-public-wholewire-tests-r1-20261106-status.json`,
`reader280-ping-continuation-before-copy-r1-20261106-status.json`,
`reader279-native-known-cf-refusal-physical-audit-r2.json`, and
`reader280-native-unknown-after-knownfix-physical-audit.json`. The actual
application migration, complete source inventories/patches/locked graph,
affected automated gates, native Reader/isolation/mutation/performance workflow
and final independent reviews still precede any merge.

## Combined-source financial and native component follow-up

The temporary combined validation tree now binds the four native UI dependency
paths to the current native candidate. Full locked metadata shows no package,
version, checksum or dependency-edge change; even the lockfile bytes are
unchanged. This is temporary source validation, not selection of those four
paths in the actual Git root or native Reader acceptance.

The ordinary dual-lane handshake regression now passes against the repaired
production resolver with its original failure assertion unchanged. A separate
physical oracle captures the real controller Box and the selected macOS Mutex
backend during its first ordinary lock. The original budget returns only after
both actual System frees and the final SharedState alias. The Core original
current-source regression also passes with exact source families, wrong-IPC
refusal without debit, the actual Scope keeper free, the original live baseline
and both original/aggregate accounting-fault flags clear. Its earlier final
boolean expectation confused `control_gone` with a fault: the corrected test
requires false before keeper retirement and true after the real physical free.

The actual same-process financial caller now passes all four isolated child
cases and its parent: positive, foreign original, pressure and the full wire
case. The wire case uses the genuine Core operation and same Permit, an owned
metadata descriptor, the real 144-byte transfer, original-bound first PING/ACK
and metadata readiness, the actual Core Worker partition lease, then the
512-byte preparation, second PING/ACK and correlated sealed Unavailable. It
never creates a readable Source or a submittable Job. Four real original prior
reservations pay the Worker metadata, cancellation, bootstrap live and IPC
shares before the Host owner/transfer. The ordinary sole JobChannel observer
is initialized on the existing connection before any HDFS original/adoption,
using the existing role and IO, without a fabricated Submit.

These cases execute the unchanged repository test body through a lightweight
source-backed test wrapper linked to the actual Core/Host/Runtime. It removes
unrelated format-engine rebuilding and changes no dependency versions or
production source. Final actual Worker/application artifact qualification is
still separate. On a deliberately unknown direct Host-root Drop without a
real Worker-process reap, the test requires retained debt and a latched fault;
before that Drop, all cases require no fault. Known unused negative cases
require exact return to their physical baseline without a fault. Neither
thread join nor a same-process fixture supplies a reap fact.

The actual WebKit/Wry Channel Source component passes seven fresh-process
scenarios with complete strict allocation records: normal Submitted/End, a
retained native alias, before-ACK Drop, known unused prefix refusal, foreign
precommit input, adopted known cleanup and unknown callback panic. Normal,
retained-alias and before-ACK cases each physically free all 36 controlled
requests before credit. The before-ACK case performs zero Job checks, invents
no Job identifier, emits no Submitted and closes at End index zero. Known
unused and foreign-precommit cases keep reservation rollback distinct from
adoption. Adopted known cleanup frees 35 real controlled allocations. Unknown
callback failure retains 26 actual allocations totalling 3,843 live bytes and
512 IPC bytes, preserves its scope and poisons the original; it does not
report a clean zero. The retained alias remains usable by the public late-copy
operation after Source-scope retirement and holds its independent original
body until the last native alias. These are source component fixtures, not an
actual Tauri Channel/application or Reader result.

The derived adoption observer preserves the old allocation, free-completion
and credit functions byte for byte. Its new entry can bind only an exactly
observed, unique, still-live ordinary allocation; unseen, inactive, freed,
ambiguous, duplicated, wrong-size and overflow inputs refuse. Deliberate early
credit fails and credit after actual System free succeeds. The adoption adapter
aborts on a refused identity instead of treating the old unused-ticket sentinel
as a successful adoption. Original observer sources, binaries and failed run
records remain intact. Two direct tests of the actual Wry public body also
pass: unique sealing closes future construction without returning existing
loans, and shared sealing failure preserves the same payer, owner and loans.
They do not test the separate Runtime copy of that body.

The actual Core/native-shell caller and the true prepaid Channel constructor
compile together against the candidate. Temporary stack owners, the Channel
header, callback Boxes, independent label buffers, counter and native Source
controls are paid before their new construction. The managed route remains
closed. Source inspection found that Tauri macro argument decoding is async;
a malformed argument could otherwise drop a bare, not-yet-funded native Binding
on a background thread. The in-progress correction borrows native input only
on the existing UI stack, reserves the same genuine original task, constructs
the paid Channel before minting its Binding and passes only that prepared
Channel across async decoding. All-event/watch ownership, Progress/terminal
semantics, the paid Release entry, this malformed-input failure path and actual
Tauri native constructor verification remain required before activation.

The eight whole Reader qualification gates remain closed. Hyper dispatch and
its existing FIFO, deeper Frame-buffer/error ownership, the selected `want`
control, final source inventories/pins/locked graph, the full automated matrix,
actual Reader isolation/mutation/performance workflow and independent review
still precede a ready PR or merge. The real Sleep/Wake step remains owner-skipped;
the declined fresh vault Lock remains unrun and unwaived.


## Actual native macro failure and source regression follow-up, 2026-11-07

The actual selected Tauri command macro and prepaid Channel now pass two fresh
native component cases: malformed argument decoding before command entry, and
an entered async command returning an error before Submit. Each receives the
real rejected Promise and End at index zero, performs no Job lookup, drops the
same prepared Channel scope, and reaches zero controlled live/IPC debt without
poison. Independent complete System traces contain 2,386 and 2,479 observed
requests respectively; all 36 controlled heap requests in each case reach their
actual completed frees before credit. This fixture uses an explicit synthetic
original for component observation. It does not qualify the production Core
original task, full owned input/async/JobHub storage, all events, or Reader Open.

The original failed records are retained. The initial first-size FIFO observer
misassociated three distinct same-size allocations whose payment and constructor
orders differed. A separate default-off `native-reader-test-oracle` feature
binds each existing paid loan to its actual constructor pointer and Layout;
it creates no payer and changes no ownership or product default. Its derived C
observer preserves the entire previous observer as a byte-identical prefix.
Real same-size interleaving, construction before payment, wrong size/thread,
duplicate/freed pointer and early-credit negatives all pass independently.
Logical inline spans are recorded separately and provide no System-free claim.
A second failed run exposed a fixture exit loop: repeated exit requests created
more exit events. A one-shot request fixes that fixture while retaining every
cleanup assertion. Both successful native runs use that exact correction.

The actual default application target compiles with the diagnostic feature off;
the isolated fixture builds with it explicitly on. No native credentials were
entered, changed or locked during these cases. The owner's skipped Sleep/Wake
step and declined fresh vault Lock remain unchanged.

Actual selected-source regressions also pass: Tower's 37 library tests include
a genuinely reused allocation address and delayed old free notification, with
generation and actual Layout checks; its 11 ordinary Buffer tests still pass.
Two Hyper source tests verify prepayment, exact callback ownership and physical
Envelope Box free before credit, including refusal before construction. The
original ordinary non-Send Body signature is compiled, with its compile-only
test still ignored. The actual Core/Host financial path now passes 14 isolated
child cases and its parent, including original expiry and an actual truncated
metadata descriptor read. These are scoped source/financial results; the full
Reader qualification gates remain closed pending the remaining actual callers,
source owners, final artifact, native workflow and independent reviews.


## Bound Reader completion and stable source matrix, 2026-11-07

The actual ReaderGate now validates one decoded Host completion receipt against
its own actual account and complete imported grant, then consumes a private
bound token once. The source-backed Runtime cases traverse actual AF_UNIX Finish,
ReaderDone and descriptor close rather than directly setting Completed. Foreign
account/grant, replay and failed receipt refuse. A successful receipt does not
stand for producer join, original P/W retirement or account-zero.

A further real lifetime gap was fixed: dropping the ReaderJob's control loan
could previously return control credit while a range/input alias still retained
the Gate Arc. A private strong-only Gate owner now retains the same original
control loan through its last alias. Actual System observations require its Arc,
64-byte/8-aligned Mutex backing and independent 48-byte/8-aligned Condvar backing
to free before the real loan's accounting decrement. Foreign original and an
incomplete quote refuse before construction. Actual task join is latched
separately from live Work, bootstrap values and final Gate control; pending Work
keeps its loan, and the OpenImport canonical Weak stays until the actual control
zero. This adds no actor, task, queue, allowance or account.

The stable combined-source nine-command matrix passes: complete App all-target
check, three Gate physical tests, 40 execution tests, four actual Job/Reader
tests, 14 isolated genuine Core/Host financial children plus their parent,
11 Core structural/pressure tests, ten Runtime connection-base/pressure tests,
86 Tonic source tests and 15 native counter/generation/formatter/actual-DTO
tests. The strengthened Tonic observer captures actual constructor pointer,
Layout and generation before System free and checks that same key afterward.
A subsequent direct import of the actual Tauri borrowed-input parser adds three
passing source tests; all 18 and the opaque same-task-view App check pass.
The first combined compile during a Bytes inventory update is explicitly
excluded from coherent-artifact evidence; the matrix uses stable inputs and a
forced shared-identity rebuild.

The newly exercised client raw-header cases initially failed at the first
actually scoped outgoing HEADERS, before their intended response checks. The
actual h2 writer had queried a funded-only BytesMut layout before ordinary-buffer
adoption. Its separate prospective readonly getter now quotes full actual backing
including consumed Vec position, with no authority or credit; original full IPC
payment and all unsafe custody checks still precede adoption. Two source/System
cases and all 15 public h2 I/O cases pass, including exactly nine bytes read
before matching-original refusal or unknown-stream refusal, preserved known
ordinary response behavior and same-original canceled-stream drain.

Want's initial same-name relative test wrapper reused an older primary artifact;
its four-test result is excluded from the newer physical cohort. A unique primary
package with absolute actual source, verified fresh compilation and dep-info then
executes all 16 actual source/System/ordinary tests. Temporary combined graphs
change only the existing want 0.3.1 source record; versions and dependency edges
remain unchanged. The actual Git root has not yet adopted Tower, Want or native4.

Nine fresh compiled behavioral mutations are detected by their intended
assertions: original expiry/extension, missing real prior payment, epoch replay,
error construction before payment, error/Arc refund before physical free,
foreign scope relabeling and delayed old-free notification after actual address
reuse. Destructor-abort cases retain their exact first failure and are not
confused with compilation rejection. All temporary mutated sources are restored.

The ordinary Session pointer-slot change also has a source-backed public-path
comparison: 100,000 identical reserve/commit/release cycles take 226,511,625 ns
before and 231,067,250 ns after in one matched debug-profile run. The new ordinary
record uses one additional 152-byte allocation per cycle, and both end with the
same public headroom. This is descriptive, not a statistical, UI, native heap
or Reader qualification. A large standalone SDK build interrupted by the disk
floor is not a pass. Old idle compile caches are retained in roundtrip-verified
archives; the 15 GiB floor remains in effect.

The callable native Progress/Terminal Cookie implementation and fixed borrowed
metadata/same-task sink interfaces compile but do not yet establish an actual
production sender. Real native alias/close/generation workflows, fixed capture
and snapshot notifications, affine Reached/Release, before-constructor task
funding, complete h2 send/receive/framing/HPACK and deeper transport response/error
owners remain required. Source gates stay closed. Final Git-root source/pins,
identity, full checks, paired actual App/Worker and Reader native acceptance,
independent review and PR publication/merge remain unfinished.


## Actual Cookie native retirement and new caller failures, 2026-11-07

Six fresh actual Tauri/CoreFoundation component modes now have complete strict
records. Malformed argument, entered-command error, repeated Progress/terminal,
retained Progress blocking terminal, and close racing a paused actual callback
each free all 58 controlled heap requests before their real fixture loans return.
The retained case verifies an independently retained NoCopy string and late public
copy keep the first content unchanged, refuses refill, observes the real Source
terminal-blocked branch, and automatically performs terminal/End only after
aliases retire. The close case pauses inside the actual callback access guard,
refuses refill, closes the actual window, observes native source-lease detachment
before callback continuation, then returns the full controlled balance to zero.

Unknown callback failure retains 46 actual controlled heap requests totaling
37,464 bytes, plus the one 576-byte logical InvokeMessage-span loan. The fixed
per-real-loan ledger independently reconciles all 38,040 live bytes and 33,280 IPC
bytes; invalid, unused and freed-but-loan-held categories are zero. No Source
scope, terminal or End is fabricated. The logical span is not reported as heap
or System-free evidence. The strict constructor observer is unchanged; the alias
adapter preserves its old complete prefix and only appends literal observation.
An initial close fixture incorrectly expected End(0) after Submitted/Progress;
the exact End(2) correction and both earlier failed records remain preserved.
These are still synthetic-original component fixtures, not actual Core task or
full Reader acceptance.

The finite Tokio before-constructor blocking-task entry also passes four actual
System cases and all 17 existing task/channel checks. It pays the exact TaskCell,
Invoice and large closure Box before publication and retains them through final
Abort/Join/waker ownership. Its explicit native entry accepts only existing idle
workers and existing FIFO capacity; cold/busy/full/shutdown refusal does not
qualify a complete runtime pool or actual Reading caller. Those original runtime
and fixed-capture costs remain separate work.

The actual RECEIVE and SEND pointer arrays now have independently priced
Array/Invoice/charge owners per lane, including full old/new capacity overlap.
Current Events, Frames, Encoder DATA/CONTINUATION and their child buffers retain
separate original loans. Fresh primary source tests execute exact pointer/Layout/
generation checks, blocked-window same-cell retention, partial output and the
ordinary error boundary. The h2 source suite passes 458 tests with its one
historical ignored test, and public I/O passes 16 tests after the real ordinary
bidirectional DATA regression below. Those source results do not close all
remaining Inner/framing/HPACK/Hyper/response owners.

The genuine Core/Host financial flow found a deadlock missed by direct codec
fixtures: Streams held its Inner mutex while the new writer looked up its Scope
through the same Origin/Inner lock. A native thread sample records that exact
recursive chain. The repaired actual StreamOwner carries its same Scope through
affine mapped DATA into the private writer entry; the writer does not relock the
Origin or choose another payer. The same genuine positive and all 14 isolated
financial child cases pass with per-child 30-second process bounds. The public
regression uses real client/server connections and bidirectional DATA under the
stream scheduler, rather than calling the writer in isolation. The old deadlock
sample remains failure evidence.

A separate genuine Core source-family regression remains red at this checkpoint:
an Encoder DATA Cell and PING wake Cell both request Backing Layout 104/8, so the
layout-first PING classifier rejects the real DATA control request. The exact
failure identifies `h2-encoder-data` and PING's 17-byte candidate. A source-typed
operation request is being implemented to distinguish actual constructors before
independent kind/layout/IPC verification. Reordering shape tests or adding
padding is not a resolution. No complete updated matrix is claimed before that
real failure is fixed and rechecked.

The actual RunJobs response also requires the separate private source-binding
protocol in ADR-0278; ordinary protobuf decoding cannot find a trustworthy
original before its own allocations. The fixed native capture, event sender,
affine Reached/Release and complete source/runtime/native workflow still remain
unfinished. PR #986 remains a draft; no component total is treated as permission
to enable the Reader or merge it.

## Event ownership and native callback follow-up, 2026-11-07

The actual source-validation tree now includes the fixed metadata Channel's removal of its ordinary callback owners after a unique committed source transition. Three freshly built native Promise cases pass: genuine ACK and Submitted, pre-ACK refusal without a submitted Job, and a retained Promise released after real Window closure. Each run records all 68 controlled heap allocations physically freed and actual live/IPC zero. Trace totals are 1,227, 1,153 and 3,366 respectively, without observer overflow. The original strict System observer is unchanged. These remain finite source-component fixtures with a synthetic original, not the real Core early Task or complete Reader qualification.

The updated h2 source suite passes 466 tests with one historical ignored test. Its three new actual Partial-controller tests cover the same physical controller across CONTINUATION/Pending, physical free before original credit on completion/cancellation, foreign continuation refusal and quota refusal before construction. Six real pre-Job tests also pass; the 130-sequential-Open case compares the actual Node's frozen SHA with the canonical original 144-byte descriptor on every iteration. Root Bytes' immutable complete 40-file upstream and 53-file maintained inventory, exact patch and modes were reverified after the eighth typed constructor operation was added. Dependency versions and budgets are unchanged.

The first execution of the native event encoding lifecycle found a real double credit: consuming Snapshot::into_encoded took its ManuallyDrop<Option<Loan>> without clearing the Option, then self Drop returned the same loan again. This fault surfaced as Capacity at the subsequent canonical prelude reservation. Replacing the consumed field with None fixes that source ownership bug. The original failing result is preserved; both real native-event tests now pass without increasing budget, together with all 16 source-metadata and three Reader-Gate lifecycle tests. The actual raw RunJobs producer/observer and ACK-before-Status ownership remain separate unfinished callers.

A subsequent full Runtime run passed 368 tests and failed one ordinary credential-wait scheduling fixture, with five historical ignores. The fixture created a second descriptor inbox while installing a descriptor-free remote authority; that helper replaced the thread-local Host lane and disconnected the original Runtime peer. The narrow fixture correction preserves the original peer and all scheduling/weight/cancellation assertions. The corrected complete Runtime rerun passes 369 tests with five historical ignores. Its strict all-target check then reports 12 new style lints in the event preflight/encoder; strict acceptance remains pending their correction. The safe Core event-future accounting tests pass two cases and the real typed source-family test passes including the eighth Partial-controller operation.

These results bind to the exact local source/artifact receipts under /private/tmp/prisena-storage-completion. The combined source remains under integration, with native source qualification closed and PR #986 a draft. They do not pass the owner's declined fresh vault-lock check; real system Sleep/Wake remains explicitly skipped.

## Real Ready and affine event-data follow-up, 2026-11-07

The actual Core early Task now exercises a freshly described and supervised ordinary-started Parquet Worker. The positive Ready case originally failed before construction: Core's permit claim correctly included its own `Permit` bookkeeping, while the new validation compared that claim with only the temporary Work layout. The fix compares the complete exact `Live` claim, including the actual Permit type, without increasing caps or accepting an oversized permit. The genuine test now passes: foreign and one-byte-underpaid Work refuse with zero constructors, two real Ready values pay their own three String backings and Box, each exact source pointer/Layout is observed, and all four actual System allocations free before the same original loan returns. An issued value retains debt after account closure; actual runner join and last-alias settlement remain distinct. The coherent local Worker SHA is `bf5ce16fe751bb5326efe1ee2c2de638335f7c3deed614315c8d62eefe8534fd`. This qualifies that finite Ready callee only, not cold startup, registration or the whole native Reader.

Canonical native event ownership now begins in the actual pre-Submit Node and moves the same reference/keeper pair into the accepted Job/OpenImport. Complete Runtime call context, nonzero request sequence, exact native Open shape and original source/window/ticket checks precede the typed pre-ACK entry; a native request cannot fall into the ordinary Status encoder. Three event tests and seven pre-Job tests pass, including malformed selectors and no accepted ACK before real Job binding. The actual fixed Tonic data bridge then retains the same canonical scope and raw frame after Buf EOF. Its four event tests and all-target strict Runtime check pass. The actual raw RunJobs router and Host observer are still being connected; a legacy fail-closed guard is not their completion.

The h2 static-only source suite passes 467 tests with one original ignored test. Sixteen actual public I/O tests, eleven Core original-budget pressure/source-family cases and all fourteen genuine Core/Host financial subprocess scenarios pass. The same-stream mixed-Job Data/partial-requeue/System tests are still required after introducing message-affine Buf scope propagation. Byte complete default tests pass 1,305 cases (including 248 doc tests); no-default tests pass 1,178 cases (including 241 doc tests). These results bind to the Buf/Take scope accessor source before the subsequent allocation-free prospective-layout getter. Source inventory and exact patch verification continue to bind the complete original archive, with new Buf/Take source accessors explicitly inventoried. Final actual-root source integration, full native qualification and independent review remain pending.


The subsequent source bridge's seven actual Worker event tests pass, including three new physical/panic cases: the real source-owner Box and backing free before subloan credit, the actual frame-owner Box and raw Vec free before its loan returns, and a child unwind after outer free faults the same original while holding its entire prior live/IPC parent. Seven Host preparation tests and actual App all-target compilation pass. After an equivalent test-only observer type alias, Runtime all-target strict Clippy passes. The new single internal Tonic Channel body/request/reply types compile through the actual App; its raw producer/observer still need connection and ordinary/source compatibility gates.

The first execution of the new single-stream mixed-original source tests fails two cases: one fixture enters the codec while it has no capacity, and the refusal fixture compares its constructor count with zero despite prior structural construction. The whole h2 run records 467 passes, two failures and one historical ignore. Diagnosis/fix and rerun remain pending; this is not a passing same-stream ownership gate. The independent request-prefix/ordinary-registration codec's two tests pass without changing the protobuf shape or 64 KiB body cap. Actual request pre-registration and body decoding remain unfinished.


## Mixed ordinary/native writer regression and follow-up

Further diagnosis of the actual single-stream failure found a production writer re-entry bug. A completed native frame physically freed its backing and left capacity zero. The next ordinary DATA grew only a small buffer; the following codec readiness check required a larger minimum and could remain Pending forever. Restoring the original ordinary default buffer capacity only when the actual DATA has no native scope and capacity is zero fixes that path; native scoped allocation and original payment remain unchanged.

The true whole-source rerun passes 469 h2 tests with one original ignore. Its same-stream tests cover two native originals and ordinary data, quota/foreign refusal before a frame constructor, physical queue/encoder destruction before credit, and the real codec readiness protocol. A stronger native→ordinary→native test passes twelve fragments with an actual AsyncWrite Pending and wake, while checking that ordinary fragments make no new charges against either native original. The orchestration initially expected the previous test name after that deliberate rename; the actual fresh binary had already exited successfully. The corrected local receipt verifies the current test names and 469/0/1 totals against that same saved source/artifact/log, without changing or rerunning the source behavior.

Sixteen public I/O cases and both KnownJob request-prefix codec tests pass. After the single internal Channel body/type migration, the complete Host suite passes 246 tests with twelve original ignores. Host all-target strict Clippy passes after two equivalent let-chain style fixes. These remain source/component and ordinary-compatibility results: the actual duplex request producer/observer, ordinary pre-registration and native input entry are still being connected, and full Source/native Reader qualification remains closed.


## Before-owned native input and real original follow-up

All five selected before-owned source-component cases pass in fresh native processes. ACK and pre-ACK refusal each retire all 81 controlled heap allocations and actual live/IPC to zero; the actual source point records one consumed receipt and zero owned-decode entries. Real Window Destroyed is observed before the close case finishes, with no Promise/Submitted/End callback, complete 27,593 allocation records without observer overflow and all 81 controlled allocations freed. Its code and business-timeout flag are zero before the full roughly 99 MB C trace is printed; the earlier 55-second outer output cutoff is preserved as a tooling failure rather than a false source verdict. The foreign Any visitor is rejected and the unknown path faults/holds its real 41,064-byte live and 34,304-byte IPC debt without End. A task-before-minimum refusal issues no Task marker, goes through the original ordinary refusal path, and retains no original debt. These are actual WK/CF/component paths with a synthetic original and affine component fact; they do not prove a Core HDFS Source or complete application Reader.

Three separate real Core minimum-reservation tests pass, including the actual mutex backend's System-free-before-control-permit fence. Two real Root-owned event-finalizer tests pass for Scope Arc, keeper Box and outside Work-owner Box destruction, parent-principal retention while the final Work loan survives, and unused-owner cleanup. The required real Worker-first-reap/late-last-watch-alias automatic native completion remains pending.

The actual Node store test passes using the same pre-Job Box, ordinary-map exclusion, lexicographic/mutable projections and physical Node free before its exact node-layout/16-byte IPC child credit. The parent escrow stays constant until the real canonical keeper retires. Two actual cross-thread DTO-invoice tests pass for early alias retention, last Arc physical free before original child credit, and panicking non-last-alias whole-debt retention. Initial assertions incorrectly sampled the whole reserved parent as a variable child balance; the original failures remain recorded, while the corrected tests read the same actual Scope counter and separately preserve the parent-principal invariant.

The stage/Node/Invoice/policy/finalizer combined App all-target source compiles. Actual Native policy tests match the managed catalog schema hash and every range. Two of the first four real FramedRead I/O cases pass for quota refusal before body I/O and known-ended drain/flow release with a following intact message; mixed-original and full-64-KiB cases expose that funded Bytes still inherit the default empty Buf scope accessor. This is an actual receive-path ownership integration gap, not accepted by changing test expectations. The read-only all-invoice same-scope access and physical/source callback fixes are still under verification.

These local source cohorts still have raw Host activation and the eight whole-Reader Source gates closed. First-Prepared staging funding, actual per-message source selection before reads, complete constructor/backend/cold-runtime plans, paired Reader isolation/mutations/performance, actual-root source selection/inventories/build identity, full automated checks and independent review remain required before PR #986 can merge. The owner-skipped real Sleep/Wake and unrun/unwaived declined fresh vault-lock check retain their separate status.


## Canonical source integration and Darwin reverse control follow-up, 2026-11-07

The actual root now selects the same resolved 903 package name/version nodes with
relative source patches for the current runtime, transport and native UI sources.
The six formerly registry-only Tower/Want/native UI package records change source
identity. Runtime gains its reviewed direct edges to already resolved Prost,
Hyper and http-body; Tower uses the already resolved Bytes. Complete published
archives, original/maintained inventories, file modes and exact source patches
are verified by `scripts/check-native-source-closure.py`. All 13 source verifiers
pass. The actual root's source-identity tests pass 11 cases, including the selected
IPC script and native/runtime sources. Actual root App all-target compilation
with `hdfs-reader-test-barriers` passes. These facts do not open Source8, raw mode
or the managed native metadata/release policies.

The direct Host suite exposed a real macOS control-message issue: a zero-length
ancillary peek did not report a queued SCM_RIGHTS message as truncated. The busy
canonical event was consequently left on the socket. Apple XNU's
[receive control processing](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/uipc_socket.c)
and [recvmsg copyout](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/uipc_syscalls.c)
show separate PEEK/control-copy and normal rights-externalization paths. The
coordinator's eight-case local probe independently verified that a non-null
one-byte control buffer reports truncation for rights, imports no descriptor,
leaves the same datagram and lets formal receive close the real delivered right.
The source fix reuses the existing aligned ancillary storage on Apple platforms;
other platforms retain their original path. The original failing FD/EOF assertions
pass unchanged, followed by all 258 Host tests with 12 historical ignored cases.
The probe and logs remain in `reader539-*` / `reader546-*` verification artifacts.

Worker ordinary startup and the finite legacy native Open fixtures were then
retested. The hook now distinguishes actual non-raw/Bulk startup from a selected
raw Reading stream with a missing sponsor. Native body source/role checks remain
closed on mismatch. The previous three failures pass with their original limits,
timeouts and assertions; the whole Worker runtime passes 389 tests with five
historical ignored cases. The new actual multi-original H2/Incoming/Reader join,
complete native accepted/task/session paths and paired native workflow remain
required. Passing the older suite does not substitute for those new cases.

A speculative RNG-sequence application run under `tokio_unstable` was rejected
by the existing stable-Tokio compile-time policy. That rejected configuration is
not a passing sequence or application cohort, and the policy was not changed.
Stable actual-source sequence observation is being implemented separately. The
five genuine-original runtime System tests, ten Core event/domain tests, four
actual-source Release parser/formatter tests and two actual App producer System
tests have scoped passing evidence; none is a whole cold-runtime/Reader claim.


## Continuation: actual caller and ownership checks on 2026-11-07

These results bind to the dirty canonical working-tree source manifests recorded
by each named checkpoint. They are implementation/component results, not a new
Git-commit native acceptance. The production Source8 constructor, raw selection,
managed operation profiles and future plans remain closed. PR #986 remains a
draft; no implementation from this continuation has been merged.

| Actual source/checkpoint | Result and precise scope |
| --- | --- |
| Root771 / Root876 | Canonical App and Runtime target checks; 11 actual source-identity tests and all 13 complete archive/mode/exact-patch verifiers pass. Root and temporary source copies retain distinct artifact bindings. |
| Root780 / Root848 | The actual focused Tauri borrowed HTTP parser passes all five tests, including Session presentation and the bounded raw Projection payload span. The harness imports the source module by path; it does not copy a parser. |
| Root799 / Root872 | Same production raw starter, actual Hyper Incoming, queue, Task, boxed response and late aliases pass the financial tests. The combined Host/Worker test uses the same actual control connection origin and genuine immutable metadata Header source. It proves the financial mechanism, not production Source qualification, descriptor commit, Ready or Reader acceptance. |
| Root836 | The actual Jobs pthread packet/complete VM region and owned alternate stack retire after true join. The same Multi2 seed bridge rejects a foreign Runtime, frees its outer owner before credit, and preserves persistent debt through a late Handle. |
| Root846 / Root848 | Two independently paid returned DTOs free their real four String allocations before their own Current loans return; a closed Current refuses before allocation. Receipt and Session presentation byte writers match their existing Rust wire DTOs. |
| Root867 / Root869 | Actual Runtime/App target checks and the selected Parquet Worker/SDK/generated adapter check pass for the native OwnedOutcome dispatcher and typed Session consuming-unlink interfaces. These are type checks; they do not prove execution, cleanup or account zero. |
| Root872 / Root876 | Actual native Projection/Transfer preflight and the maximum existing Bulk payload pass. The control bound stays unchanged; the fixed Bulk scanner uses its existing Bulk bound, and rejects Bulk bound plus one. |
| Root874 | Complete Host unit suite: 268 pass, zero failures, 12 existing ignored fixtures. |
| Root873 | Complete Runtime suite: 399 pass, one failure, five existing ignored fixtures. The failure is the combined fixture's peer HTTP `NotConnected` race after active shutdown; this checkpoint is not a passing suite. The precise same-pair shutdown-witness correction is under rerun. |

The earlier `mincore` retirement oracle was invalid on the selected macOS:
it returned success for an unmapped range. The correction checks the entire
source-derived interval with the public Mach VM region query; a live, reused,
overlapping or unknown region still refuses credit. Apple's implementation is
recorded in [the primary XNU source](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_mman.c).
The explicit alternate stack now stays owned through the dedicated thread's TLS
exit and true join, and is unmapped afterwards. The public C probe reproduced
failure of the unnecessary intermediate disabled/zero-size restoration; its
error was not ignored to obtain a pass. ADR-0287 records the primary stack
implementation refinement without extending ADR-0267's UI residual.

The actual Stage F UI paths now have borrowed HTTP entry candidates for result
fetch, ACK/discard, Session presentation and retained evidence. Unknown ACK keeps
the actual independently paid candidate and full reference; receipt replay is
separate from Worker liveness. A genuine Source Channel End callback is distinct
from early close, a terminal snapshot, RPC ACK and physical retirement. These
paths still require actual accepted-Job, lost-ACK, End-order, cross-Job, Window
close and WK callback verification. The SDK consuming-unlink physical tests are
opt-in and were interrupted during dependency compilation by the existing disk
floor before running; they are not recorded as passing.

Still required: actual retained-current Worker codec/Ready and independent
Values/Control retirement; native monitor and blocking callback joins and late
DTO/control aliases; complete actual thread/runtime/TLV source accounting;
genuine claimed Session cleanup and final receipts; the full paired Reader
workflow, barrier/isolation/performance/appearance cohort; final automated gates
and independent review. The owner skipped real system Sleep/Wake and declined a
new Vault Lock test; neither is fabricated as passing or silently repeated.
