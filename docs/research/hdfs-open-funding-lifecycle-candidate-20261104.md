# HDFS Open funding lifecycle candidate

Date: 2026-11-04. Base: `08acff3a8c81aa9da734a1285a6dde698e2caf3c`
(the verified complete token-free metadata codec, above `83d1c9b3`).
This checkpoint is a native Host lifecycle implementation candidate. It does
not enable an HDFS Source, Reader, plugin declaration or file Open action.

The owning contracts remain [PLUGINS](../PLUGINS.md),
[HDFS accounting](../HDFS_ACCOUNTING.md), and [HDFS Reader](../HDFS_READER.md).

## Original ownership in the actual Workbench

`Workbench::accept_hdfs_open_funding` resolves the native selected Open route
and inserts a pending HDFS `OpeningRecord`. Duplicate, closed-Window and
revoked-Revision refusals precede account creation. It creates one actual
retained Source ledger account and one original reading-operation account;
the caller's frozen Reader Budget is only a request. It neither imports funds
from a wire descriptor nor opens a new account when cloning a record.

The private `HdfsOpenFundingOwner` carries the same original accounts through
Opening, Prepared, Job and Session records. Its source control layout and
identity copies are reserved before allocation. One original Open queue hold
is reserved before a submission-custody handle can exist. The native
observation and its actual original payments remain owned; they are not
converted into a Browser lease or a new credential allowance.

The complete immutable observation is encoded once through the shared
`MetadataSpec` exact-size iterator, without an intermediate block vector.
Exact encoded length, actual frame storage and the IPC dimension are reserved
from this original Source account before allocation. A frame keeps its real
owner and payment until its actual backing drops. Repeated encoding is refused.
Passive frame access neither checkpoints a new reading operation nor allocates
new money: Job close/deadline cannot erase already held immutable metadata.
Subsequent reading Jobs still require their own original W/account/readiness;
no such later-Job admission is added here.

## Submission and retirement boundary

Before `submit_on_channel`, native preparation/connection identity is checked
against actual objects, and the same original custody marks remote attempt
once. The custody handle remains outside fallible Workbench installation, so
opening removal, duplicate Worker Job IDs, cancellation, connection mismatch or
post-submit errors cannot make a Job-handle Drop into a refund proof. The Host
Job records which actual preparation produced it; matching epoch text is
insufficient. Generic session-id release threads are not used for HDFS.

The pending Source has no `DelegatedSource` yet, so ordinary preparation still
refuses before transfer. Full native `HdfsSourceOpenAdmission` requires the
actual Worker metadata layout/profile, original persistent witness payment,
and independently retained authenticated Source-release subscription. Those
constructors and the actual `SourceReleased`/Worker epoch-reap producers are
being integrated separately. If an attempted custody is nevertheless lost
without these facts, the candidate retains the actual original accounts,
queue and control debt; it does not claim cleanup. This conservative fault
case is tested only in an isolated unit-test child and is not a successful
production transfer path.

## Candidate verification

The frozen nine-file candidate passed its short automated gate on 2026-11-04:
Core/Host/Contract library checks, all nine new tests, all-target Clippy for the
same three packages with warnings denied, workspace formatting, and
`git diff --check`. All eight Rust files remained byte-for-byte unchanged
through these runs. Independent review is still pending.

The source manifest is
`/private/tmp/prisena-hd13-open-funding-candidate-20261104.json`, SHA-256
`5a202ab4a82597748caa70c622c8ebb4e8f700b1f3646ce6779a6d2799b5cb6a`.
The execution/lease record is
`/private/tmp/prisena-hd13-open-owner-verification-20261104.json`, SHA-256
`e2d9ef2914603a64ee2e8bafbbd657a39c638c1bf5be8e871e2a0298b176a6e7`.
It binds exact logs, commands, guarded exits and unchanged source. Minimum
available space was 22.639 GiB; the shared target was released with no compiler
running. These measurements are not application memory or startup-price evidence.

Executed coverage and remaining gates:

- The seven new Core lifetime tests, one Host native object-identity test, and
  one Contract source-identity test all passed, with no failed tests.
- Core cases cover actual pending Opening ownership, duplicate/revoked refusal,
  complete one-time paid encoding, passive metadata after Job close and actual
  deadline, Window/revocation close, and isolated unknown-transfer debt.
- The Host identity test uses the existing ordinary lifecycle channel fixture.
  It is not an HDFS Source or payment proof. The Core fault injection does not
  send a descriptor or fabricate a release/reap receipt.
- The unknown-transfer child exited successfully, as checked by the parent's
  actual process status assertion; its output was not separately replayed.
- Prior broader ownership regressions and Host dependency graphs remain
  scheduled checks. Full Worker composition/matrix and native workflow remain
  later gates; no Source/Reader/native qualification is inferred here.

The first preflight process matcher accidentally matched its own shell command;
that attempt was stopped and its log retained without being credited. The
credited runs followed a fresh exact-process check, frozen-source hash checks
and timestamp refresh of fourteen relevant files in this worktree. No source
or test assertion was changed to obtain a passing result.

Build identity includes the actual Core Host/payer and Host preparation/channel
implementations. Missing or changed contents alter/refuse identity; an identity
hash does not grant startup qualification or original payment.
