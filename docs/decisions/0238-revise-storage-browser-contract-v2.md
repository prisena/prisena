# ADR-0238: Revise the Storage Browser contract to v2 (CR-1)

- **Date:** 2026-10-30
- **Status:** Accepted for the contract changes below, by the coordinator's
  rulings under the owner-authorized execution plan §5.2 CR process. D8's
  numerical policy is a **proposal pending owner review**, not an assertion
  that the owner has accepted the individual numbers.
- **Amends:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md).
  Its original body remains unchanged. No dependency, credential, source-read,
  Tauri capability, product or native acceptance is added.
- **Authority/evidence:** [map #912 and its full CR discussion](https://github.com/prisena/prisena/issues/912),
  [execution plan §5.2](../research/storage-browser-execution-plan-20261029.md#52-共享文件规则),
  [complete design §§4–11, 14](../research/storage-browser-complete-design-20261029.md).
  The coordinator explicitly directed this CR to migrate all already-merged
  implementations in one worktree, replacing the earlier separate rebase plan.

## Coordinator's contract rulings

1. `NamespaceDriver::child_locator(&self, &DirectoryBinding, &NativeEntry)`
   returns `Result<BoundedLocator, BrowserFailure>`, synchronously, without I/O.
   Locator byte/depth/name bounds precede allocation. The core retains the raw
   parent entry, constructs the child binding and owns process-global epochs.
   No external `bind_child` injection or sim-only length-prefix encoding remains.
2. Native-only `DirectoryBinding.expected_identity` carries the parent's
   Local dev/inode/birthtime or HDFS fileId. Every operation, including probes,
   checks it before observing children. Replacement reports a directory
   observation; names and current-file metadata cannot silently rebind it.
   Sources without cross-operation identity use `NotObservable`, not `Unchanged`.
3. One physical protocol request owns one dispatch ticket. Intermediate stream
   batches use `admit_delivery(&ticket)` without consumption or another request
   charge. Revocation, stop and the frozen deadline reject further delivery;
   final completion consumes the ticket once. Already-completed local syscall
   read-ahead can cross a paid continuation: `admit_retained_delivery(&slice)`
   fences that new Slice without inventing a protocol request.
4. Driver `finish` returns unsettled facts and original live owners. The core
   decides `SettlementFacts.projection`, then calls `settle_operation` once with
   the remaining owner. Authority owns composition; a Driver never merges its
   own owners into an authority result after settlement. Paid values and
   continuations are distinct from unfinished work and actual final release.
5. `BrowserClock::now() -> Tick` is the shared monotonic time domain, injected
   into Drivers/authority. Native clocks share the core's process origin;
   deterministic simulation implements the same trait. UTC is display only.
6. `BatchDemand.backpressure_budget: Duration` measures idle time after a Batch
   returns. A Driver checks it at the next `next`; expiration is the expected
   `Limit(Backpressure)` exit. The core uses StopHandle if it stops polling.
7. Capability epochs come from the core's process registry. Drivers return
   `CapabilityFinding` with changed qualification; no Driver increments an epoch.
8. Batch omissions are deltas. End omissions are the authoritative Pass total;
   failure and settlement also carry cumulative omissions. A previously
   disclosed truncation basis cannot be erased by an inconsistent later End.
   Optional server counts preserve observed Some values when added to None.
9. `DriverStep::Probe` carries the original result owner, like a Batch. It pays
   for the result until the core transfers or drops it; no finish-time release
   followed by a second payment from the core substitutes for that ownership.
10. Only `finish(Partial { restart_required: false, .. })` requests continuation
    transfer. Capacity/Deadline may pause at a complete Batch boundary.
    Cancelled/OwnerReleased/Revoked/Rebinding refuse transfer and release.
    Local v1 Batch/End is ServerReported mirror evidence.
11. Cleanup calls count protocol messages; bytes count bidirectional network
    traffic including automatic library traffic; tasks count owned-task exit
    waits. The effective deadline is min(ticket, Slice cleanup, configured wait).
    Local non-network closes need no ticket. Late replies are charged to their
    original RequestOutcome, with only additional traffic on cleanup. Input
    reservations use the network layer including framing.
12. Slice limits include connection time and handshake input bytes. They do not
    renew the original wall deadline or create another source allowance.
13. `DirectoryObservation::NotObservable` preserves the inability to observe an
    object's identity; it is not evidence of no change.
14. Completion profiles have one registry: Local=1, S3=2, HDFS=3, SFTPv3=4,
    FTPS-MLSD=5. Existing named Local/S3/HDFS rules retain their semantics;
    QualifiedSource uses the registered numeric ids, not private byte strings.
15. `RawName::capacity()` exposes actual backing capacity for native accounting;
    the core no longer copies solely to hide that capacity.
16. Only ForegroundDirect is explicit. WP7 must derive it from a native gesture
    command and rate-limit it. Restored/rendered visible/expanded interests
    cannot impersonate a gesture or bypass HDFS's D3 gate.
17. Bounded qualification reason enums travel with Issue/Qualification. UI copy
    comes only from `storageBrowser.*` i18n keys, without protocol details.
18. Navigation anchor means an earlier window reachable now, retained or
    retrievable, including RetainedOnly. Relocation describes recovery after
    eviction. AtAnchor on an evicted record returns AnchorEvicted{relocation}.
19. Chunk ordinals are consecutive 0..chunks−1. totalEncodedBytes sums compact
    serde_json UTF-8 Chunk envelopes, excluding Begin/End; WP7 preserves that
    Channel encoding. Status without a committed view is no ACK boundary.
    Reset lastAppliedSequence is diagnostic and checked ≤ last_sent, never an
    ACK/base. ID-less abort/gap reset satisfies the same lease/epoch latch.
    A new epoch starts with Complete/Begin. Receipts are command return values
    delivered before the lease's first event, as WP7's integration obligation.
20. Rust exports wire constants through schema metadata; generate-types emits
    `src/generated/wire/constants.ts`. The frontend imports limits and the
    reference validator from that generated module.

## D8: proposed runnable BrowserPolicy v1

`BrowserPolicy::proposed_v1` supplies explicit Decided sections so WP7 can run;
`pending_d8` still refuses execution. These values are reviewable proposals.
The measurements below justify choosing bounded headroom, not each exact value,
not a guaranteed response time and not a proof of RSS or whole-native memory.
The implementation comments identify the same origins.

| Basis | Proposed values / reasoning (pending owner review) |
| --- | --- |
| Existing evidenceWindowRows and Root/Local baseline | UI demand stays default 50, maximum 500; policy supports 500 rows / 4 MiB per window. Root resident 20,000 / 32 MiB, 256 directories / 256 KiB, 1,024 cursors / 1 MiB; pins 500 / 4 MiB. Local scanning remains at least 10,000 and visible reach at least 5,000, including the bounded long-name/display/hex capacity regression. Byte ceilings remain independently enforceable. |
| Local #923: 10,000 entries, first 50 rows 2.3–3.1 ms, paid peak 650,746 B / 6 FDs | Native batch 500 / 8 MiB; baseline/ACK copies 4 MiB each, snapshot staging 8 MiB. These are proposed headroom, not measured allocation peaks. |
| S3 #922: 500 entries yield ten 50-row windows; parser ~91 KB / 17 KB, ~75 KB body | Protocol body 8 MiB, packet 1 MiB, line 8 KiB, 4,096 collection items, decoded 8 MiB, continuation 16 KiB; locator/name/text bounds use existing 4,096-byte envelopes and proposed depth 256. |
| SFTP #928: 1M entries 3.3–7.8 s, ~27 MiB RSS, read-ahead 4–8; FTPS #925: ~2.1 s Pure-FTPd / ~30 s ProFTPD, ~11 MB RSS | Slice 45 s, 4,096 logical requests/physical attempts, 2,000 batches, 1M inspected entries, 64 MiB source bytes, 32 MiB paid retention; read-ahead 4 / 8 MiB. This is a finite windowed profile, not a promise to complete every million-entry listing. |
| Existing HDFS contract | Its 15 s / 64 batches / 192 attempts / 64 MiB / 10,000 inspected / 5,000 visible / 32 MiB retained Host ceilings remain original aggregate-account sublimits. Connect is at most 5 s; cleanup at most 5 s. Handshake input shares the original 64 MiB socket ceiling, with no new HDFS sublimit or credit. No D3 automatic acquisition values are approved by this CR. |
| Connection/cleanup proposals based on existing finite operations, not new measurements | Connect 5 s, handshake input 1 MiB; cleanup 8 messages / 1 MiB / 4 waits / 5 s. Effective limits are also bounded by the original Slice and source contract. |
| Existing 8 MiB wire event and 500-row UI envelopes | IPC event 500 / 8 MiB; 64 in flight / 16 MiB; 64 unacknowledged / 16 MiB; one 64 KiB reset control; 256 receipts / 1 MiB; request payload 64 KiB; snapshot 500 / 8 MiB, at most 500 chunks. These are proposed operational limits inside the frozen structural envelopes. |
| Existing bounded interests; Local #923 events 49–78 ms with configured FSEvents latency 50 ms | Proposed dirty 256 / 1 MiB, probes/negatives 500 / 2 MiB each, negative TTL 60 s; probe operation 50 / 1 MiB; hints 500 / 2 MiB, 4 flush requests. Keep Local latency 50 ms; neither latency nor flush proves a source barrier. |
| Resource headroom from six-FD Local and owned SFTP/FTPS workflows; no measured aggregate workload | Per connection/root 512 MiB / 32 FD / 8 sockets / 16 tasks / 4 permits; Pass 256 MiB / 8 / 2 / 4 / 1; Window 1 GiB / 64 / 16 / 32 / 8; process 2 GiB / 128 / 32 / 64 / 16. Foreground read reserve 64 MiB / 8 / 2 / 4 / 2. Quarantine per endpoint 64 MiB / 16 / 4 / 4 / 2 and process 256 MiB / 64 / 16 / 16 / 8. These bound reserved ownership, not RSS. |
| No prototype establishes a safe polling cadence or gesture rate | Proposed per-second request rates 512/256/128/32/16, permits 4/2/1/1/1 and maximum waits 100 ms/1 s/2 s/30 s/30 s for foreground/visible/expanded/calibration/recognition. Credential acquisitions 4 per Binding/interval. Calibration 5/15/60 s, permission recheck 300 s, limited requalification 600 s, backoff maximum 60 s, one finite restart and 2 s stream idle budget. All remain proposals; HDFS remains ExplicitAndManualOnly until its separate D3 gate. |

## Consequences

Wave-1 private workarounds no longer define the shared contract. Updated tests
must exercise the same seams as native Drivers and must explicitly distinguish
Driver facts from core settlement. Generated schemas, TypeScript types,
validators and constants change together. The application remains unwired until
WP7 and source-specific native acceptance; contract tests, container protocol
fixtures and measured prototypes cannot substitute for that acceptance.

## S3 transport bytes: qualified v1 exception

The accepted rules above state the target contract. S3 NativeHttp uses the
selected reqwest transport, whose public seam exposes response-body bytes, not
socket/TLS/header input. On 2026-10-30 the coordinator ruled, under the same
execution-plan CR authority, to preserve and explicitly qualify that boundary
for v1 instead of replacing the transport inside this CR:

- **Cleanup (ruling 11).** S3 has no cleanup protocol. Stopping drops the
  attempt future or response body, a local close that needs no CleanupTicket,
  so S3 cleanup reports zero calls and zero bytes. Any automatic close traffic
  the library emits is unmetered.
- **Input and handshake (rulings 11–12).** S3 source and protocol-input
  accounting count delivered response-body bytes, including late chunks. TLS
  records, HTTP headers and handshake input are bounded only by time and
  finite library limits. Each attempt's total timeout is the lesser of its
  ticket's remaining time and `REQUEST_TIMEOUT`; a slow LIST response does not
  spend the connection budget again. The browser client explicitly receives
  and records its connector timeout at construction (WP7 supplies the Slice
  `connect` policy), and reqwest applies it to TCP plus TLS establishment.
  `prepare` refuses a client whose connector timeout exceeds that Slice's
  `connect`, with the operation/Binding and Deadline limit context. A connector
  timeout is EndpointUnavailable; OperationExpired is reserved for the Slice
  wall. Hyper bounds the HTTP/1 header buffer and rustls bounds each handshake
  message. These bytes are not metered against `handshake_input_bytes` or a
  network-layer reservation.
- **Scope.** The exception covers S3 only and claims no hard network-byte
  bound. Local has no network layer; HDFS, SFTP and FTPS keep the network-layer
  rules. S3 application qualification remains NotQualified until native
  acceptance. Socket-level accounting for S3 (for example a counting connector
  around the selected transport) is deferred work that needs its own approval;
  no dependency or transport replacement is adopted here.
