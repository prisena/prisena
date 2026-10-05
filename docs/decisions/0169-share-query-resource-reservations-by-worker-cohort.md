# ADR-0169: Share Query resource reservations by Worker cohort

Accepted 2026-10-05. A plugin's Worker now shares optional Query memory
reservation capacity and weighted execution units, while preserving each
Query's own memory limit and runtime. The settings and lifecycle cross the
native Host, contract, Worker scheduler, engine and immutable Run; one
cohort barrier prevents accepted work from silently adopting a new resource
policy or overlapping independently capped old and new pools.

## Reservation and execution semantics

`workerJobs.queryMemoryMib` is null (no additional shared constraint) or
256–65,536 MiB. `workerJobs.queryExecutionUnits` is null or 1–256 units.
Both default to null; existing Query settings, concurrency and timeout
defaults remain unchanged. The scope is one plugin's Worker process, not
all plugins or the application.

A Query's validated, frozen `queryEngine.executorThreads` is its execution
weight. Admission rejects a weight exceeding the target capacity instead
of clamping it or accepting a permanently unstartable Job. Running and
credential-wait Jobs retain their units through execution drain and main
runtime finalization. Units describe Query execution scheduling, not CPU
quota or a process thread limit: k=1 uses the caller, k>1 has async workers
and the caller, nested blocking has its existing separate 512 maximum, and
preparation/finalization are additional.

The assembled adapter owns one authoritative, engine-free reservation
ledger. Each Query's DataFusion RuntimeEnv wraps its existing local pool
with an account in this ledger; no engine dependency enters the Host,
contract or common runtime. Consumer identity is DataFusion's ID, not its
name. A split/new-empty reservation shares its original registration.

`try_grow` must satisfy both per-Query and shared capacity. A failed shared
request rolls back local growth before returning typed ResourcesExhausted;
operators may spill/retry. A final failure does not infer local/shared cause
from text or an earlier refusal, and recorded source errors retain priority.
DataFusion 55.1's `grow` must succeed: it is accounted honestly and may
exceed capacity. Overcommit blocks new Query admission/starts until existing
work shrinks; an event wakes queued work without requiring a new submission.
Ordinary capacity exhaustion/overcommit never kills the Worker.

## Cohort transition

Only a real change to either new value starts a barrier, including increases
and null transitions. ACK confirms the latest target promptly, while typed
status separately reports target, effective policy and draining Query count.
All previously accepted nonterminal Queries, including queued, awaiting
credentials and canceling Jobs, complete under the effective cohort. New
Queries are temporarily rejected; other operation classes and result claims
continue. Pure unclaimed results do not hold the barrier.

After the last old Query cleans up and finalizes, terminal/account/permit
release and activation occur under the scheduler state lock. Latest target
activation requires no remaining accounts, registrations, memory or units.
Updating the target replaces it; withdrawing to effective values removes the
barrier without rewriting frozen Runs. Unrelated settings do not cause a
barrier. An increase can wait behind an arbitrarily long Query because the
existing default has no execution timeout; Settings states this explicitly.

Rejected alternatives were resizing a live pool (which could make accepted
work suddenly fail), creating a second pool (which could spend both old and
new maxima), and waiting for drain before ACK (which could time out control
calls). The uniform barrier favors simple, truthful accounting over immediate
application of an increase.

## Cleanup and scheduling safety

The exact executed plan supplies terminal metrics before every plan,
context, stream, provider and source guard is released. Source validation
remains inside the Query runtime; its synchronous drop joins its own tasks
and blocking workers. After execute returns from spawn_blocking, the common
runtime independently verifies zero reservations and registrations before
preparing/finalizing the result, including cancellation, error and unwind.
The account is retired before normal terminal/permit release. A retained
HashJoin plan can retain a real reservation after its stream/context end;
`drop(runtime)` alone does not establish zero memory.

Nonzero cleanup, poison or checked-accounting mismatch fails the Worker
epoch before normal terminal publication/capacity release. It preserves the
last trustworthy counts rather than treating an invariant fault as ordinary
exhaustion or pretending memory was freed.

Within Query, owning Windows keep FIFO and B1 rotation. The first head that
cannot fit is protected with max(P−1,0) bypass credits for the P pending
Windows at that moment. Actual starts, including credential wait, consume
credits; new arrivals cannot renew them. Exhaustion withholds further Query
starts until the protected head fits; other classes remain eligible. No
running Job is preempted. Effective activation, disabling units, target
withdrawal or a real Query concurrency change resets protection; a pending
resource target retains the old cohort's protection.

## Evidence and boundaries

Runs freeze only their accepted cohort, limits, revision and weight. Shared
usage is a separate explicit ACK reading scoped to producer, exact epoch and
revision, ordered by a monotonic reading sequence. Settings opening/Refresh
reads the current ACK; unavailable/stopped/stale Workers show unknown rather
than zero. Resource status is not a Job polling API or persisted runtime state.

Memory capacity covers engine reservations, not Session retention, metadata
arrays, decoder buffers, result pools, allocator overhead or RSS. Execution
units do not bound total threads/CPU. Existing result reservation bounds
remain separate. Shared executors, RSS watchdogs, automatic kill thresholds,
scan/disk budgets and new defaults remain deferred.
