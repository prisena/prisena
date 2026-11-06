# Bind retained current before HTTP/2 header allocation

**Status:** Accepted design direction, 2026-11-06, by the coordinator under the
owner's standing HDFS delegation and instruction to finish Stage F. This refines
ADR-0260's private prelude. Source implementation, complete ownership, exact
pinned-source/caller qualification and paired native acceptance remain gates;
no Source, Some profile, payment or native acceptance is created here.

## Context

The actual retained-projection RPC uses the existing Bulk HTTP/2 connection.
Its HPACK, HeaderMap and stream constructors can run before the complete
Protobuf body or its SHA-256 is available. With concurrent ordinary and native
requests, neither the first pending current nor a later decoded transfer ID
identifies the genuine original payer before those allocations. A body digest
remains required but cannot repair that ordering.

## Decision

Use one genuine typed HTTP/2 stream reservation from the SAME existing Bulk
writer for the actual native RPC. The real original current pays its complete
reservation/controller construction before creation. The reservation binds the
actual connection and its next real client stream ID; only that native request
can consume it, once. The Host sends Prepare and observes genuine Ready before
emitting that RPC's HEADERS or body. Retain the existing paid same-task bootstrap
wake; add no connection, request, RPC, lane, endpoint, FD or task for preparation.

Version 2 of the private `PRCPRE01` prelude remains exactly 1,024 bytes. Preserve
ADR-0260's first 813 meaningful bytes and append one big-endian `u32`
`reservedStreamId` at bytes 813 through 816. The meaningful prefix is now 817
bytes, followed by 207 zero bytes. Version is 2; old version 1 is refused. The
stream ID must be odd, nonzero and at most `0x7fffffff`. Include it in the complete
current-tuple comparison. Preserve the ordinary transfer-ID/counter meaning;
do not hide stream IDs in strings or reinterpret reserved bytes without this
versioned contract. Every kind still carries zero descriptor rights.

Bind the existing connection-epoch descriptor to the actual reserved connection.
A Worker epoch cast, constant, peer echo or equal amount cannot replace that
native proof. The reservation cannot migrate across connection replacement or
retry under a new identity. An unused reservation burns its stream identity;
physical local cleanup is independent of remote retirement and cannot fabricate
an accepted RPC or a refund. Never send an idle-stream reset as a substitute for
that local proof.

The Worker selects the matching genuine current using the actual connection and
stream ID from the fixed nine-byte HTTP/2 frame header BEFORE entering HPACK,
HeaderMap or stream allocation. Its pending current must already have the real
Host binding, one reused Worker ledger issuer and all applicable original fees.
Unknown, wrong, stale, duplicate or unbound native streams refuse before those
constructors. Neither the ID nor the prelude itself issues money. Validate the
complete Protobuf extent/hash and existing tuple again at the actual raw decoder
boundary; re-encoding a decoded message is insufficient.

All original live/IPC limits, independent physical retirement, sealed finite
future escrow, real Worker reap rules and ordinary protocol coexistence from
ADR-0260 remain. This change does not qualify Open's persistent Control stream
or replace ADR-0259's separate ownership and producer-order proof.

## Required verification

Exercise real reserved IDs and connection replacement, before-HEADERS ordering,
concurrent ordinary and multiple native streams, wrong/replayed/unconsumed
reservations, cancellation and partial writes, before-HPACK payment, raw-body
hash mismatch, full actual backing and shell retirement, and actual source/caller
mutations. Keep source/artifact/feature/native evidence separate. The fixed codec
alone does not qualify a producer, payer or application entry.
