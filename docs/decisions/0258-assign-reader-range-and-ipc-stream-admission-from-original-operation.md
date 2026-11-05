# Assign Reader range and IPC stream admission from the original operation

**Status:** Accepted policy, 2026-11-06, by the coordinator under the owner's
standing HDFS decision delegation and instruction to finish Stage F. This is a
bounded admission decision, not an implementation, cost quote, support
measurement, successful Source/profile qualification or native acceptance.
ADR-0249's accepted body remains unchanged.

The Reader Grant already carries a range-request limit and cumulative range-lane
plus terminal IPC bytes, but the original Host reading ledger must own those
assignments before the Grant exists. IPC-live ownership, HDFS socket-stream
admission and fixture values cannot supply that missing original assignment.

1. Select versioned `reader-range-ipc-v1` policy for initial Stage F: preserve the
   existing contract maximum of **20,000 range requests** and choose an
   independent cumulative **64 MiB range-lane plus terminal IPC ceiling per
   original reading operation**. The 64 MiB value is chosen finite admission
   headroom, not a measured requirement or a memory price. It does not adopt the
   earlier fixture's 32 MiB value and does not change a live-byte, IPC-live,
   task, queue, Reader, NN or DN ceiling.
2. The actual original per-reading account owns range/IPC assignment and spending
   state before any Grant. Native selection takes no more than the smaller of
   the actual remaining original assignment and this selected policy ceiling.
   Grant decoding, a descriptive profile, an equal number, a new Reader-local
   counter or an existing Source cannot create another allowance.
3. Delegation is one-way Host → Reader → Format, under the same original
   operation/source/Job/epoch/readiness and earlier absolute deadlines. Burn
   original assignments before private dispatch; actual range and control IO
   debits its request count and complete stream bytes before IO, including
   framing/header bytes. Preserve the existing **1,640-byte terminal reserve**
   for Finish input, range terminal output and the Host report. Payload cannot
   borrow terminal capacity. No handoff, retry, Drop, ACK, cancellation, new
   alias or unused subshare resets, refunds or recredits cumulative admissions.
4. Cumulative range IPC remains separate from original Host startup/private
   delivery and notification-control traffic, IPC-live backing ownership and
   HDFS NN/DN socket traffic. Those owners retain their own original payments
   and actual retirement. Earlier deadlines, NN calls/attempts, HDFS streams,
   decoded-byte assignments and live headroom may independently refuse work
   before this policy is exhausted; no domain lends its unused capacity.
5. Format IPC-live ownership is disjoint inside the same original Format total:
   Q retains its full unchanged IPC floor on the Q owner; Format WORK/control
   and output IPC retain separate shares on their matching owners. Output IPC
   cannot borrow Q. Existing non-native component fixtures may explicitly have
   zero Q IPC; actual native profiles must supply and prepay the real shares.
6. Keep original SourceRoot and each reading operation independent. Later
   supported reading operations would need their own genuine original account,
   assignment, readiness and partition under the retained Source; they cannot
   remint SourceRoot or reuse the initial Open's budget/pregrant. This decision
   enables no later Preview/SQL read and does not broaden Stage F Open/Document.

Required implementation gates include refusal before mutation or IO; repeated
assignment and post-Drop replay; complete framing and terminal reserve; exact
original account/source/Job/epoch/deadline correlation; overlapping aliases and
failure/panic/cancellation; Q/WORK/output IPC disjointness; unchanged Local/S3
behavior and ceilings; source-selected actual import/caller/transport ownership;
full source/artifact/cohort checks and the fresh paired native workflow. Actual
physical retirement and admission accounting remain distinct facts. No Source
or positive profile constructor opens merely because this policy is recorded.
