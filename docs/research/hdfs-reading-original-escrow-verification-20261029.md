# Original reading-operation and live escrow verification

Parent52e59b15fc7a255768a5a837e200d4deca65fa91 is the compiled Host ownership
source. This increment installs the independently reviewed reading candidate
patch9e2bb0a10ab4d834732591fe9ed0dde570ee8d7a9c7e29346443a1809e230d93.
The only context conflict is resolved by inserting `pub mod reading;` into the
actual current account, preserving both Host insertion blocks and its existing
test module. No stale whole ledger file is copied. Removing that sole18-byte
insertion reconstructs the entire current Host account byte-for-byte.

New reading.rs is SHA
383976db030216d121a02e73db3bd52d01f7cdaf66c1b3ca8d23ea670d5013dc.
Reader policy accessors become public without changing values or validation
bodies; its source is
2720a96317516fee431c90b4946588849c992b42e60229c3f62c434792887232.
All old15-second constructors, NN purpose mapping, original4031-byte test suffix,
locked package identities, capabilities and capsule/range/private wire remain.

## Implemented ownership and limits

`FrozenReadingOperation` retains the original start/absolute deadline under the
existing Detail15 s, Open/Preview60 s and Query300 s limits. The original
operation's Arc/mutex control is paid before construction in the same sole Host
aggregate. No range/handoff refresh, Reader-local/new global account or cap
increase is introduced.

`ReadEscrowPlan` sums and checks five actual private owning Permits under the
same aggregate/operation locks before one atomic commit. Reader crypto,
noncrypto, Format, quarantine and Host control all compete for the same original
128 MiB Job/256 MiB aggregate/count caps; crypto additionally fits16 MiB. Reader
requested byte/count limits also apply. The five Permit footprints are paid as
additional Host control. Existing original aliases keep their admission and
checkpoint semantics and compete for the same remaining headroom.

Remote commitment consumes the prepared owner before any ambiguous dispatch and
rechecks original current/deadline state with both locks held. Its noncloneable
Remote typestate conservatively retains the actual Permits/account aliases on
Drop. No refund constructor, JobAck/EOF receipt or retirement proof is added.
Permanent retained debit is incomplete interactive support, not a reusable read
implementation.

The Reader Budget remains only a frozen validated request. No cumulative
KDC/NN/DN/call/logical/stream share is assigned or burned by this increment.
Actual reservation-time Assigned/Spent snapshots are facts, not remaining
transport funding, quiescence or finalization. No native import, source witness,
private producer/refund authority or application action is constructed. Caller
quotes still require complete source/allocator/platform/native qualification.

## Checks actually performed

Locked/offline Rust1.98.1, one job, incremental0:

- Actual Core/macOS Tauri production check0; log SHA
  0c303289d5a5e82ae35236ec5cefcad1e30978ec42137b883269f94a1b286ee7.
- The original-deadline test passes; log
  ce37365f209593a756eb9d918d10b793c756bd588247efbc21333b9cdc8e9521.
  The first filter selected only this test; its actual output is retained.
- The five-domain live test was then selected by its complete name and passes;
  log9c132918575931e561fa3070e2a1501508e20e43703e661d16734557272d49c4.
  Together these two tests use nonsecret correlation metadata and the real
  original account, covering original deadlines, exact live deltas and
  prepared-only Drop returning to the same scoped operation baseline.
  No auth/IO/fake Funding is involved.
- Core production/test-target strict Clippy0; log
  e7497c6a519f88d1193073cfd9063308e53448eb0daadad75d1450d93275d49e.
- All three changed/new Rust files pass rustfmt; whitespace checks pass.

Actual production Worker with Parquet/Query/Generate checks0 against the new
contract; logfb60dc64d4dfd01c2dc3294646405b3339f599e83264305b6fb70b4087d5361f.
Core/Tauri production strict Clippy0; log
4467f64ef2c502390c7301022df26db658c2aa9e5f3a7a11261b7b9c092494ab.
Canonical wire:check0 and all eight engine-free Host/schema graph cases pass,
with respective logs e1c8409db409ef2a42c7c242d95ce95d9f8f0fb837d6f04856ebd583fd0adb22
and a2c989b2684807916ba9db606709af7003c33602e12733d5eb4804c2fdde7b94.

The16 contract inputs compute54f016c3833627e3 and current compiler build output
emits that same identity. This changes the source BUILD_ID. Compile checks are
not a verified executable pair; Host and Worker need the same actual rebuilt
source/artifact cohort before native use. Existing app/Worker binaries receive
no inherited qualification from this source-only admission.

The narrow independent source review found no remaining P1/P2 after its deadline
and Host-bookkeeping corrections. Actual native source admission, disjoint
transport funding/import, Reader production, retained Bytes/Arrow payment,
final physical retirement and interactive refund remain separate work. The
existing Worker source refusal stays intact. Native vault acceptance remains
deferred and no stopped auth/fault/replay/tamper/stress/sanitizer workload or
substitute ran. No native input, runtime authentication, Docker or raw service/
Reader log inspection occurred in this increment.
