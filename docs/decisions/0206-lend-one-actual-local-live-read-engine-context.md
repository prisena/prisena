# ADR-0206: Lend one actual local LiveRead engine context

- **Date:** 2026-10-24
- **Status:** Proposed; implementation, compiler/resource and native gates remain.
- **Scope:** Optional compiled local LiveRead context/pool/callback mechanism;
  current production adapters remain None and no table rows/profile is adopted.
- **Related:** ADR-0169 and ADR-0198–0205 remain intact.

## Context

ADR-0204 makes the real Job own local admission and retirement, but does not
construct an engine pool or context. A native table Preview needs its original
planning P before metadata/source constructors, actual W during execution and
last-alias accounting through rows encoding. A replacement context or second
pool would not establish that real Job identity. Passing a fabricated Query
settings snapshot would also attach unrelated Query policy to LiveRead.

## Decision

Evolve the existing one compiled SDK/native profile hook into a combined
resource core and typed engine options, rather than add parallel hook/registry
state. Resolve and validate it once for selected declarations during assembly,
outside runtime/account locks, and cache it in those declaration values. The
engine-free runtime hook returns the cached resource core and keeps sole
ownership of class/core compatibility, K slots and terminal seal/close.

Initial engine options are explicit threads, target partitions, batch size and
join batch enforcement. Reuse the existing supported runtime thread domain and
validate nonzero partitions/batch before constructing configuration. Disable
recursive CTEs through the existing central invariant. Local contexts disable
disk spill. This initial interface accepts neither arbitrary engine-key strings
nor a scratch/spill choice. No QuerySettingsSnapshot, resource cohort, execution
weight, Run, evidence writer, new setting/default or production value is created.

Use the same MemoryPool transaction implementation for actual Query and local
accounts through a private Query/Local account choice. Preserve Query constructor,
names/errors, local/cohort intersection, rollback and infallible-overcommit policy.
A local pool has exact compiled byte capacity and the actual runtime-minted
handle. It observes the same reservation in the inner pool and authoritative
account, without granting a second allowance. Fallible account refusal rolls
back prior inner growth; infallible local overrun is recorded in both before
fault fencing. The profile still supplies no hard transient-memory or RSS proof.

On the existing blocking adapter caller, correlate the actual local handle to
its original Job/Worker/epoch and cached core before engine/source construction.
Prepare one actual owned runtime, SessionContext and retained TaskContext Arc.
Lend exactly that Session/task/pool/runtime to a synchronous native callback
outside block_on, so native asynchronous preparation can use the same runtime.
Planning, scans and execution use those resources. No context/runtime/pool or
strong resource cycle may be cached in a Session/global store. Generated
Functions/Plugin forwarding serves the same callback; None keeps the legacy
execute path and constructs no new context. Query's existing executor, exact
physical-plan Arc and terminal evidence/settlement remain unchanged.

Centrally drop prepared context/task owners and join the actual runtime before
returning from every callback outcome, including unwind. Preserve the original
result/failure or resume the original panic after cleanup. No timeout/background
shutdown may substitute for actual blocking-task cleanup. The real Job runtime
then applies its existing zero-registration/byte seal and close before capacity.

Native source stop and final validation remain a separate producer obligation.
Before exposing source activity, create a nonblocking stop-on-Drop binding owner;
stop on failure/cancel/unwind and drain/verify required source on success. Retain
the original covered Session through actual queued/read-capable work and release
activity after source cleanup. Original P/W/source/control/Arrow/error aliases
must remain paid to their actual last Drop; no raw authority or second backend
is supplied by this borrowed context. Encode detached bounded rows frames while
source/value leases still cover arrays, then drop those owners before account
retirement. Detached bytes keep the existing result budget, not a hidden lease.

## Verification and remaining integration

Require real runtime-minted accounts through submitted Jobs, exact borrowed
Session/Task Arc/runtime/pool/options through planning and execution, original
P before constructors, fresh W per scan, actual MemoryReservation rollback and
infallible overrun, rows-frame/last-alias behavior, and unchanged Query accounting.
Check cached combined hooks, generated default/override callback dispatch and
malformed typed options. Every current native adapter must remain None.

Exercise actual binding/planning errors, panic/cancel, required-source mutation,
Session/owner release and real async/running-blocking cleanup before successor
capacity. A narrow private cfg(test) runtime injection may configure one actual
blocking slot to prove genuinely queued cleanup without creating hundreds of
threads; label that configured proof separately from normal production-builder
cases. It changes no public profile, environment control or production runtime
limit. Tests retain panic-safe release guards and bounded waits.

Run relevant full/strict/selection/generated/wire/frontend gates and fixed paired
native existing-caller regression. Existing noncooperative DataFusion operator
cancellation remains governed by the actual drain/epoch-fence policy; this
mechanism does not claim to fix or accept every operator's growth/cooperation.
Actual production P/W/M/K/engine profile, complete provider/metadata/DV/normalizer
constructor and task admission, Delta/Iceberg Preview/SQL and migration closeout
remain required.

## Separate implementation-evidence follow-up — 2026-10-24

The original94-line Proposed body above remains unchanged. The
[source-bound record](../research/local-live-read-context-snapshot-proof-20261024.md)
separates historical638+22-path evidence from fresh89f3befd on main586a724a:
Snapshot18/focused10, exact confined filters and five-format existing-caller
native compatibility/retained-Run/source-FD/normal-Quit pass. Every production
profile remains None. Current-parent13 standards pass separately; final review/merge remain
separate, and neither these results nor this follow-up accept a Some production
profile, complete native allocation budget, row provider or dependency graph.
The decision remains Proposed; this is a progress link, not a body/status rewrite.
