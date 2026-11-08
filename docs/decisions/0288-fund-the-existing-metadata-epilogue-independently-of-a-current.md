# Fund the existing metadata epilogue independently of a Current

**Status:** Accepted private implementation source choice, 2026-11-07, under
the standing Reader implementation delegation. Qualification remains required.

ADR-0260 separates producer end, value retirement and physical control
retirement. A Retained Current's final ControlRetired notice cannot retain the
same Current's native ledger entry through its own future loan: that would
claim control retirement while its account control still lives. A borrowed
`send_native_reply` slice does not establish payment for its frame or work.

Reuse the single existing `RuntimeState.retirement_control` slot and its
existing descriptor sender/retirement driver. Select a passive common slot
representation for Reader retirement and internal Current Busy/Values/Control
states. Only private physical consumers may create positive Values/Control
facts. No received magic, payload quantity, empty slot, callback, EOF or ACK
creates those facts. Backpressure restores the same slot.

Pay this fixed source family from the existing epoch Shared structural
partition: Core's existing HDFS aggregate persistent reservation, carried by
its actual Worker base lease. It is independent of Open/bootstrap and every
per-call Current, with no new account, allowance, queue, task, descriptor or
higher cap. Quote the actual slot, driver value and common proof/encoding work
from source getters before first native use. IPC is a marked subset of the
same byte claim. The source's maximum overlap is three simultaneous serialized
1024-byte buffers; record 3072 IPC bytes in both independently compiled censuses
and their digest. Ordinary structural requests still admit no IPC payload.

A private borrowed permit checks the actual epoch base record, Runtime and
ledger identity, context, origins, nonce and compiled profile before using that
already paid work. The Current's real callback/Task/source/cancellation controls,
Pending box and native ledger entry must physically disappear before its final
Control fact can be encoded and sent. A late alias keeps its actual original
debt. This supplies neither a Source nor permission to read or reacquire
credentials.

The epilogue payment outlives BindingBox and the slot. `JobRuntime` and its
inline `RuntimeState` can remain alive through h2/observed streams, Task handles,
strong aliases or Weak controls. Keep the actual entire owner when uniqueness
is unavailable. The existing outside run consumer may return this payment only
after real Arc-shell, mutex, state and deep-field destruction; any unsafe
physical acknowledgement belongs only to that consuming leaf. Panic or unknown
ownership retains the original debt. A sole authenticated Worker reap remains
a separate fact and replaces no Host physical retirement.

Required verification covers exact source/census/digest agreement, simultaneous
byte/IPC limits, refusal before construction or mutation, foreign/stale permits,
actual Current/Entry/control and Runtime last-free ordering, late strong/Weak
aliases, descriptor backpressure, ordinary Reader/Local/S3 compatibility and
the same paired native workflow. No Source8 constructor or Some profile follows
from this choice or its component tests. ADR-0267's UI residual is unchanged.
