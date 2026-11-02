# HD-12 Reader producer — source and component verification

Base: merged HD-10 `b4a2371d1fac7fbe61afb0fbcb6d0db18575d8a5` (#970).
This record covers the internal Reader producer, private contracts and separate
service-only configuration. The actual Host exporter/predebit/startup caller,
reap/final receipt, Worker source admission and native application acceptance
remain HD-13–HD-16. It is not original Host aggregate-zero, remote/native or
release evidence.

## Implemented source boundary

The selected `--hdfs-reader` continuation preserves Hello/Stop/Stopped and adds
Start → measured LayoutProfile (568 bytes) → Grant (724 bytes) → complete source
and service capsule. Grant/source/capsule jointly fit 16 MiB. Fixed startup frames
require the original Host startup-control payment; neither Bootstrap Budget nor
LayoutProfile is that payment. The profile is generated only from actual
selected Rust Layouts, binds the private FD/bootstrap/Start nonce/BUILD_ID, and
is echoed by digest in Grant. Reader compares its own measurement before any
source/secret body. Host-side source-based recomputation remains a required
HD-13 caller action within the original predebit.

Host configuration retains its 1–8 KDC and 1–64 DN invariants. The independent
Reader configuration contains no KDC and only numeric NN/DN connect tuples;
transport and Reader observation borrow a sealed service view. Reader `Funding`
and `Storage` retain their original strong contract through actual mapped
storage. ADR-0248 is not applied to Reader storage.

The private partition consumes explicit legacy NN connections/calls/stream/
logical payload/final shares AND matching NN-RPC/DN-segment shares. Assignments
are burned before attempts, unused parts are not refunded and actual logical/
stream events are separately counted. DN does not borrow the legacy KDC+NN
connection domain. KDC ownership/counters remain Host-only. HD-13 must narrow
its preparation allowance under an original plan; HD-10's existing 32 MiB NN
assignment cannot be followed by a fresh Reader allowance.

Initial token-bearing NN observation compares the full original witness before
DN. One sequential segment at a time satisfies the two-active maximum; each
has at most three attempts and one 15-second window under the original range/
operation deadlines. Only connect/IO/EOF errors can retry. Initial tokens and
locations never refresh. Real DN CRC/protected transport feeds private mapped
quarantine, then a full post-range witness check gates delivery. Final control
uses its independently reserved spending and source-derived live headroom after
payload closes. The owned main-thread runtime returns and every source mapping,
configuration, observation, socket and imported credential owner retires before
terminal reporting. There is no detached work or wrapper-based reap assertion.

A separate 704-byte Host report carries 25 individually named assignment/work
counters and original correlation, including initial failures before any range
request. Payload keeps 1,640 IPC bytes for Finish input plus range terminal and
Host report output. A failed/canceled producer exits unsuccessfully. Range
ReaderDone still yields only AwaitHostCompletion; Host must validate its own
report, observe actual exit/reap and recheck original authority before issuing a
receipt. Unconfirmed mapping release retains its original payment and prevents
success. Runtime/allocator residual, process-task payment through process life,
all existing 16/128/256 MiB ceilings and native gates are explicit in ADR-0249.

## Executed checks so far

The first draft passed runtime library check and 3 contract + 13 Reader tests.
Its exact 88-input source manifest is retained locally as
`/private/tmp/hd12-first-source.json`; it predates complete legacy/profile/report
fields and is not evidence for their later implementation.

The pre-IPC-correction complete source at `cccd2025` passed:

- `cargo check -p prisena-format-worker-runtime -p prisena-format-plugin-contract --lib --locked`.
- `cargo test -p prisena-format-plugin-contract -p prisena-format-worker-runtime --lib --locked hd12_`: 3 contract and 16 Reader tests; zero failed/ignored. Test execution took 0.06 s after compilation.
- The read-only source validator: all current inventories and exact HD-12 patches, plus original HD-10 patches checked at their immutable successor base.
- All 903 Cargo package name/version/source/checksum identities remained unchanged; the lock adds only normal edges from the Worker runtime to existing workspace HDFS packages/krb5.

These Cargo checks used only the coordinator-leased `sb-hd3/target`, jobs 2 and
incremental compilation disabled. One intermediate test build reused an older
Host-only `prisena-hdfs-contract` rlib from the shared target and failed its
new service-view import. Refreshing all 1,822 tracked Rust source timestamps
forced the correct worktree compilation; the complete test command then passed.
The logs show this worktree's paths for every affected HDFS crate. No cache was
removed or new target created. The successful current 88-input source manifest
is `/private/tmp/hd12-current-source.json`, SHA-256
`cbc40711fe80cff737ebafe6712db18461f5af0da0d0c5e78216e096b5f8dda1`.
These temporary logs/manifests are local evidence, not portable committed artifacts.

The tests use fictitious keys and the existing memory-only DN protocol peer,
actual mapped observation/quarantine storage and the real private partition.
They cover full source/grant correlation, complete-vector comparison, imported
service name types, one-use supply, original-budget refusal, legacy/final
isolation and burned spending, CRC/token terminal refusal, three EOF attempts,
initial/post-range/final cancellation, an actual pending packet and idle range
lane, Host EOF and partial private-frame cancellation, bounded IPC backpressure,
LayoutProfile recomputation/mismatch and distinct Host-report domains. A source
comparison failure returns no range; an initial mismatch performs no DN attempt.
Confirmed local owners return to their paid control/final-reservation baseline;
this does not prove the unconnected original Host aggregate's retirement.

An early independent read-only audit identified two draft P2 defects: service
Principal type 2/3 was incorrectly forced to 1, and partial private reads did not
watch Host cancel/EOF. Source now independently carries the allowed service name
type, and native import uses that source-derived identity. Every post-Start
receive observes both FDs and the original deadline. Both paths have regression
tests. That audit did not cover the later complete funding/profile/report source;
final independent review remains required.

## Remaining validation and integration

The full affected-package unit/doc/strict checks subsequently passed on
`cccd2025`: 394 library tests, two existing helper tests and six doctests, with
six existing ignored tests unexecuted; all-targets strict had zero warnings.
They predate the IPC correction below. Host/default-Worker graph gates and
source-bound checks after that correction remain pending at this checkpoint.
No UI, external host, real credential, HDFS acceptance fixture or application
Reader execution was performed by this task. Real NN/DN/cipher/confinement,
original Host export/aggregate/reap/Worker-alias receipts, mutation/native
Parquet Open and performance qualification remain their separately owned gates.


## Independent funding correction: original IPC-live ownership

Independent specification review found no confirmed P1/P2 at `cccd2025`.
Independent funding/standards review found one P2: source mapping and secret
capsule backing were paid for total live/crypto ownership but omitted the
original IPC-live dimension. A one-byte IPC budget could therefore admit larger
private bodies. This was a real missing debit, not a documentation exemption.

Two genuine red→green tests bind the correction. The source-ingress test queues
a valid source but no capsule on actual owned Unix streams. Old code reads the
body and waits; fixed code refuses with Limit before body receiving, leaves the
source bytes unread and returns confirmed owners to baseline. The capsule test
uses the real public `SecretFrame::allocate`: old code allocates 4,096 bytes with
IPC capacity one; fixed code returns Funding before backing allocation and leaves
the original ledger unchanged. An initial test setup omitted the required
nonblocking range-socket flag; that setup failure is not the target red evidence.
Actual logs are `hd12-ipc-source-{red,green}.log` and
`hd12-ipc-capsule-{red,green}.log` in `/private/tmp`.

The source mapping now uses the original IPC payment. Capsule allocation uses
mandatory `ReaderFunding::reserve_kerberos_ipc_frame`, returning one real Permit
which owns all three dimensions under the existing SecretFrame field/drop
order. The complete original requested live/crypto quote is unchanged and frame
live is not charged twice. Preflight and native imported-credential ownership
retain their separate crypto payments. No caller-local guard estimates lifetime.
A normal ownership test moves/borrows the frame, proves its IPC debit survives
handoff, and verifies source+capsule/source+range overlap, oversubscription
refusal and actual final-owner retirement. The 19 current Reader tests pass;
full post-correction checks and same-reviewer confirmation remain pending here.
The auth Reader-supply source joins BUILD_ID inputs and its exact additive source
patch/inventory is refreshed; no dependency identity, ceiling or native gate
changes.
