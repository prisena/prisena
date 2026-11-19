# ADR-0299: Bound remote reads by operation envelopes and process limits

- **Date:** 2026-11-19
- **Status:** Accepted by the owner. Decisions only: no limit below is
  enforced on `main` by this record.
  - On 2026-11-19 the owner wrote "可以改进程级的" (it can change to process
    level) in answer to the recommendation to replace byte-by-byte accounting
    of remote reads with coarse budgets.
  - The values and the enforcement rule below were recommended in the
    [restart plan](../research/remote-storage-restart-plan-20261119.md) and
    accepted the same day by the reply "全部按推荐" (all as recommended). The
    owner did not review them item by item and may correct any of them.
    Measurement may revise the numbers.
- **Scope:** resource limits of remote reads through the Storage Access Layer
  of [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md).
- **Supersedes:**
  - the prepaid, per-allocation accounting of remote reads and the proof of
    physical retirement: on `main`,
    [ADR-0248](0248-borrow-token-free-host-observations-under-requested-layout-funding.md),
    [ADR-0249](0249-bind-reader-service-only-source-and-predebited-private-supply.md)
    and [ADR-0252](0252-qualify-reader-startup-with-finite-original-accounting.md);
    on `remote-storage-development`, ADR-0254 to ADR-0292, which stay on that
    branch and are not brought to `main`;
  - [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
    D-H2;
  - the funding obligations kept by
    [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md)
    item 4;
  - the cross-process aggregate controller of
    [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md) clause 5.
- **Not affected:** local Worker accounting (Job read budgets, capture
  budgets, Query resources); the Storage Browser scheduler budgets and
  tickets of [ADR-0238](0238-revise-storage-browser-contract-v2.md); the
  captured-copy quotas of
  [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md);
  the bounded NameNode receive profile of
  [ADR-0250](0250-bound-namenode-application-receive-records.md); and the
  Worker memory measurement planned as ADR-0296
  ([#1068](https://github.com/prisena/prisena/issues/1068)).

## Context

The HDFS reading path required every buffer, task and thread stack to be paid
from one original account before use and proven released afterwards, across
the Host, the Format Worker and a Reader process. Meeting that inside the
transport required patched copies of thirteen third-party crates. During the
Stage F integration the signed retests kept failing in this accounting, in
retirement order or in the transport changed to carry it, while the fixture
recorded the same DataNode reads succeeding. `main` no longer carries the
patched transport.

Finite envelopes per remote operation already exist as the Remote Read Budget
Policy, with the same numbers for S3 and HDFS.

## Decision

1. **Operation envelope.** Each remote operation freezes one Remote Read
   Budget Policy. The values come from
   [HDFS remote reading](../HDFS_REMOTE_READING.md#first-policy-ceilings) and
   [S3 remote reading](../S3_REMOTE_READING.md#remote-read-budgets-and-current-enforcement).

   | Operation | Deadline | Logical requests / attempts | Source / wire bytes |
   | --- | --- | --- | --- |
   | Open | 60 s | 8,192 / 12,288 | 512 / 768 MiB |
   | Preview and Introspect | 60 s | 2,048 / 3,072 | 256 / 384 MiB |
   | Query | 300 s | 20,000 / 30,000 | 2 / 3 GiB |
   | Physical detail and bytes | 15 s | 64 / 96 | 4 / 16 MiB |
   | List one directory | 15 s | 64 batches / 192 | none / 64 MiB |

2. **Process limits.** The layer's read service enforces these totals.

   | Limit | Per Job | Per process |
   | --- | --- | --- |
   | Concurrent range reads | 8 | 32 |
   | Queued range reads | 16 | 64 |
   | In-flight buffers | 64 MiB | 128 MiB |
   | One range request | 8 MiB | |
   | Sign-in attempts | | 4 per Connection per 60 s |

3. **Enforcement.** Counters and semaphores. At a concurrency or buffer limit
   a request queues. A full queue or an exhausted envelope refuses it with
   the specific limit. Cancellation, a deadline or a Worker exit closes the
   Job's Range Channel and aborts its in-flight requests.
4. **No stronger claim.** These limits bound the layer's own work. They do
   not bound process RSS.
5. **Not required.** Prepayment of each buffer, ownership ledgers across
   processes, proof of physical retirement, and transport crates patched for
   accounting. `main` keeps the registry versions of its transport
   dependencies.
6. **Own threads.** The layer's I/O runs on its own thread pool, apart from
   the Host's control plane and user interface.

## Consequences

- A defect in the layer can use more memory than the limits state. The
  limits make that visible and bounded in normal operation; they are not a
  containment boundary.
- The HDFS protocol crates keep their generic budget parameter, bound to a
  simple byte budget.
- The accounting records listed above stop governing new work. Their bodies
  stay verbatim.

## Alternatives considered

- **Keep prepaid accounting for remote reads.** Rejected by the owner's
  decision after the Stage F experience.
- **An operating-system memory cap on a storage process.** Deferred with the
  helper process of ADR-0298.

## Revisit when

- measurement shows a limit is too low for ordinary files or too high for
  the Host;
- the layer moves into its own process;
- ADR-0296 sets a Worker memory ceiling that should also apply here.
