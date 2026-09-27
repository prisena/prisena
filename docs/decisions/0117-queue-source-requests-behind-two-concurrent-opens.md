# ADR-0117: Queue source requests behind two concurrent Opens

> [!WARNING]
> **Scheduler and policy-capture timing partially superseded by
> [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md).**
> Workers own class-specific queues/capacity without per-Window Open/Query
> exclusion. Policies freeze at native request acceptance; fresh credentials
> still resolve after execution readiness. Queued cancellation, accepted source
> grants and execution budgets excluding queue time remain. The replacement is
> accepted but unimplemented; the following body and gates are historical.

- **Status:** Partially superseded by ADR-0142 on 2026-09-15 as scoped above. Historical status: accepted and implemented 2026-09-08. The owner selected two concurrent loads with additional requests queued. Local debug WKWebView concurrency/cancellation and required-size light/dark Browser Mock checks pass; existing remote/distribution gates remain separate.
- **Supersedes:** ADR-0051's single non-queued Open admission and ADR-0116's single-request ownership. Their capture, read-only, cancellation/drain and atomic publication requirements remain.
- **Plan:** [Multiple source Opens](../research/MULTI_SOURCE_OPEN_PLAN.md).

The loading Tab now makes an individual source's work visible, but both the
Workspace reducer and the native Workbench still reject a second Open. Every
accepted user request should instead receive a Tab immediately. The
native process scheduler admits at most two actual Opens across Windows and
queues additional source-ready requests. A Window owns its request records and
source authority; the process scheduler owns only permits and opaque tickets.
Queued requests own no CaptureRuntime or partial Session.

Progress, cancellation and completion are keyed by request, independently of
the active Tab. Completion replaces the matching Tab's current slot without
changing another Tab's focus. Queued cancellation prevents dispatch; active
cancellation releases a slot only after drain. Failures remain on the source's
Tab, and Retry starts a new request. Existing files' retained navigation and
unrelated close operations no longer depend on a global `opening` flag.

Queue time is separate from capture time and consumes no capture deadline.
Native freezes policy and resolves fresh credentials when actual work starts,
under the source authority already accepted for that request. The frontend
displays the native policy/deadline rather than inferring it from mutable
settings. The existing per-attempt budgets, shared remote transport/cache and
atomic published-Session admission continue to constrain real work.

Root freshness is therefore checked once, at acceptance, and not again. The
Explorer activation path used to re-check the Root generation and the entry's
source path after every await, immediately before capture. Under a single
non-queued Open that re-check was bounded by one capture; under this decision
the wait is unbounded, so it turned "another Tab finished first" into a failed
Open of an entry that never changed. An accepted request carries its own native
source grant — a path captured at acceptance, or an `AccessLease` plus object
witnesses re-acquired at dispatch — so the grant, not the Root's generation, is
what authorizes the read. Refreshing or removing a Root affects subsequent
discovery and subsequent requests. The re-check was disabled by a flag that
every caller set, leaving twenty-six call sites that read as guards and were
not; they and the guard have been removed rather than left to mislead.

The member-Open path has one pipeline, not two. `open_table_member_as_target`
and `open_paimon_data_file_as_target` cloned the parent Session and its format
arena before awaiting admission: bounded under one Open at a time, and under an
unbounded FIFO wait exactly the "keep the entire source Session pinned merely
for an opener" this decision refuses. They are removed, along with the two
staging helpers only they reached. `prepare_member_open` plus
`open_prepared_member` is the seam; it retains only the member's own witness, so
a queued member outlives the Session it was minted from. Its remote branch binds
a Credential Generation resolved at dispatch, which no in-crate test could
exercise while the bind built its transport internally; a `cfg(test)` transport
registry keyed by endpoint now supplies the fixture service there. It substitutes
transport, never authority: the lease still authorizes itself and is still
matched against the object it is bound to.

The implementation spans the Workspace reducer, native request coordinator,
process scheduler and Tauri source adapters. `get_open_requests` batches only
matching ids; temporarily unregistered ids are omitted and the frontend retains
their cancellation intent. Existing low-level single-attempt interfaces remain
for narrow native/test callers. The plan and Architecture document record the
implemented contracts and acceptance boundary.
