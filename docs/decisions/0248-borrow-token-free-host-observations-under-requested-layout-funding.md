# ADR-0248: Borrow token-free Host observations under original requested-layout funding

> **Superseded, 2026-11-19:** [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replaces prepaid per-allocation accounting of remote reads with operation envelopes and process limits, and [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) lets the Host's Storage Access Layer read file blocks, which ends the token-free Host observation. Kept as history. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-11-02
- **Status:** Accepted by the coordinator under the owner's standing 2026-10-31
  delegation and 2026-11-02 instruction to finish the remaining browser/storage
  work. This is the narrow HD-10 implementation choice below, not Reader or
  product qualification.
- **Scope:** [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
  D-H2, D-H12 and decision 17; the Host metadata boundary between the NameNode
  transport, `prisena-hdfs-file-observation` and `hdfs_access`.

## Context

The file-observation leaf's owning Reader API requires complete native Storage
backing/overhead payment before allocation. Its concrete mapped-storage adapter
owns anonymous mappings. Decision 17 keeps that adapter out of the Host, and
the Host ledger's finite requested-layout accounting does not satisfy the
Reader Storage contract by simply wrapping a Vec. A token-free Host preparation
still needs the complete original content witness and every configured replica
mapping, rather than a weaker projection or a Reader-token admission shortcut.

## Decision

1. Add a distinct **borrowed Host observation** API. It accepts only a
   `HostObservationRequest` encoding `needBlockToken=false`, the immutable
   complete correlated response and caller-owned typed scratch slices. It
   allocates nothing and exposes no token or conversion to Reader private
   access. The existing Reader `ObservationRequest`/`observe` and
   `Funding`/`Storage` contracts remain unchanged and require valid tokens.
2. Keep the same raw field-presence, closed regular-file shape, full ordered
   content vector, duplicate/coverage, redundant-tail and configured-replica
   checks. Host token protobuf fields must be present and explicitly empty;
   unexpected token material is refused, not silently retained or interpreted
   as a Reader grant. Retain content separately from access locations. Freeze
   each admitted main/tail mapping's explicit numeric DataNode service tuple;
   unresolved configured hosts remain refused until HD-9.
3. The native Host prepays each exact requested Box-slice Layout and its inline
   wrapper before construction, with original operation/aggregate permits held
   through actual free. This is a Host-only requested-layout contract; it does
   **not** implement the Reader's stronger Storage contract. No post-allocation
   Vec-capacity test, newly copied mmap adapter or hidden source-body read may
   stand in for this admission. Any unsafe initialization is separately reviewed
   and has no unchecked uninitialized-value exposure or raw pointer API.
4. The unchanged ceilings remain 8 MiB per NN logical response, 16 MiB for
   simultaneous decoded scratch/witness ownership, 128 MiB per original
   operation and 256 MiB aggregate. Original NN raw/GSS/configuration payments
   remain separate and simultaneous; releasing one owner never refunds spent
   network/call counters. Allocator internals, Tokio/runtime infrastructure and
   physical RSS remain the explicit D-H2 residual, not a newly claimed hard
   allocation bound. This exception grants no equivalent Reader residual.
5. Parsing and copying are bounded synchronous phases of the existing dedicated
   `HdfsHostRuntime` thread's supervised producer. There is no arbitrary global
   runtime execution, detached `spawn_blocking` or new per-observation TaskCell.
   The 8 MiB preflight and at most 4096 wire block occurrences have finite
   passes, with original cancellation/deadline checkpoints between phases and
   per block. A checkpoint cannot interrupt an in-progress synchronous pass.
   The original fixed 32-slot controller retains the complete producer, vault
   work and payments; actual process-driver join covers these phases. Delivery
   follows run completion and real vault drain, then current registry/Window,
   Revision/Binding and expiry revalidation. HD-15 still supplies source/Root
   publication authority.
6. Add only the decision-17-authorized Host edge to the engine-free metadata
   leaf. The Host graph continues to reject `prisena-hdfs-mapped-storage` and
   `prisena-hdfs-dn`. No Worker role, wire, dependency pin, credential source,
   network authority or application Open capability changes here.

## Verification and limits

Require synthetic full/absent/max-shape, token-role separation, malformed field,
mapping, cancellation and original-account lifetime tests, source inventory and
patch checks, exact updated producer/oneshot layouts, strict Host graph gates
and the finite owned-fixture `needBlockToken=false` observation. Measure the
bounded decode phase separately. Source tests do not qualify Reader confinement,
DataNode reads, source fences, native HDFS Open or distribution.

Copying the mapped adapter into Core or pretending requested Vec capacity was
complete Storage payment were rejected because both obscure the surviving
Host/Reader distinction. Revisit this choice if metadata needs exceed the fixed
ceilings, if decoding cannot remain bounded on the dedicated runtime, or if a
later caller needs the Reader's stronger storage/allocator proof.
