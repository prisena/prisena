# HDFS original Source and reading-owner Core checkpoint

Date: 2026-11-05. Base: `0e2dfd5bde1211dd676ef8e1ecacb66d7c403190`.
This is an implementation checkpoint, not a native qualification or application
Open/Preview/SQL acceptance. No successful native qualification constructor,
default-protocol promotion, dependency edge or Browser wire change is added.

## Implemented ownership

- `Workbench::prepare_native_hdfs_source` uses the actual original accepted
  funding record, validated operation selection and current native Worker.
  `SourceImportSelection` compares the real connection-bound description with
  independently source-selected metadata/execution profiles and named Layouts.
  The complete Core qualifier still refuses missing concrete source/caller
  phases before metadata encoding, description I/O or an ownership move.
- `OriginalHdfsSourceCustody` has no public/raw-account constructor. Its native
  entrance checks the exact metadata owner, original Source epoch, current
  reading account/phase and actual selected Worker; it prepays copied identity
  backing and creates native nonces before moving the one original observation
  and reading account. It starts no new SourceRoot or replacement operation.
- The retained Source constructor uses that custody to pay separate original
  Host witness, Worker witness, Source controller and Open-import shares before
  allocation. SourceRoot, Open-import and per-reading Format receiver sinks are
  independent. A Source release is neither WORK/VALUES retirement nor physical
  notification receiver destruction. Unknown supervision retains actual debt.
- The one actual Format callback task and its future Format notification control
  are prepaid before FD/Submit. `OriginalFormatProducer` aliases share the same
  debt. Native startup moves its future control permit; partition preparation
  moves the task into `WORK.payments[1]` and reserves zero additional Format
  tasks. Readiness/ownership handoff is never called a join. Real Import and
  Format receipts can observe the same callback's eventual join without a second
  refund. The mechanism is per original operation and does not mint a Source
  epoch or SourceRoot for later reading Jobs. Current Host/application builders
  remain Open-only until later Jobs have a genuine funding/readiness envelope.
- Reader service preparation uses the existing finite32-slot process driver,
  one original reading account, native KDC admission and vault hold. A reserved
  planned acquisition has no credential; its runnable form consumes the actual
  confined Hello/Start, matching original startup debit, full immutable Source
  correlation/witness, frozen numeric endpoint subset and verified Reader
  profile. Only then can it request exactly NN plus the observed DN services.
  Check/discovery remain NN-only. Actual producer/vault drain precedes result
  publication; it does not close the original reading account.
- Service-only capsule encoding selects structured native type-1 principals
  independently of ticket text, prepays every requested copy/array before
  construction, uses the actual monotonic clock and issuer expiry, and moves
  the original reserved capsule payment. Checked service owners zeroize/free
  before the capsule-only result returns. This creates no Reader grant or Host
  final-publication receipt.

## Named census required before positive qualification

These are separate actual storage/phase obligations, not a subtotal that can be
accepted by summing an inspect report or echoing the Worker's description.

| Owner or phase | Actual named storage/payment |
| --- | --- |
| Original accepted Open | `HdfsOpenFundingOwner::Inner/State/Identity`, native mutex, exact String capacities, submission queue |
| Move-only source admission | `OriginalHdfsSourceCustody`, copied Source/Worker IDs, native nonces; actual original SourceRoot reservation |
| Retained Source | `LocalSource` and `Debt` ControlArc backing, full observation/config/path/block witness, original Worker witness share, Source receiver Node/keeper/native Weak overlap and exact future epoch-proof Box backing |
| Open import | `ImportDebt/ImportState/ImportIdentity`, exact copied ID backing, ControlArc/native mutex, real import/sender share, separate Import Node/keeper/native Weak overlap and exact future epoch-proof Box backing |
| Pre-Submit producer | `ProducerDebt/ProducerState/OriginalFormatProducer`, AccountArc headers/native mutex, actual task permit, future Format control permit and explicit aliases |
| Native startup | Actual process/runner owners and complete selected caller phases; transferred future control in `SETTLEMENT_CONTROL`, not a second reserve |
| WORK handoff | Existing fixed native Domain slots: WORK slot0 owns new disjoint working bytes; slot1 owns the original pre-Submit task; no second task claim |
| Reader preparation | `ReservedReaderPreparation/BoundReaderPreparation/ReaderPreparationRequest/PreparedReaderServices`, source alias, configuration overlap, KdcIo/observed acquisition wrappers, actual provider service owners, existing Pending future/oneshot result envelope |
| Capsule encoding | `NativeIdentities`, exact structured principal String/Vec capacities, fixed selected-service/HostMember arrays, actual original Host capsule envelope and reserved output, checked-service/capsule overlap, result wrapper |
| Format receiver | Actual per-operation Node/keeper/native Weak, fixed readiness/source views, exact reverse retirement frame, future epoch-proof Box and original future-control share |
| Full executable cohort | Concrete Authority/Supply/Delivery/bridge, descriptor and metadata sealing, all error/cancel/never-supplied phases, actual compiled SDK/Parquet aliases and allocator/library/platform residual policy |

The private known-layout report includes real producer debtor/state/owner inline
shapes. It deliberately keeps all genuine Missing obligations; these inline
measurements do not qualify complete backing or construct Source/Job credit.

The role quote uses the Host's actual `RetirementNode::epoch_proof_layout` before
FD/Submit. On receipt, Core first matches the complete original role/Source/
epoch/pregrant tuple while the original payer stays held, then consumes the
sealed `Box<Self>::into_import_epoch` conversion. Its backing physically frees
before the existing small epoch fact reaches task settlement. Source and Format
use their corresponding consuming conversions. No large proof is merely moved
out to remain live across a refund. The Host conversion/deallocation regression
and Core insufficient-future-box original-control test remain separate checks.

## Coordinator checks and remaining implementation

Direct pinned rustfmt and `git diff --check` are the agent's local checks.
Cargo, native processes, fixtures, credentials and application UI were not run
by this agent. The coordinator owns the exclusive shared-target lease and
must first integrate the matching Host reverse-role proof APIs plus
`/tmp/prisena-reader-core-host-export.patch` (the small shared Host re-export).
Then run locked/offline, jobs2/incremental0, preserving the15GiB command-boundary
floor and exact source/artifact manifests:

The coordinator's first Core lib check at `68c8dc29` plus the frozen Core diff
reached these modules and found one Box/bare-proof interface mismatch and four
unused-import warnings for not-yet-wired callers. The consuming conversion and
exact role quote correction address that mismatch; warnings are not suppressed.
The Root applies the small Host conversion patch independently of ongoing
Runtime changes and reruns compilation/lifetime tests. This note does not count
the first failed compile or the unrun correction as a passing check.

```bash
cargo test -p prisena-core --lib --locked hdfs_account::reading::producer -- --test-threads=1
cargo test -p prisena-core --lib --locked hdfs_account::reading::startup::native -- --test-threads=1
cargo test -p prisena-core --lib --locked hdfs_reader_export::retained_source -- --test-threads=1
cargo test -p prisena-core --lib --locked connection_registry::hdfs_access::reader_preparation -- --test-threads=1
cargo test -p prisena-core --lib --locked connection_registry::hdfs_access::supervisor -- --test-threads=1
cargo test -p prisena-core --lib --locked
cargo clippy -p prisena-core --all-targets --locked -- -D warnings
```

New tests cover exact observed NN/DN service membership and one acquisition;
different Binding refusal before vault/KDC; cancellation with real original
vault-future drain; original task/future-control reserve-once and move counts;
wrong account/correlation; actual never-registered destruction versus ownership
handoff/join; separate Source local/remote/receiver ordering and wrong/replayed
tuples; and retained debt when receiver supervision is lost. Finite unit peers
are design evidence only and create no successful source qualification.

Still required: finalized opaque never-supplied Format cleanup and actual epoch
reap alternatives; original source metadata FD sealing/custody across Prepared
and request aliases; complete native capture/Authority/Supply/Delivery bridge;
actual registered funded Parquet profile/readerRange declaration; complete
selected source/artifact/phase/platform qualification; and HD15 native
Open/Activation/current-name/same-observed-object publication fences. Shared
`host.rs` and application call sites remain coordinator-sequenced. Source-body
deletion alone does not create a new native acceptance. The owner's separate
Sleep/Wake exception remains unrun and unpassed.


## Coordinator component verification — 2026-11-05

The matching Contract/Host checkpoint68c8dc29 and its boxed import-epoch
conversion were integrated without overlapping or discarding Core edits. The
first lib check exposed the bare-versus-Box proof mismatch; the corrected
import consumes the sealed Box before settling its original ledger. All role
quotes include the exact future epoch-proof allocation. Focused results:
Host retirement7/0, original producer6/0, retained Source11/0 and genuine
reader-preparation composition3/0.

The complete startup ledger then caught a real duplicate-epoch regression:
a second actual-epoch observation returned Ok rather than Closed after independent
WORK/VALUES retirement. Original replay assertions were preserved. Its panic
intentionally retained unfinished PROCESS/RUNNER debt and caused the following
four-slot case to reach Limit; that unchanged four-slot test passed1/0 in a fresh
process using the exact same compiled executable. A separate once-only epoch
latch fixes the replay without changing any ceiling. New mixed Import-join and
never-dispatched/already-released VALUES coverage preserves control independence.
The exact regression passed1/0, complete native startup12/0, supervisor4/0
with1existingignored and full Core1,486/0 with55ignored. Logs/source hashes are
retained in reader-core-checkpoint-r2-20261105-status.json and
reader-core-epoch-fix-20261105-status.json on the verification host. These are
component results, not a positive native qualifier. Unwired caller imports and
private-helper warnings remain honest unfinished bridge scope; no blanket lint
allow or successful profile was added. Full final strict/native checks follow
actual caller integration.
