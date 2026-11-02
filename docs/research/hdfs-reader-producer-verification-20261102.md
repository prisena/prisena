# HD-12 Reader producer — source and component verification

Base: merged HD-10 `b4a2371d1fac7fbe61afb0fbcb6d0db18575d8a5` (#970).
Final status: required HD-12 code checks and independent specification/funding
review passed. The full Worker matrix is bound to `16c4f748`; the only later
Rust edit is the declaration-order formatting correction described below.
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
final independent specification and funding review are recorded below.

## Remaining validation and integration

The full affected-package unit/doc/strict checks subsequently passed on
`cccd2025`: 394 library tests, two existing helper tests and six doctests, with
six existing ignored tests unexecuted; all-targets strict had zero warnings.
They predate the IPC correction below. The successful post-correction checks and full required Worker gate are
recorded below.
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
refusal and actual final-owner retirement. The 19 current Reader tests pass. The original funding reviewer independently
closed the P2 on `16c4f748`, found no new confirmed P1/P2, and checked the source
page rounding, combined capsule payment, overlap/move/error/last-owner lifetime
and exact authentication inventory/patch. Full post-correction results follow.
The auth Reader-supply source joins BUILD_ID inputs and its exact additive source
patch/inventory is refreshed; no dependency identity, ceiling or native gate
changes.


## Final required gates — `16c4f748`

The production IPC correction is
`16c4f748770e350cb13ffd92ee9a277874315b62`. No Rust behavior changed during the
following complete validation:

- Core, contract and Worker-runtime production library checks passed.
- All eight affected packages passed full locked unit/doc tests: 397 library
  tests, two existing helper tests and six doctests. Six existing ignored tests,
  including the real DN fixture, remained unexecuted. The 19 Reader regressions
  are included in those results.
- All eight packages passed locked all-targets Clippy with `-D warnings`.
- `bun run format-host:check` passed the Host and schema-export engine-free
  graphs for both macOS targets. No Host edge to Worker runtime, DN or mapped
  storage was admitted.
- The COMPLETE original `bun run default-worker:check` reached its final
  success line and exited zero. It ran 54 test commands and 54 strict commands:
  SDK all-features, nine native format plugins across 14 feature modes,
  the Parquet generator, and all 38 Worker feature selections, followed by their
  required strict checks. All 38 Worker test executables and 38 Worker strict
  checks completed. This is the full 108-command gate, not an extracted graph
  subset. Existing ignored tests were not enabled.
- Exact source inventories/patches, all 298 checked relative file links and
  `git diff --check b4a2371d...HEAD` passed. All 903 package identities remain
  unchanged.

The native-plugin test modes returned Avro15, CSV8, Delta112/112, DuckDB33,
Hudi236/236, Iceberg159/159, ORC27, Paimon120/121 and Parquet25/25 passed cases;
the SDK returned191 and the generator3. Counts repeated across feature modes
are not distinct tests. Existing vendored dependency warnings and the macOS
large unwind-table linker warning remain in the raw logs; selected-package
warnings-denied strict commands succeeded. No warning was suppressed or changed
for this work.

The full gate log is `/private/tmp/hd12-worker-complete-matrix.log`; its actual
last line is `default Worker plugin features, isolated libraries, catalog
fixtures, and graph are valid`. Focused post-correction results are in
`hd12-postfix-tests.log`, `hd12-postfix-strict.log` and `hd12-host-graph.log`.
An earlier mistakenly graph-labelled invocation was interrupted when its full
scope became clear. The coordinator explicitly required the complete gate;
the resumed original script ran from its beginning through its successful end.
The interrupted invocation is not the passing evidence.

Every command used the same coordinator-leased `sb-hd3/target`, two build jobs
and incremental compilation disabled. The script had no nested-target override.
To preserve disk headroom, the coordinator approved exactly eight already-run,
unopened Worker test executables for cache recovery. Before unlink, each was
rechecked as a regular non-symlink with unchanged size/mtime/inode, no `lsof`
users and a recorded SHA-256 plus successful source log. Recovery was3.218GiB;
`/private/tmp/hd12-approved-test-cache-recovery.json` records the exact files and
proof. No Core test executable, other Worker binary, library/rmeta/build tree,
app bundle, source, `*-checks` artifact, log or evidence was deleted.

Final workspace rustfmt requested only alphabetical ordering of the two adjacent
`hdfs_reader_serve` / `hdfs_reader_startup` module declarations in runtime
`lib.rs`. The coordinator authorized that minimal freeze exception. Neither
module uses `macro_use`, `macro_rules!` or `macro_export`; definitions and behavior
are unchanged, and the file is outside the added Reader BUILD_ID source closure.
After swapping those declarations, workspace format and the locked runtime
production library check passed. That is the only post-matrix Rust change;
the full 108 commands were not unnecessarily repeated for declaration ordering
or this final documentation.

Specification review reported no confirmed P1/P2 at `cccd2025`; the same funding
reviewer closed its sole IPC-live P2 at `16c4f748`. These checks qualify the HD-12
source slice only. They do not implement or qualify the actual Host original
predebit/exporter, final receipt/reap/Format Worker alias closure, Reader native
confinement or application Parquet Open. Those HD-13–HD-16 gates remain explicit.
