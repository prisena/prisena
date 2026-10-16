# ADR-0168: Carry each connection's Jobs on one ordered channel

> [!NOTE]
> **Extended by
> [ADR-0181](0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md).**
> `FetchResult` also reads a Query's Run Evidence segment by chunk ordinal, and
> a canceled or failed Query that leaves claimable evidence sends its last
> snapshot once that evidence is claimed or discarded. Implementation pending.

- **Status:** Accepted for the owner-requested plugin platform plan (phase 9).
  Phase 9a added the channel beside `SubmitJob` and `PollJobs`. Phase 9b
  moved the Host onto it: the Workbench submits every Job on the channel and
  reads, cancels, answers and settles it there, and the shell's watch wakes on
  each pushed snapshot. Phase 9c removes what the channel makes unnecessary:
  9c-1 removed the Host's submission ledger and retirement, uncertain
  dispatch and ADR-0162's recovery; 9c-2 removed the unary Job calls and the
  Worker's submission machinery; 9c-3 removed what the WebView kept for
  uncertain dispatches.
- **Date:** 2026-10-04
- **Builds on:** [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md)'s
  Job states, queue, cancellation and result receipt, which stay as they are.

The Host learns what a Job does by asking. The shell's watch polls each
connection every 150 ms, so it sees a finished Job about 106 ms late (median,
[probe](../research/plugin-runtime-probes-20261002.md)). Every control call is
a separate RPC that can time out with its effect unknown, and about 3.1k lines
of non-test code exist for that:
- submission sequences, envelope digests and deduplication;
- the contiguous retirement watermark and its ledger on both sides;
- lookup of an uncertain submit, and fences against a late copy;
- ADR-0162's recovery after three poll timeouts;
- the Worker's receipt reconciliation window.

**One channel per connection.** The control lane gains
`RunJobs(stream JobRequest) returns (stream JobEvent)`. The Host opens it once
per connection and submits and steers every Job through it: submit, supply
credentials, cancel, acknowledge or discard a result, and release. Requests
are numbered in increasing order, and the Worker answers each with one
`JobAck` in the same order: an accepted `ControlAck`, or the gRPC status the
unary call would have returned. Between answers the Worker pushes the
snapshot of each of the channel's Jobs whenever it changes, with no
submission identity in it. The snapshot that shows a Job finished with no
result left to claim or discard is its last. Results still travel on the bulk
lane's `FetchResult`.

**Why not one stream per Job.** The control lane admits 16 concurrent HTTP/2
streams and buffers one 64 KiB message for each. A Worker may hold up to 1,024
unclaimed Jobs (`unclaimedResults`). Per-Job streams would need the limit and
the buffer budget raised about 64-fold. Otherwise new Jobs, and the unary
control calls behind them, would wait for a free stream. One channel also
orders each connection's Job requests, which per-Job streams do not.

**A channel Job.**
- It has no submission identity. The Worker does not deduplicate it, keep a
  submission record for it, or apply sequence fences to it.
- A request on the channel may name only a Job the channel submitted. A
  request naming a Job that is gone, as a settled one soon is, is answered as
  for any unknown Job.
- The Worker keeps the Job until the channel has sent its last snapshot. Only
  then may the Job be reaped, so the Host always sees how it ended.
- Release, and the channel's end, give the Job up as an owner release does:
  an unfinished Job is canceled and an available result is discarded, which
  releases a Session an Open published and nobody claimed.

**Failure.** A connection has at most one open channel.
- A request whose call context is wrong fences the Worker, as on any control
  call.
- Request numbers that do not increase, or an empty request, end the channel
  with `InvalidArgument`.
- The Host fails the connection when the channel ends while the connection is
  live. It also fails it when the Worker breaks the channel's order: an
  answer to anything but the oldest pending request, or a snapshot of a Job
  the channel does not report.
- A request the Worker does not answer within the control timeout fails the
  connection as well: every later request waits behind it, so this replaces
  ADR-0162's multi-step recovery with its final step.

**Measured in 9a.** The probe is in the Host crate's
`src/operation/job_channel/tests.rs`: in-process, debug build, two runs of 35
local Opens holding 10 to 260 ms, each Job measured once on the channel and
once polled every 150 ms on the same connection.
- From the adapter's return to the Host seeing the finished Job: a median of
  0.9 to 1.1 ms on the channel, every sample under 2 ms, against 83 to 110 ms
  polling (1 to 157 ms).
- Control-lane bytes per Job, from submission to its discarded result: a
  median of about 1,580 on the channel against 1,890 polling. Polling grows
  with the Job's length: about 1,865 bytes under 150 ms and 2,110 from 160
  to 260 ms. The channel sends only changes.

**Moved in 9b.**
- A Workbench Job record holds its channel handle. A reading is the last
  pushed snapshot with the Host's submission identity attached, so
  validation, retirement and the shell's events are unchanged. Dropping the
  last record of an unsettled Job releases it.
- A settled Job keeps its final reading after the connection is lost; an
  unsettled one reads as lost, as a failed poll did.
- A repeated submit of a prepared Job answers with the Job already recorded:
  the Worker no longer deduplicates.
- A submit the Worker leaves unanswered has failed the connection, so the
  dispatch fails as `workerEpochFailed` instead of returning `uncertain`.
- The watch still reads at least every 150 ms, which costs a channel Job no
  call. From the adapter's return to the WebView Channel's `completed`, the
  shell's watch probe measured a median of 0.87 ms (0.2 to 2.0 ms, 21
  samples), against about 106 ms when it polled.

**Removed in 9c-1.**
- The Host keeps no submission ledger: a prepared Job is numbered for the
  Window only, submitted once, and its record leaves the prepared set.
- A Window forgets a Job as soon as nothing is left to settle, instead of
  retiring submissions contiguously. ADR-0163's settlement receipts answer a
  retried acknowledgement or discard after that.
- No dispatch is `uncertain`, so the watch has no submission lookups, and a
  prepared Job canceled before its submit is simply dropped: nothing on the
  Worker needs fencing.
- ADR-0162's recovery is gone. A reading is local; a channel request left
  unanswered fails the connection.
- Owner and Session releases carry no submission fence: the Host gives up an
  owner's channel Jobs by dropping their handles.

**Removed in 9c-2.**
- The control lane has no unary Job calls: `SubmitJob`, `LookupSubmission`,
  `RetireSubmissions`, `PollJobs`, `SupplyCredentials`, `CancelJob`,
  `AcknowledgeResult` and `DiscardResult` are gone, with the messages only
  they used. The `submission` fields and the releases'
  `submission_fence_through` are reserved, and the snapshot message is
  `JobSnapshot`.
- The Worker keeps no submission ledger: no deduplication or envelope digest,
  no retirement watermark, no owner or Window sequence fences, and no 4,096
  identity bound (`unretired_submissions`).
- The Worker reaps a settled Job once its channel has sent the last snapshot,
  instead of keeping an acknowledged, discarded or expired result's Job for a
  receipt reconciliation window. A later request naming it finds no Job; the
  Host's settlement receipts answer the frontend's retries.
- The 256-Job poll page and its 64 KiB reply bound are gone; each pushed
  snapshot is still bounded alone.

**Removed in 9c-3.**
- A dispatch's reply is the Host Job id alone; a refusal stays the command's
  error. The `accepted`, `duplicate`, `fenced`, `unspecified` and `uncertain`
  dispositions and the submission sequence are gone, and every Job event
  names its Job.
- `cancel_format_submission` is gone: the frontend learns a dispatch's Job
  with its reply, and sends a cancel asked for earlier as soon as it does.
- The acknowledgement vocabulary loses `retired`, which only submission
  retirement answered; the proto reserves its number.

**Consequences.**
- After 9b, the Host learns of progress, credential requests and outcomes
  when they happen.
- After 9c, no Job request is left uncertain on a live connection, so lookup,
  sequence deduplication, the retirement watermark and its ledger, the
  Worker's receipt reconciliation and ADR-0162's recovery go. The shell's
  settlement receipts for frontend retries are a Host-to-frontend concern
  and are decided separately in 9c.
- Owner and Window fences lose their sequences in 9c. The Host releases an
  owner's Jobs on the channel, whose order puts each release after its
  submit.
- The proto descriptor hash is re-pinned; Host and Worker still rebuild
  together under `prisena-worker-protocol-v3`, which no release has shipped.

**Rejected.**
- One stream per Job: the stream limit and buffer budget above.
- A server-streaming watch beside the unary calls: snapshots would be pushed,
  but submit and cancel would stay uncertain and keep the deduplication.
- Raising the poll rate: it trades latency for wire traffic and keeps every
  uncertain call.

Current behavior is owned by [the plugin guide](../PLUGINS.md#the-job-channel).
