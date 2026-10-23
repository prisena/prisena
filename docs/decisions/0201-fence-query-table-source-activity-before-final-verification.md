# ADR-0201: Fence Query table source activity before final verification

- **Date:** 2026-10-23
- **Status:** Accepted for the optional SDK prerequisite; scoped source and
  affected native acceptance are recorded in the
  [report](../research/funded-table-source-fences-acceptance-20261023.md).
- **Scope:** Optional SDK Query source verification/activity primitives; no
  provider, native table rows, new production ceiling or Preview resource class.
- **Related:** ADR-0189, ADR-0195, ADR-0198 and ADR-0200 remain intact.

## Context

Classified held-member reads do not prove the Required namespace closure or
that all queued/running metadata, DV and data work has stopped. A dropped
awaiter is not a joined blocking closure. A success-only guard also cannot
clean up work started during failed preparation. Independent Query scopes must
not each spend an input's same four temporary directory-listing FD headroom.

## Decision

Reuse one private verification body for legacy capture and current Query
policies. Preserve Discovery versus Required semantics, held witnesses and
legacy ordering. Query verification borrows the covered input/current Job and
uses original planning P for listing/scratch/error overlap, never a second
CaptureRuntime allowance or W that planning does not yet have. Directory/stat
operations create no invented Metadata/Data payload-byte delivery.

Add one original-input inline AtomicBool/CAS verification slot, covered by the
original Open storage/audit. Every legacy/funded verification shares it. An
occupied slot refuses before a second listing; it does not block another Query
with an unfunded lock or grant another four descriptors. Existing joint root,
members and temporary headroom still apply. Waiting/retry is not implied.

For this bounded interface, one complete finite listing and one held-member
witness pair are each dispatched requests. Current Job attempt gates precede
each; completion/cancel/release/revocation gates run inside and after it. Expiry
does not retract a dispatched request. A phase-less traversal callback is not
claimed to identify individual opens/stats; per-syscall expiry would need a
separate interface and acceptance. No Open deadline/Job is retained.

All views share one irreversible lifecycle. Move-only activity registers before
scheduling, moves into the queued/running closure, and drops after its actual
reader/source cleanup. Reads themselves cannot start through escaped views
after close. The opt-in funded batch-source variant registers on actual execute
before the existing blocking queue, not inside the late factory or by holding
an active guard for the lifetime of a physical plan. It reuses the existing
producer/channel/loop; legacy zero/tiny paths keep their semantics.

Synchronous idempotent stop closes registration/wakes checkpoints before an
error/panic/canceled preparation's outer Runtime join. It does not join work.
Only the unique close/wait/final path can produce successful final verification;
stop-only/repeated calls cannot mint another final token. After actual queued
and running activities exit, require zero in-flight tickets and no accounting
fault or original source failure, then verify the Required closure with the
current Job and original input slot before successful publication. Cooperative
consumer/scope close is distinguished by the established owned signal, not
text/category guessing; genuine source/Job/panic failures remain failures.

Source quiescence and memory release are separate. Safe original Bytes/Arrow/
error aliases may remain charged after source work stops; actual Job terminal
QueryMemoryAccount.close_with_peaks still requires all registrations/leases to
be released. Native encoding/cleanup must respect both fences. No source fence
proves TaskCell/consumer death, deallocation of opaque runtime state or RSS.

Every new Arc/control/Notify/native lock and source-owned payload needs exact
prior original-P/W admission and eager selected native initialization before
publication. Use the existing source-derived layout policy, not guessed margins
or after-construction accounting. Errors keep their original typed causes and
leases; no scope/input/Runtime back-reference is hidden in output/error owners.
The real caller retains covering Session/Open admission through queued/readable
holds; bare Arc<FrozenTableInput> or Arc<S> alone is not a new retention grant.

## Verification and remaining integration

Require legacy and exact/one-less control/scratch/error tests, real Required
mutation and Discovery stability, original-input mixed/concurrent slot/FD
proof, actual max-one-blocking-thread queued/running drain, late-view/unique
final-token refusal, panic/error cleanup, and last-alias original-account
checks. Public native mechanism cases use real submitted Jobs, TableRoot
source authority, descriptor transport and actual local/Worker accounts;
scripted fixtures stay separate. Local Jobs grant no invented credential
expiry; any remote controlled-clock mechanism is labeled separately.

Native Session retention, one actual pre-provider Query context/Runtime, bounded
Preview resource policy, complete metadata/DV/provider/normalizer admission,
production ceilings, Delta Preview/SQL, Iceberg and migration closeout remain
required. These primitives alone grant none of that authority.
