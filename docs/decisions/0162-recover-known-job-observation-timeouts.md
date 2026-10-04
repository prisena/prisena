# ADR-0162: Recover known-Job observation timeouts before abandoning execution

> [!NOTE]
> **Superseded by
> [ADR-0168](0168-carry-each-connections-jobs-on-one-ordered-channel.md).**
> The Host reads each Job from the snapshots its connection's Job channel
> pushes, so a reading cannot time out, and a channel request the Worker
> leaves unanswered fails the connection. Phase 9c of the plugin platform
> plan removed this recovery.

- **Status:** Accepted for the owner-requested plugin reliability implementation
- **Date:** 2026-10-02
- **Extends:** ADR-0142's distinction between an RPC lifetime and a Worker Job;
  ADR-0155's Host-owned Job watch and terminal Channel delivery

## Context

A `PollJobs` control timeout does not prove that its Worker or Job stopped.
Previously the Host watch converted that error immediately into a terminal
Channel failure and removed the observer. The frontend then removed its active
Query and ordinary cancellation entry, although the Worker could continue
executing under the same live epoch. A bounded transport call must not orphan
the longer-lived operation it observes.

## Decision

For a known Job, keep its watch and cancellation route through an isolated
observation timeout. Send no invented progress or terminal outcome and never
resubmit the operation. A successful read resets the consecutive timeout count.

After three consecutive observation timeouts, request cancellation of that
exact Job and continue observing. Retry only this idempotent cancel if its
acknowledgement times out; stop sending it once acknowledged. Ordinary user
cancellation retains its existing failure semantics. A real terminal reading remains
authoritative, including a success that won the race with cancellation.
Cancellation is not evidence that the Job has drained.

Bound unresolved recovery from that cancellation attempt by the Job's frozen
cancel-drain allowance plus two maximum control-call allowances. The current
maximum control allowance is 60 seconds; with the default 30-second drain the
recovery allowance is 150 seconds, and with the maximum 300-second drain it is
420 seconds. This conservative allowance avoids shortening recovery when
Settings changes the per-call timeout. An independent watchdog enforces the
allowance without waiting behind a batch read, credential resolution or a
cancel RPC. It is a scheduling deadline, not a hard real-time guarantee.

If recovery remains unresolved after the allowance, close the original
connection's real lanes and fence its epoch before ending the watch with an
epoch failure. Bind this action to the watched Job and expected Worker binding;
it cannot target a newer Retry epoch. A cached, verified terminal result wins
over fencing, and source revocation and owner closure retain their own outcomes.
The terminal check and connection close are atomic against other Host readers;
removing a watch stops its watchdog. Existing supervision owns process-group
cleanup and reaping. Other Jobs in that shared plugin process can be affected
only by this final epoch fence, not by a single observation timeout.

Owner closure, source revocation, protocol failure and actual epoch loss keep
their own existing terminal semantics. This decision does not yet change
unknown-submission reconciliation or credential resolution/supply. It adds no
WebView polling, payload fetch, wire field, permission or automatic replay.

## Alternatives and consequences

Immediate failure abandons possibly live work. Unlimited observation retries
leave no bounded end when a connection is nominally live but cannot answer.
Killing a shared Worker on the first timeout overreacts to a transient failure.
Resubmission risks duplicating execution or generated output. The selected
sequence preserves ordinary recovery first, then cancels, and uses epoch loss
only when the original execution can no longer be safely observed and drained.

The fixed retry threshold is Host recovery policy, not a plugin capability or a
new persisted setting. Tests must cover one-shot recovery, count reset,
cancellation and its real terminal, recovery expiry, owner/epoch failure and
old-versus-new epoch identity. Native functional checks are recorded separately;
this decision itself is not an acceptance result.
