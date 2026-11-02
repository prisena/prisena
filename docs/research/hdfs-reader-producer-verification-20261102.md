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

The current complete source passed:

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

Final full affected-package unit/doc/strict checks, Host/default-Worker graph
checks and the final source/range diff review are still pending at this checkpoint.
No UI, external host, real credential, HDFS acceptance fixture or application
Reader execution was performed by this task. Real NN/DN/cipher/confinement,
original Host export/aggregate/reap/Worker-alias receipts, mutation/native
Parquet Open and performance qualification remain their separately owned gates.
