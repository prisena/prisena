# ADR-0296: Pilot a development Worker Memory Ceiling

- **Date:** 2026-11-21
- **Status:** Accepted by the owner on 2026-11-22 for the Delta development
  trial. M0 measured a separate prototype. M1 and M2 add the controls
  with all existing prepayment in place. M3 tests a single callback.
- **Scope:** Explicitly enabled local Delta development Workers on macOS.
  The eligible accounting change is the source-free retained
  `delta.cdf.v1` callback.
- **Evidence:** [Measured workloads and pressure trials](../research/worker-memory-m0-measurements-20261121.md),
  [macOS controls and codec allocation paths](../research/macos-worker-memory-interfaces-20261121.md),
  [C2a accounting audit](../research/table-development-accounting-tiers-20261118.md),
  [delivery stages](../FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#delivery-stages).

## Context

Original payment proves that a named allocation request was admitted from
the issuing owner before construction and that aliases retain the charge.
It covers the audited requests. Native libraries, stacks, allocator
overhead and some framework storage can sit outside that account. Seatbelt
restricts access. Public macOS virtual address and data limits govern
mapping admission and can allow further growth of the footprint from
already mapped pages. The V4 Libproc readings distinguish current physical
footprint, RSS and lifetime maximum footprint.

Delta's retained CDF page builds eight properties, two figures and up to
100 rows of seven cells from an immutable Session. The model has 2,528
payment slots. Its pure callback opens no source and uses no Query or
LiveRead account. That makes it an eligible test of trading per-request
admission for measured supervision while preserving published bytes and
existing authority.
[CDF declaration](../../plugins/formats/delta/plugin.json) · [Projection model and encoder](../../plugins/formats/delta/native/src/document_projection.rs)

## Decision

1. **Worker allocation limit.** Count outstanding Rust global allocator
   requests, including reserved growth during an allocation. Reserve the
   requested size or realloc growth atomically before asking the underlying
   allocator for memory. Refund an unsuccessful attempt and release bytes
   on shrink or deallocation. Forward the original request with its exact
   layout. The limit applies to requested Layout bytes on this allocator
   path. Native allocation, mappings, stacks, rounding and allocator
   retention sit outside the count. Define the allocator in the Worker
   binary and preserve the library test targets' allocators.
2. **SDK checkpoint.** At existing runtime and SDK work checkpoints,
   check the Worker-wide live Rust request count after honoring existing
   liveness, cancellation and deadline gates in their established order.
   A checking operation that observes the soft threshold reached refuses
   with `operationMemoryLimit`. There is no victim selection by owner.
   Any concurrently checking operation can refuse while the count is at
   or above the threshold. Each soft refusal takes the normal cleanup path and
   leaves the Session available while the epoch is live. Growth between checkpoints can reach the
   allocation limit first. The new check needs no adapter-specific
   declarations.
3. **Host sampling watchdog.** Sample the current `ri_phys_footprint` of
   the supervised child with public `proc_pid_rusage(RUSAGE_INFO_V4)`.
   Terminate that epoch when a valid reading exceeds the configured
   trigger. Use the supervised process identity and confirm exit and reap.
   The trigger observes native allocation as it contributes to overall
   footprint. The observer may miss short-lived peaks. Sampling delays,
   further growth after a read, and kernel scheduling can increase
   overshoot. The signal and reap have no promised upper time bound under
   all system conditions. RSS is an additional diagnostic reading.
4. **Configuration and outcome.** For an explicitly enabled Worker, install
   the limit and its watchdog policy before the first Job. Freeze them for
   the epoch. An allocation refused by the limit publishes one first-party,
   preencoded, fixed-size failure record without formatting, allocating,
   locking or waiting in the allocator. It then fails the allocation.
   Latch a hard-limit refusal for epoch retirement even if a fallible caller
   handles the allocator error. The Host associates that record and the
   supervised exit, or its own watchdog stop and exit, with
   `workerMemoryLimit`. An unrelated exit retains its ordinary
   classification. Affected in-flight work fails and all that Worker's
   Sessions across Windows are lost. Other Workers retain their own
   lifetimes. The Workbench links to the old epoch's Worker Log and offers
   Retry into a new epoch. The Format Workers panel reports the configured
   limit and last observed peak. Payloads declare the peak's measurement
   domain. An unset ceiling uses the existing allocation, checkpoint and
   supervision behavior.

### Limits for the opt-in cohort

An enabled Delta pilot Worker defaults to the values below, including
when several Sessions use the same epoch. The default Parquet product and
the existing development selections ship with the ceiling unset. M1 and
M2 enable it in named test cohorts. M3 uses explicit opt-in for the
qualified Delta build and fixtures. The ceiling governs all work in the
enabled epoch, while the proposed prepayment exception is specific to the
CDF callback. Workloads outside the measured envelope can encounter a
limit. The existing build selection and ordinary limits continue to
describe supported source profiles.

| Parameter | Proposed value | Measurement and calculation |
| --- | ---: | --- |
| Outstanding Rust request limit | 64 MiB (67,108,864 bytes) per Worker | Round up to the next power of two from four times the largest measured live request peak of 7,299,428 bytes plus two times the largest measured rise from a callback's start of 6,729,471 bytes. The sum is 42,656,654 bytes. Four is the existing simultaneous retained-callback limit. The two growth allowances give trial headroom for overlap. |
| SDK soft threshold | 48 MiB (50,331,648 bytes), 0.75 of the hard limit | Round twice the measured largest live rise of 6,729,471 bytes up to a power of two for 16 MiB of headroom. Subtract that from 64 MiB. |
| Host footprint trigger | 96 MiB (100,663,296 bytes), 1.5 times the hard limit | The largest synchronous positive footprint-minus-live observation in the 2 GiB paired cohort was 17,040,935 bytes. Round that up to 32 MiB and add it to 64 MiB. |
| Requested watchdog interval | 2 ms | The trial overshoot margin is 64 MiB, the next power of two above the measured 46.52 MiB post-signal maximum for 2 ms trials. It accommodates that reading and one 4 MiB pressure-test batch. Of the tested settings, only 2 ms kept all three groups within that margin. The longest recorded crossing interval at that setting was 3.125 ms. |
| Paired performance gate | Median CPU increase ≤ 4%, wall increase ≤ 3% per operation | Round up the largest positive measured paired-median changes, +3.61% CPU and +2.01% wall. These are trial regression thresholds. Individual short-phase runs varied more. |

The workload peaks come from separate Parquet and Delta Open, Preview and
Query callbacks. Four simultaneous callbacks and native allocation
coverage need independent pilot evidence. Both format workflows completed the
64 MiB candidate build. The C pressure child independently exercised the
96 MiB trigger. M1 and M2 verify the combined application behavior.

### Prepayment clauses

M1 and M2 add the backstop under the existing guarantees. With this
decision accepted, M3 may remove the CDF callback's per-request quotes
and leases for the model, its temporary storage, and scratch used only
for validation and encoding. The displaced guarantee is preconstruction
admission from the original projection ledger and lease coverage of each
such model or scratch object through last Drop. Exact per-allocation
pressure-related refusal at those removed sites gives way to the
checkpoint and epoch failure outcomes above. All remaining request,
source, payload and ordinary failure checks continue to run in their
established order. The CDF builder's Open path retains its original
CaptureRuntime payments.

The following clauses are the potential partial changes for subsequent
table profiles. Each entry needs a named allocation-family inventory,
a source-bound comparison and a recorded go for the precise profile in
M4. These four records continue to govern M3.

| Accepted clause | Proposed exception in a qualified M4 profile | Guarantees the clause continues to supply |
| --- | --- | --- |
| [ADR-0198, Decision and Owned controls, payloads and runtime boundary](0198-fund-current-query-source-planning-and-execution.md#owned-controls-payloads-and-runtime-boundary) | Remove individual prior P or W quotes and leases for enumerated temporary adapter allocations that die inside the operation. | Real original P and W, pool reservations and shared admission, resource identity, prepaid shared driver/queue/drain controls, and payment through last Drop for source buffers and published metadata, Arrow and error aliases. |
| [ADR-0200, Prior storage and owners](0200-fund-classified-held-member-reads-from-original-query-owners.md#prior-storage-and-owners) | An enumerated caller temporary allocation in the overlapping leaf capture, decoder, transformation or formatting work can leave the original P/W subdivision when it cannot escape the operation. | The one held-descriptor loop, original input ID, Metadata/Data/total byte tickets, shared control and read error prepayment, prior exact Vec and Bytes owner charges, and original leases through every returned buffer, Arrow and error alias. |
| [ADR-0202, Decision](0202-prepare-one-actual-query-context-before-provider-binding.md#decision) | Its prior-P requirement for new capture/provider/guard storage can exclude only an enumerated construction temporary that dies before handing ownership to the prepared Query. | The single actual Query context/runtime/pool, exact physical plan, original P for published source/provider/guard state, stop on every outcome and actual join. |
| [ADR-0204, Decision](0204-retire-local-live-read-accounts-before-terminal-capacity.md#decision) | In a qualified Preview, omit prior allocation payment for enumerated decoder or staging scratch that dies before returning from the operation. | The real bounded LiveRead account, shared reservations that remain in the approved profile, prior payment of retained source and exposed Arrow/error owners, original last-alias cleanup, join, account seal and zero before capacity returns. |

The follow-on scope is Delta's other retained projections, then its
Preview and Query, followed by Paimon, Hudi and Iceberg in that same
operation order. Before starting each plugin, audit its allocations that
bypass Rust and repeat the watchdog checks for its admitted native paths.
The respective format plan owns the selected source and operation families.
Open capture retains its payments. Parquet retains
its policy and accounting. DuckDB retains
[ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md).

### Guarantees retained for every stage

- Retained projections keep their declared request and response caps,
  shared callback and owned-payload admission, and source-free Session
  authority. For Delta CDF keep the fixed writer's internal 8 MiB count
  ceiling, paid encoded backing and control layout, 2 MiB transport reply
  limit, and the original encoded owner through last alias Drop.
- Jobs keep their reserved result and Run Evidence limits, result pool
  slots, publication gates and acknowledgement/retirement protocol.
  Session limits and covered Open admission remain under
  [ADR-0203](0203-retain-original-session-admission-through-source-cleanup.md).
- The actual Query pool, local LiveRead account, execution slots and
  deadlines remain under their existing policies. Required source
  verification, the input-wide temporary FD limit, source stop and actual
  drain under [ADR-0201](0201-fence-query-table-source-activity-before-final-verification.md),
  and original value owners and Job account-zero under
  [ADR-0222](0222-retain-original-query-value-owners-through-result-encoding.md)
  are independent of sampled memory.

## M3 go or no-go

Use strict and candidate builds from recorded sources, the same locked
dependencies, settings, artifacts' build profile and disposable fixtures.
A go requires all of the following.

1. **Measure before removing payments.** Record the strict callback's
   failure order and shared ledger peak with four simultaneously active
   real callbacks. Count lines in the same affected files on both
   revisions and report the model/control payment slots and reserve calls
   removed, along with the surviving reserves. Require a net reduction in
   the changed adapter files, including any new in-adapter code.
2. **Preserve responses and ordinary refusals.** Compare exact accepted
   reply bytes and unchanged failure codes, Subjects and precedence across
   empty and populated pages, pagination, invalid requests and ownership,
   cancellation, and the same oversized page at the reply gate. Include
   stress fixtures with 0, 1, 100 and 101 captured members and bounded
   escaping. Change the backing source after Open and verify the same
   retained result with zero new source reads. Original Session and
   encoded owners remain live until their last actual Drop. On refused or
   cancelled work verify cleanup, payload ledger balance, absence of a
   minted reply and successful subsequent admission.
3. **Exercise both limits.** Show graceful `operationMemoryLimit` when
   another operation brings the process to the soft threshold, followed
   by a readable retained Session. Four simultaneous healthy CDF
   callbacks must complete within the limits. Exercise the real
   allocator stop and C allocation watchdog in the paired confined Worker
   at the chosen settings. Both must produce `workerMemoryLimit`,
   retire just that epoch, invalidate its Sessions and allow Retry.
   Repeat ten rapid C-growth trials at 2 ms and 96 MiB. Every trial must
   observe the crossing before the test child reaches its touch cap.
   Require both first-sample overshoot and the post-signal reading, when
   available, to fit the 64 MiB trial margin. Keep actual intervals and
   touch progress through reap in the evidence.
4. **Measure cost and qualify the source.** Use 11 alternating pairs
   after warm-up for the Open, Preview and Query comparison and for the
   strict/candidate CDF callback. Stay within the paired-median
   performance gate. Pass Delta's scoped, source, cohort and locked
   provider harness gates including checked-data. Run the paired confined
   checks and repeat affected native workflows at the exact source and
   artifact cohort. Record the result, line count and guarantee list in
   the [table format plan](../TABLE_FORMAT_PLUGIN_PLAN.md).

If any item fails or lacks evidence, record no-go and restore the strict
model and scratch payments. Retain the disabled path for the pilot
ceiling and cancel M4 on no-go. A go closes the earlier C2b experiment
issue [#1015](https://github.com/prisena/prisena/issues/1015) through the
[M3 record](https://github.com/prisena/prisena/issues/1071). It enables
separate evidence and decisions in the stated M4 order. The first format
or operation family that fails its gate stays on its strict
implementation and stops the rollout.

## Alternatives

Continuing strict accounting preserves the existing refusal scope and exact
requested-allocation evidence. It is the fallback for any failed pilot.
A fixed estimated reservation without a checked shape constrains the
reservation amount only. Counting the allocator requests supplies a
direct bound for those requests at the cost of epoch loss on hard refusal.
Footprint monitoring observes additional paths with measured lag. The
supported macOS address-space and data limits have different resource
semantics and the experiment uses public process observation only.
