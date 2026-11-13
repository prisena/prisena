> **Financial ownership refined by [ADR-0274](0274-own-prejob-replay-state-on-one-original-until-epoch-reap.md), 2026-11-06:** The SAME persistent dispatch word has one first-original loan until genuine epoch reap; it is excluded from BootstrapValues and later base charging. The accepted protocol body below stays verbatim.

# Order original pregrants with a connection-local ordinal

**Status:** Accepted private protocol refinement, 2026-11-06, by the coordinator
under the owner's standing HDFS delegation. This replaces only ADR-0259's
pregrant version/extent and adds bounded replay state. Implementation, source,
caller and native qualification remain open; no Source or Some profile is enabled.

The actual original pregrant nonce is random. After Submit consumes its pre-Job
record, a scalar high-water mark cannot reject a replay of that random nonce.
Keeping only 64 remembered nonces either forgets old replays or prevents further
sequential Opens. Use an explicit connection-local dispatch ordinal instead of
an unbounded history, a silently evicting cache or a reinterpretation of Source
Epoch. Source epochs may be legitimately issued concurrently and arrive out of
order across connections.

The pregrant is version 2, exactly 144 bytes including its 4-byte length. Keep
`PRMPREG1` and the existing field offsets through whole input extent at
128..136; the length prefix is 140 and 12..14 contains version 2. Add one
nonzero big-endian `dispatchOrdinal:u64` at 136..144. Version 1 is refused.
Metadata still has exactly one descriptor right; Ready/Rejected have none.
Replies repeat the full original tuple including the ordinal. Random original
nonces, sealed header digest, full original identity, independent profile and
physical ownership checks remain mandatory. The ordinal creates no allowance,
source authority, accepted Job, refreshed deadline or source-generation proof.

The Host assigns each ordinal once under the existing descriptor-send mutex
for the actual authenticated connection/epoch, before its first send attempt.
It never wraps or reuses a consumed ordinal. A definite WouldBlock may retry
only the same original frame and ordinal; a successful send is never resent.
Abandoned attempts may leave gaps. Exhaustion or unknown delivery refuses under
the existing original custody rules, without silently replacing the epoch.

The Worker drains all native descriptor traffic through the SAME RuntimeState
and existing control pre-read path. Ordinary descriptor claims cannot compete
by receiving and discarding native frames: after this drain they claim pending
ordinary rights only. Before constructing variable native owners, the Worker
requires an ordinal strictly greater than its connection-local high-water mark
and consumes it even if subsequent original/profile admission refuses. Fixed
raw framing/rights handling still closes rejected rights. Duplicate, stale,
zero and out-of-order ordinals are refused. Only the actual same authenticated
lane/epoch establishes the high-water mark; a received integer is insufficient.

The scalar and concrete registry storage are source-enumerated structural
controls. Before base installation, only the first genuine original pre-Job
may temporarily fund preparation; subsequent persistent storage is covered by
the same typed connection base under ADR-0266, never refinanced by old Opens.
Active pre-Job records share the existing total 64 pending-descriptor ceiling;
full capacity refuses without evicting an already admitted original. Submit
consumes and reuses the SAME original plan once, and its actual pending node
is freed under the original custody rules. No tombstone per completed Open is
kept. The scalar persists until actual connection teardown. Active-four,
outstanding-64 and shared byte limits remain unchanged.

Required gates include codec/version/extent/rights/full-echo negatives,
failed-send retry identity, stale/replayed/foreign/out-of-order/zero/exhausted
ordinals, ordinary claim/native pre-read competition, cancellation and failed
admission, more than 64 sequential Opens on one connection, unchanged concurrent
capacity, and actual node/base destruction before original credit. These gates
must pass in the real caller/source cohort before positive selection.
