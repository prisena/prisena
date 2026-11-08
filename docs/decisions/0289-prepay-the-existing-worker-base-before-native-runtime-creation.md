# ADR-0289: Prepay the existing Worker base before native runtime creation

- **Date:** 2026-11-07
- **Status:** Accepted design under the owner's standing instruction to finish
  the Browser/HDFS work and merge after verification. Implementation, source
  qualification and native acceptance remain separate gates.
- **Scope:** Refine the timing and lifetime of the existing three persistent
  connection-base partitions. No additional account, pool, task role or limit.

## Context

The selected Worker builds its Runtime before a first HDFS metadata request.
The later base handoff requires real Control and Bulk h2 origins. Therefore that
handoff cannot pay earlier Runtime, scheduler or cold blocking-pool constructors.
Moving an existing local ledger earlier creates no Host payment. A later first
Open, a wire amount or a successful constructor cannot supply the missing debit.

## Decision

1. Move the SAME existing aggregate persistent predebit before child spawn.
   Core supplies the real original holds through a native typed factory. Its
   source plan comes from independently compiled quantities, exact target and
   selected artifact/feature identity. Missing inputs refuse native selection.
   Ordinary startup may omit the native grant and retains ordinary behavior.
2. Carry bounded, non-secret delegation data on the existing inherited startup
   lane. Bind it to that actual launch nonce, process epoch, connection epoch,
   original nonce and independently compiled source digest/three partitions.
   Check the existing build identity separately. Source digests and generated
   quantity tables exclude BUILD_ID values to avoid self-hashing; BUILD_ID
   independently binds the table and selected source implementations.
3. Import once into the SAME existing Worker ledger before native constructors.
   A pending process original has no fabricated h2 generation or physical base
   identity. The later base handoff binds the real origins to that same original;
   it neither imports a second balance nor reserves the same Host money again.
   A distinct typed ProcessStartup preparation owner uses process lifetime,
   without inventing a Job deadline or borrowing a first Open/current.
4. Preserve Control, Bulk and Shared as the existing three partitions. Shared
   contains the actual process/runtime, fixed epoch stages and epilogue source
   obligations. A selected finite Shared capacity may be 12 MiB inside the
   existing Worker 64 MiB limit; it is a domain-capacity choice, not a source
   price or a guarantee that every configured thread can start concurrently.
   Each permitted actual family still pays its exact requested layouts and IPC
   before construction. Unknown families refuse. Capacity exhaustion never
   selects a larger limit or borrows a current's money.
5. Replace the SAME existing runtime/pool/scheduler/connection task constructors
   with their source-owned counterparts. Preserve their roles and existing
   configured task, thread, queue, four-active and 64-outstanding limits. This
   decision authorizes no anonymous warmup, extra worker, queue or fallback.
6. Retain the Host debit through actual matching process reap/group absence and
   complete covered Host root, Registry and final-Weak destruction. Each Worker
   child invoice remains through its actual backing/owner last free. An unused
   prefix may return only when the true no-child/no-import state is known and
   all local owners are gone. Unknown launch, failed delivery, EOF, timeout or
   dropped futures retain debt; none is a release receipt.
7. Verify the complete path: insufficient quota before constructors, foreign and
   repeated grants, partial launch, failed native thread prelude, cancellation,
   panic, shutdown, late handles/aliases, single late binding, actual join/reap
   and actual physical-free-before-credit. Existing local/S3 behavior and the
   independent native HDFS workflow remain required. A source getter, table or
   financial component test alone opens no production profile.

The original 128 MiB Job, 256 MiB aggregate, 64 MiB Worker and other resource
ceilings remain unchanged. Credential isolation, post-confinement supply,
content consistency, Reader-role authority and publication requirements remain
unchanged. This decision grants no new opaque-system or UI exception.
