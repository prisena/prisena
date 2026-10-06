# ADR-0171: Isolate bounded Worker diagnostic streams

- **Status:** Accepted owner phase4 direction, 2026-10-06; implementation awaits Lead review and native GUI acceptance.
- **Date:** 2026-10-06
- **Extends:** ADR-0170 Host-owned local performance captures.
- **Relates to:** ADR-0155 Worker composition, ADR-0165 descriptor authority, ADR-0168 Job channels.

## Context

Terminal-only timings cannot establish a span start or show a running stage. The
source-descriptor lane permits bounded waiting and tolerates malformed packets;
those semantics cannot safely carry optional diagnostics. Diagnostics must never
change a Job result, retire its business connection or broaden source authority.

## Decision

Use an optional inherited AF_UNIX datagram FD 202, separate from startup/control,
operation data and descriptor FD 198–201. Duplicate every spawn source above 202
before file actions. Keep confinement before startup reads; establish the optional
receiver only after sandbox success. Pair/configuration/action failures omit the
optional lane. The engine-free `prisena-worker-diagnostics` crate owns transport;
the pure contract owns its fixed-width private PSD1 wire.

Packets are at most 2048 bytes: 32-byte header plus at most 42 fixed 48-byte records.
Version, kind, stage, edge, reason, shape, counters and reserved bytes are closed.
Both socket buffers explicitly request 32KiB. No producer thread performs
diagnostic socket I/O or waits: each record is validated and enqueued, without a
lock, into one bounded 1,024-record queue, and only a full queue or an invalid
record is producer loss. The Worker's diagnostic thread is the only record sender:
each 10 ms turn sends at most 8 packets, each one nonblocking send. A batch that a
full peer buffer or the 500 packets/second source budget refuses is kept, in order,
for the next turn, so transient Host back-pressure delays records instead of
losing them. The receiver flood bound is 1,000 packets/second. Host receivers have
2,048-record queues.
Each receiver uses its own thread and wake stream, independent of business Tokio.
Host Off removes its diagnostic FD from poll, sends a generation-specific Stop,
and acknowledges the parked state before return. Worker control continues to
receive Begin/Stop while Off; renewed 610-second leases bound a dropped Stop and
cover the 600-second capture limit. Generation/sequence isolation and bounded
association/probe tables prevent reuse across captures or epochs.

Malformed/truncated/ancillary/flooded diagnostic packets retire only that socket.
SCM_RIGHTS is always refused. Darwin uses a bounded MSG_PEEK preflight: XNU peeking
sanitizes rights without installing descriptors; retiring the socket releases all
queued rights even with CTRUNC. Never scan or close unrelated process FDs.
Other supported Unix paths close every delivered descriptor before retirement.
The actual Darwin pipe-EOF unit test proves all 32 queued rights are released.
The kernel behavior is documented in XNU’s [socket receive/peek implementation](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/uipc_socket.c)
and [Unix-domain rights implementation](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/uipc_usrreq.c).

The socket supplies trusted provider/process epoch. Host-accepted Job mappings
supply owner, Job and one accepted-attempt identity; Worker self-reported owners
never exist. Records of a Job not yet associated wait at most 1 second within 256
packets while the rest of their batch proceeds; only they count as lost after it.
32 endpoints and 1,024 Jobs each are bounded. Native CLOCK_MONOTONIC is placed only after an
outstanding generation-specific probe echoes Host-send/Worker-receive/Worker-send,
with Host-receive completing the proof. Export only relative offsets and a
conservative round-trip/anchor uncertainty, never an absolute clock or real ID.

Real begin/end scopes keep distinct IDs and stage coherence. Missing begins stay
unplaced; missing ends retain the real begin but never infer duration to cutoff.
Only an observed end beyond cutoff proves a clipped running lower bound;
Retirement closes affected open scopes; loss-only missing ends can be repaired
by a genuine observed end. Incomplete ends are partial. Bootstrap generation 0
is default Off: late enable never recreates sandbox/spawn starts. Read/decode
interleavings and aggregate two-call planning are summaries, not invented spans.
Queue causes are an observed reason set at scheduler decisions, never overlapping
additive time. Query/account and Worker/cohort peaks come from the same reservation
ledger, not RSS or operator peaks. Spill count/bytes/rows come from typed metrics
on the exact executed physical Arc, with shared-node dedup and traversal bounds;
rows are bucketed, structural count and bytes exact. Late enable/failure/cancel
keeps partial or unavailable evidence. Existing always-on terminal timing remains
explicit; this decision does not claim total Off zero overhead.

## Consequences

Captures retain the existing source/global record quotas, 8 MiB conversion arena,
16 MiB single-JSON export, owner controls and native-only save path. Stop parks the
receiver and drains its already-received tail; in-flight loss is explicit coverage.
A Worker-bearing snapshot holds the bounded one-second cleanup window before
freezing. Watching continues while a snapshot drains and clips later ends to its
fixed cutoff. No new Tauri permission, upload, tracing subscriber or business
high-frequency gRPC record is introduced. Phase5 performance baselines and native
GUI acceptance remain separate work.
