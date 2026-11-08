# Transfer fixed native metadata cancellation without fabricating ACK

**Status:** Accepted lifecycle direction, 2026-11-07, by the coordinator under
standing owner delegation. The fixed Core caller and finite registry tests
compile/pass; concrete native sender, cold acquisition, actual Reader workflow
and all Source/Some gates remain independently unfinished.

A fixed native metadata entry reuses its existing original Intention task and
four-slot runner. It has no generic async ACK waiter. Dropping the ordinary
request would cancel that same queued task; forgetting it would lose the
cancellation obligation. Select a distinct move-only pre-ACK cancellation owner,
created only after the actual same early task and paid same-original Source/sink
are verified and actual registry submission succeeds. This transfer proves no
ACK, Job, Ready, work exit or credit.

The actual pending Opening/Source owns that obligation until the genuine Job ACK
is recorded under its original Window fence. A foreign task cannot take it or
disarm it. Submission failure does not transfer responsibility. Source End,
Window close, refusal, unused input and owner Drop close the same original
admission and mark/cancel/wake its real fixed runner exactly once; the registry
continues owning and joining the actual task and retaining its original debt.
No Workbench/funding lock may synchronously destroy queued capture/Source fields;
the existing runner performs that physical cleanup. A fast real ACK and late
transfer use the same task identity and an actual recorded acknowledgement fact.

Only the fixed native queued capture and Source route may hold a Weak reference
to the ordinary Workbench to avoid pending/control/capture/sink/Workbench strong
cycles. Normal dispatch preserves its existing strong Workbench lifetime. No
Task, Source, ChannelInner or original loan becomes weak or raw. Actual execution
upgrades Workbench only on its same task stack. Window-state destruction retains
its cancellation duty; a failed Weak upgrade alone proves neither cancellation,
join nor refund. ACK hands cancellation to the genuine accepted Job and disarms
the pre-ACK owner, without returning work/control fees.

The source quotes complete actual capture and moved selection/String/Vec backing
before taking ownership or native use. Neither a readonly original reference,
callback, echo nor the transfer type creates money. No new queue, task, actor,
FD, account or allowance is introduced. Required tests include failed submission,
foreign/same task transfer and ACK, queued Window/Source loss before ACK, fast and
late ACK, exactly-once cancel/wake, real join before debt release and absence of
strong ownership cycles. The actual native fixed caller and complete Reader
acceptance remain required before activation or merge.
