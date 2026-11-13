# Retire event and channel controls in one original future

**Status:** Accepted private ownership direction, 2026-11-07, under the owner's
standing Reader implementation delegation. This changes no resource boundary,
account, allowance, Source qualification or positive profile.

An event scope cannot also own its shared epoch queue. The shared Channel owns
the queue, while its operation retirement Node waits for event aliases. Making
the queue retain that event scope would leave both waiting for the other's
physical destruction. A completed task or weak-reference failure cannot break
the cycle or refund either actual owner.

Keep the existing original future's single parent reservation, capacity, used
amount and loan count. Record two independent physical facts: event controls
gone, and raw channel controls gone if that source was actually registered.
Registration occurs once while the actual original is current, after source
construction loans have been acquired and before the fixed constructor. It
creates no money or renewed deadline. Unused potential channel capacity retires
with the event without inventing a channel physical-free receipt.

The raw structural scope holds only the same original's data-only bank reference;
it holds no event scope, Preparation, Node, Channel or runtime back-edge. Its
keeper lives in the existing epoch registry. Only the exact source-owned queue,
Channel and persistent control families may use it. Each operation's body,
request, response and DTO keep that operation's independent payer. Event closure
stops event construction; registered, already prepaid epoch structure has its
own closure. Both registered physical domains and all original loans must retire
before the one parent can return.

The actual Channel has an outside owner in the existing registry. Successful
consuming Arc retirement must precede deep field/backend destruction and return
of its own construction loan. Destroy its connection weak reference before the
outer root's weak-retirement check. Then retire the raw Scope Arc/keeper and the
registry's final weak backing. Finalizer working loans return last, outside all
retired carrier/helper frames. Counts can refuse a retirement attempt; only the
actual source's physical free can prove one.

Known quota refusal before construction preserves the original state. Unknown
ownership, poison or panic retains the whole real debt. Late actual watch,
reply, body or queue aliases trigger finite cleanup through the existing owner
route; no new task, polling loop, map, queue or universal ScopeRef Drop protocol
is introduced. Verify genuine-original domain conservation separately from the
actual last-alias/worker-reap/Channel/backend System and native workflow tests.
