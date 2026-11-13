# Bind native PING wakes to their original descriptors

**Status:** Accepted private binding direction, 2026-11-06, by the coordinator
under standing owner delegation. Implementation, exact source/caller/physical
and native qualification remain required. No Source/Ready is opened.

The selected private HTTP/2 PING has eight IPC bytes on stream zero. A fixed
PRMPWAKE payload cannot identify its genuine original. First/last pending,
connection-control Role or a structural-base lease cannot pay those bytes.
Keep the existing PING envelope/connection/task and replace its opaque payload
with `first8(SHA256(domain || purpose_u8 || SAME_frozen_encoded_descriptor))`,
where domain is `prisena/native-ping-selector/v1`. Purpose 1 names the actual
Control metadata version-2 144-byte frame, purpose 2 the actual Control 512-byte
base Prepare frame, and purpose 3 the actual Bulk retained-current prelude.
No re-encoded JSON, new nonce, money or source authority is introduced.

The selector only indexes an already validated original. Resolve it uniquely
against actual source-origin, genuine Control/Bulk lane, full original descriptor
identity and unchanged deadline. Zero, collision, replay, wrong lane/origin or
unknown identity refuses; never choose an arbitrary pending entry. Distinguish
the metadata/base phases even if pre-read drained both before the first PING.
Consume each wake once. Reuse the existing single pending-PING slot, waiting
for its actual release before another purpose; do not add a queue or helper.
ACK repeats the exact selector and retains the SAME original scope. Neither
PING ACK nor descriptor Ready proves physical retirement.

Read the fixed nine-byte structural prefix, then only eight selector bytes into
actual prepaid fixed staging before any native payload copy, allocation, Ping
materialization or queued ACK. Select the genuine original before creating or
copying native payload. The source must explicitly report Bound, known-ended
Discard or actual invalid/fatal disposition; it cannot turn None into an
ordinary unscoped fallback. Known cancellation/expiry consumes/discards without
ACK/native constructor or deadline reset and preserves ordinary Local/S3 work.
Unknown/forged/collided messages keep real original obligations and the explicit
protocol failure policy.

Use a real shared source-owned selector staging type including its read-position
control, actually held by each Control/Bulk receiver across partial polls. Its
complete actual Layout and IPC8 are paid independently once by the first genuine
original before metadata delivery and retained until matching actual epoch
reap. Each physical receiver has its own actual slot; later Opens do not repay
the same storage. This is separate from ADR-0274's high-water word. Existing
poll-stack scratch or the nine-byte prefix cannot be relabelled as this persistent
IPC backing. Count it explicitly in the unchanged warm baseline and ceilings;
no new account, allowance, FD, connection, task or payload cache is granted.

Required gates cover exact selector domains, descriptor/phase/full-original
binding, collisions/zero/replay/expiry, fragmented prefix and selector reads,
no copy/allocation before binding, ACK same-original ownership, ordinary
compatibility, pressure and physical-free ordering, plus compiled source/caller
mutants. Financial-only partial installation under ADR-0276 remains unable to
emit full Ready or authorize reading.
