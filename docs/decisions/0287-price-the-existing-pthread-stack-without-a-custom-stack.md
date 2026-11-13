# Price the existing pthread stack without a custom stack

**Status:** Accepted private implementation refinement, 2026-11-07, within the
standing Reader implementation delegation. This qualifies no Source profile.

[ADR-0286](0286-own-the-existing-raw-jobs-thread-platform-storage.md) selects the
source-owned pthread replacement for the same raw Jobs role. Retain that role,
its existing queue, original funding and actual join requirements. Use an
explicit stack size and guard size through public pthread attributes, with no
application-supplied stack address. Keep the alternate signal stack application
owned. This refines the earlier choice of who maps the primary stack.

The selected Apple implementation separately handles a custom stack at join by
obtaining a semaphore that may enter the joining thread's cache. Avoid that
branch. Its non-custom-stack allocator maps the stack, guard and pthread control
storage together. Derive the complete request and rounding from the selected
source and SDK constants before creation. The public opaque structure size is
an independent bound; the disabled private equality assertion proves nothing.
Observed allocation sizes never choose the price.

After true pthread join and work/packet destruction, require every page in the
source-derived original region to be unmapped before returning its payment.
An allocated, reused, partially mapped or unknown region keeps the whole debt.
Release the application-owned alternate mapping explicitly. Preserve separate
physical retirement of packet/control owners and their original loans.

This adds no resource role, thread, task, queue, map, account, allowance or higher
limit. Remaining TLS/runtime/scheduler ownership, exact platform/source/artifact
binding and paired native workflow still need qualification. ADR-0267's native
UI metadata residual is unchanged and grants no thread-storage exception.

Primary references: [Apple pthread allocation/exit](https://github.com/apple-oss-distributions/libpthread/blob/main/src/pthread.c),
[Apple pthread join](https://github.com/apple-oss-distributions/libpthread/blob/main/src/pthread_cancelable.c),
and [the public opaque definitions](https://github.com/apple-oss-distributions/libpthread/blob/main/include/sys/_pthread/_pthread_types.h).
