# Resource accounting for local table development

Keep the current allocation and ownership guarantees. The common Worker
limits constrain encoded replies, registered charges and active operations.
Replacing an adapter's prior allocations audit with those limits would
allow model or scratch storage to grow without a corresponding charge.
Move repeated accounting mechanics into the SDK only where the same
admission order and ownership can be demonstrated. Use `delta.cdf.v1` as
the candidate for a future, separately approved experiment. D7 remains
pending, and C2b requires that decision.
[#1013](https://github.com/prisena/prisena/issues/1013) · [Delivery plan](../DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#c2-resource-accounting-tiers)

This is a source audit of `a605c5a7ca1864913668da258c40fceb100cdc9b`.
The line counts below were taken from the Git objects at that revision.
No candidate was implemented or benchmarked. Native qualification remains
attached to the artifacts and profiles identified in each format plan.

## What the common mechanisms bound

| Mechanism | What it checks | Where the guarantee ends |
| --- | --- | --- |
| Job result allowance | On admission, a Job reserves the lesser of its declared response limit and its frozen `resultPayloadMib`. That setting defaults to 8 MiB and accepts 1–64 MiB. The ordinary SDK declarations use 64 MiB for EngineExecution and 2 MiB for other operations. Admission also checks the Worker's outstanding result slots and reserved bytes. Those default to 64 results and 64 MiB, with ranges of 1–1,024 results and 1–1,024 MiB. The Job's unclaimed result lifetime defaults to 600 seconds. Publication checks actual encoded payload length against the reservation. | A charge for the result bounds the bytes eligible for publication. The native construction, validation and encoding scratch need their own admission. [Job allowance and final validation](../../crates/prisena-format-worker-runtime/src/job.rs#L5475) · [Result pool admission](../../crates/prisena-format-worker-runtime/src/job.rs#L2147) · [Over-limit outcome](../../crates/prisena-format-worker-runtime/src/job.rs#L4468) · [Settings](../../crates/prisena-format-plugin-contract/src/job_policy.rs#L550) · [SDK response declarations](../../crates/prisena-plugin-sdk/src/catalog.rs#L41) |
| Retained projections and transfers | A retained projection uses a claimed Session, a declared projection operation and the operation's request and response bounds. SDK declarations give it a 1 MiB private request ceiling and a 2 MiB response ceiling. Transport caps the control message at 64 KiB and the Run or Generation envelope at 60 KiB. Query evidence travels separately in 1 MiB logical chunks, each transferred through bulk frames with at most 255 KiB of payload per frame. The per-Run metrics allowance defaults to 64 MiB and accepts 16–512 MiB. The Worker holds staged segments in a separate pool that defaults to 256 MiB and accepts 64–2,048 MiB. The required 16 MiB of headroom covers one segment’s bounded plan phases. | The projection is a callback rather than a scheduled Job and uses the declaration's reply ceiling. The final length check holds even if a callback already constructed an oversized reply. Wire length, accumulated evidence and requested native storage are separate quantities. [Projection admission and reply validation](../../crates/prisena-format-worker-runtime/src/job.rs#L3026) · [SDK request and response generation](../../crates/prisena-plugin-sdk/src/plugin_support.rs#L236) · [Transport caps](../../crates/prisena-format-plugin-contract/src/grpc.rs#L6) · [Evidence budgets](../../crates/prisena-format-plugin-contract/src/job_policy.rs#L39) |
| Session retention | SDK admission checks the format's retained-byte audit against per-Session and per-Worker charges and a Session count. The Open settings default to 256 MiB per Session, 1,024 MiB retained per Worker and 32 Sessions. Their permitted ranges are 192–512 MiB, 192–4,096 MiB and 1–64 Sessions. The four table adapters narrow the retained allowance by format ceiling and available headroom. A covered Session keeps its one original admission token in the same `Arc` as the format state. The format state and held descriptors are destroyed before that token refunds. Publication checks the remeasured retained audit and capture seal. | The limits apply to the quoted retained state. The adapter must include each covered allocation family in the audit and account separately for temporary Open work. Session count, reported retained bytes and total process memory answer different questions. [Session admission](../../crates/prisena-plugin-sdk/src/session_admission.rs#L95) · [Covered owner and publication](../../crates/prisena-plugin-sdk/src/session_store.rs#L217) · [Open policy](../../crates/prisena-format-plugin-contract/src/job_policy.rs#L63) · [ADR-0203](../decisions/0203-retain-original-session-admission-through-source-cleanup.md) |
| Owned payload ledger | The Rust runtime defaults to 64 MiB of shared owned-payload charges, 64 operations with outstanding ownership, and four simultaneous retained callbacks. It gives the retained callback its actual `RetainedProjectionContext`. Reservations that would exceed the ledger fail. Cancellation, callback return and shutdown forbid further growth, and already-issued permits refund at Drop. The owned-payload ledger includes Open response receivers and adapter operations which use its permits. | A reservation charges the amount the caller asked for. The ledger does not inspect or bound ordinary allocations that bypass it. Closed callbacks can leave paid reply aliases alive, so the callback limit and outstanding ownership limit serve different lifetimes. This 64 MiB is separate from the default 64 MiB Job result pool. [Runtime defaults](../../crates/prisena-format-worker-runtime/src/job.rs#L105) · [Nominal operation and ledger reservation](../../crates/prisena-format-worker-runtime/src/projection_memory.rs#L124) · [Growth and permit checks](../../crates/prisena-format-worker-runtime/src/projection_memory.rs#L291) |
| Query and local execution | A Query uses the DataFusion pool configured by `queryEngine.memoryLimitMib` and an account on the plugin Worker's shared ledger. The per-Query limit is null by default and accepts 256–1,048,576 MiB when set. With no per-Query limit, the inner pool can be unbounded. The optional shared `queryMemoryMib` and `queryExecutionUnits` are null by default and accept 256–65,536 MiB and 1–256 units. The new shared limit activates when the existing cohort has drained. Fallible growth checks both pools and rolls back the local charge on a shared refusal. Infallible Query growth is charged without the capacity check. The shared ledger marks overcommit when reserved bytes exceed a configured shared byte limit. A local LiveRead uses the real profile's separate account and pool. | The counters cover registered pool requests and execution weight. They cannot establish all-heap, thread or RSS limits. A consumer must reserve its original P for planning and source controls and its original W for working allocations and aliases. [Per-Query settings](../../crates/prisena-plugin-sdk/src/plugin_support.rs#L282) · [Query pool setup](../../crates/prisena-default-worker/src/query_engine.rs#L1837) · [Pool transactions](../../crates/prisena-default-worker/src/query_memory.rs#L151) · [Cohort ledger](../../crates/prisena-format-worker-runtime/src/query_resources.rs#L196) · [Local pool](../../crates/prisena-default-worker/src/local_live_read.rs#L86) · [ADR-0169](../decisions/0169-share-query-resource-reservations-by-worker-cohort.md) |
| Deadlines and cancellation | Open's frozen capture deadline defaults to 60 seconds and accepts 25–120. The four adapters use it in `CaptureRuntime` and check progress or liveness during work. The scheduler's execution timeout is optional for Query and Generate, accepts 1–86,400 seconds when set and is absent by default. An execution timeout cancels and drains unless a Generate publication has already won its fence. A winning publication retains its outcome. A drain timeout fences the Worker. Cancel drain defaults to 30 seconds and is configurable from 1–300. Control and transfer timeouts default to 5 and 30 seconds. | Open's capture deadline is cooperative. Neither a timeout on a transport call, a checkpoint nor the cancellation watchdog establishes a hard bound on the duration of an individual native call. Retained callbacks can honor the call cancellation through their context. [Deadline settings](../../crates/prisena-format-plugin-contract/src/job_policy.rs#L18) · [Adapter policy and scheduler timeout](../../crates/prisena-format-worker-runtime/src/job.rs#L5574) · [Execution timeout and drain](../../crates/prisena-format-worker-runtime/src/job.rs#L3831) · [Capture check](../../crates/prisena-capture/src/lib.rs#L381) |

A format's requested `Layout` accounting connects specific allocations to
their prior payments and owners. For example, the Delta projection reserves
Vec backing, String bytes and estimated JSON map storage before the
respective constructors. Its encoder first counts the bytes, reserves
output backing and owner storage, and keeps the output permit in the
immutable payload through the last alias. An account high-water reading
describes those charge transactions. The allocator can request more storage
internally, and the process also contains engine state, stacks, code,
transport buffers and other allocation families.
[Delta model and encoder](../../plugins/formats/delta/native/src/document_projection.rs#L109) · [Payload permits](../../crates/prisena-format-worker-runtime/src/projection_memory.rs#L323)

The Worker enters a Seatbelt access profile. The profile and launch path
establish filesystem and process isolation and configure no hard heap or RSS
cap. The existing Darwin observer records resident bytes, physical footprint
and lifetime peak physical footprint as separate process observations.
Keep the metrics separate from requested Layout bytes and from each other
when comparing runs. Measurements cover the sampled process and workload.
[Seatbelt profile](../../crates/prisena-format-worker-runtime/src/sandbox.rs#L40) · [Worker launch](../../crates/prisena-format-plugin-host/src/supervision.rs#L186) · [Resource observer](../../crates/prisena-default-worker/src/host_policy_probes.rs#L89) · [Apple XNU `rusage_info_v4`](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource.h#L281)

## Cost and guarantees by table format

The counts measure newline-delimited source lines in the four listed files
for each format at the audit revision. They include the implementation,
comments and any tests in those files. This is a selected footprint, so an
edit can be counted against the same four paths without treating every line
as removable accounting code.

| Format | Selected file sizes | What drives the accounting |
| --- | --- | --- |
| Delta | `document_projection.rs` 366, `mapping_quote.rs` 665, `source_funding.rs` 523, `preview.rs` 242. Total 1,796. | Open allows up to 64 MiB retained and separately counts 64 MiB semantic and 8 MiB transient working allowances in the capture high-water. The action and CDF documents use the existing unsealed Open account when built there and the actual projection owner when constructed for a retained call. The Query adapter separately prices reconciled-seed/provider work, checked Arrow mapping and read/EOF work from the original Task and account. The ordinary source and its NoSubscriber constructor evidence stay on their own path. [Open and projection binding](../../plugins/formats/delta/native/src/lib.rs#L459) · [Model payments](../../plugins/formats/delta/native/src/document_projection.rs#L60) · [Mapping quotes](../../plugins/formats/delta/native/src/mapping_quote.rs) · [Source funding](../../plugins/formats/delta/native/src/source_funding.rs) · [Preview](../../plugins/formats/delta/native/src/preview.rs) |
| Iceberg | `document_complete.rs` 1,888, `official_quote/bootstrap/bill.rs` 270, `row_runtime/planning_quote.rs` 857, `row_runtime/query_execution.rs` 794. Total 3,809. | Open allows up to 16 MiB retained and adds a 32 MiB working ceiling. The Complete path has to account for its source closure, OCF and normalization work, actual official constructor shapes, and the Document's prepared response. Its read side accounts for the real scans, schema and transformations under original P/W. Complete projections have their own lifetime and refusal branches. Accounting for only the encoded Document or for a source-free model would leave official constructors and owning failures unpriced. [Open limits](../../plugins/formats/iceberg/native/src/lib.rs#L345) · [Complete Document](../../plugins/formats/iceberg/native/src/document_complete.rs) · [Bootstrap bill](../../plugins/formats/iceberg/native/src/official_quote/bootstrap/bill.rs) · [Plan quote and owners](../../plugins/formats/iceberg/native/src/row_runtime/planning_quote.rs) · [Query execution](../../plugins/formats/iceberg/native/src/row_runtime/query_execution.rs) · [ADR-0212](../decisions/0212-adopt-inventoried-iceberg-core-and-provider.md) |
| Paimon | `input.rs` 1,483, `append_read.rs` 2,032, `append_preview.rs` 953, `pk_output.rs` 373. Total 4,841. | Open uses the same 64 MiB retained plus 64 MiB semantic and 8 MiB transient high-water components as Delta, with distinct capture and verification rules. The Query and Preview bodies price the held append or primary-key route. Primary-key output is constructed from the sealed merge cache with an entire-batch quote before its Arrow/Vec/Arc constructors, using a fixed 256-row source batch. Both the read failure and the final value aliases can carry original funding, and footer work uses its separate metadata-only read policy. [Open limits](../../plugins/formats/paimon/native/src/lib.rs#L529) · [Input capture](../../plugins/formats/paimon/native/src/input.rs) · [Append read](../../plugins/formats/paimon/native/src/append_read.rs) · [Preview](../../plugins/formats/paimon/native/src/append_preview.rs) · [Primary-key output](../../plugins/formats/paimon/native/src/pk_output.rs) · [Footer funding](../../plugins/formats/paimon/native/FOOTER_INSPECTION.md) |
| Hudi | `document_encoding.rs` 138, `row_source/query.rs` 899, `row_source/mor_plan.rs` 929, `preview.rs` 550. Total 2,516. | Open allows up to 2 MiB retained and derives working high-water from named overlapping parser, timeline, source, schema, Document and error families. COW/MOR reads retain original source and Query payments. Preview needs separate accounting for physical W, staging W and nested encoding W on the same Task and account, followed by an independent payload receiver. The admitted shape and teardown order cover nested Arrow aliases and error paths. [Open quote](../../plugins/formats/hudi/native/src/lib.rs#L569) · [Document encoding](../../plugins/formats/hudi/native/src/document_encoding.rs) · [Query](../../plugins/formats/hudi/native/src/row_source/query.rs) · [MOR plan](../../plugins/formats/hudi/native/src/row_source/mor_plan.rs) · [Preview](../../plugins/formats/hudi/native/src/preview.rs) · [Preview funding](../../plugins/formats/hudi/native/PREVIEW_FUNDING.md) · [Nested Rows funding](../../crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md) |

To reproduce a count, run `git show "$audit_source:$relative_file" | wc -l`
from the repository root with `audit_source=a605c5a7ca1864913668da258c40fceb100cdc9b`
and `relative_file` set to the repository-relative source path. Sum only
the four paths shown for that format.

Source drain, the final Required check, value last-Drop, actual Query
account zero, and framing last-Drop are separate barriers. Replacing one
payment cannot transfer authority from another. The table plan ties the
finite ordinary Delta/Iceberg native workflows to `f985f5ff`. Paimon
and Hudi keep their respective finite profile records, including the
`4719` Paimon record and Hudi c0/f7 evidence. A pilot would need its own
source, artifact, profile and observation record before any new claim.
[Table format plan](../TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) · [Paimon plan](../PAIMON_PLUGIN_PLAN.md) · [Hudi plan](../HUDI_PLUGIN_PLAN.md) · [ADR-0200](../decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md) · [ADR-0201](../decisions/0201-fence-query-table-source-activity-before-final-verification.md) · [ADR-0202](../decisions/0202-prepare-one-actual-query-context-before-provider-binding.md) · [ADR-0222](../decisions/0222-retain-original-query-value-owners-through-result-encoding.md)

## The decision and a testable candidate

| Option | What it proves | Cost and remaining uncertainty |
| --- | --- | --- |
| Keep the strict implementation | It retains each existing, source-specific guarantee for checked allocation requests and original owners, as well as the runtime limits. | The adapter still carries all the quote and lease plumbing. The allocator and process limits remain outside those guarantees. |
| Put equivalent accounting mechanics in the SDK | It can keep the same checks, actual issuer, compatible failure order and the same lease duration for every covered allocation. A small reusable control or encoder can reduce knowledge the format author must carry. | The format still needs to supply its source and requested shapes. An SDK port must demonstrate equivalence, including failure prefixes and simultaneous owners. A larger reservation taken earlier changes competition for the pool even if its byte ceiling is identical. |
| Charge a coarse development envelope | It retains the same result, Session, call and owner contracts if they remain in place. One aggregate reservation caps the charge. A separate verified shape bound can cover the actual scratch use of a closed operation. | Without that shape proof, the charge does not prove that each constructor was admitted or that requests fit the claimed envelope. Even with a shape bound, a fixed reservation can reject a call earlier under contention and can hold credit for unused scratch. Seatbelt isolation leaves allocator and RSS behavior outside the envelope. |

The recommendation is **no-go for a weaker development tier now**. There
is a legitimate path to reduce code by moving equivalent mechanics behind
an SDK interface. The cost of losing per-allocation admission, deterministic
refusal order and exact owner coverage is measurable only after a candidate
is defined and tested. ADR-0218's specifically scoped DuckDB native C++
exception supplies no accounting basis for this Delta path. D7 acceptance
and any different guarantee require an explicit record before C2b.
[ADR-0218](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md) · [C2b](https://github.com/prisena/prisena/issues/1015)

For a future D7-approved experiment, compare only the retained
`delta.cdf.v1` callback on the admitted local Delta development
selection. It reads a page of declared CDC actions from the immutable
captured Session. It uses eight properties, two figures and up to 100
table rows of seven cells, including links to captured action origins.
Its only private selector is `offset`. The current model has 2,528
payment slots and pays the actual control Vec before allocation. Text
passed through the normal text helper is capped at 4,096 bytes per value.
Its encoder limits counted bytes to 8 MiB internally, then the runtime's
2 MiB declared response ceiling still applies. Keep both checks and
their failure paths for the comparison. Track the model reserve count
separately from the encoded-output reserve. Open's shared action/CDF builder
stays on the existing Open issuer.
[Delta declaration](../../plugins/formats/delta/plugin.json#L13) · [CDF callback](../../plugins/formats/delta/native/src/lib.rs#L684) · [CDF page shape](../../plugins/formats/delta/native/src/document_actions.rs#L580) · [Text bound](../../crates/prisena-model/src/document.rs#L234) · [Delta encoder](../../plugins/formats/delta/native/src/document_projection.rs#L226)

Use **2 MiB of model, validation and scratch charge per callback** as
a proposed experiment value, held on the original projection context.
Keep the actual encoded backing and its control layout as a separate
reserve on that same context, with the current last-alias transfer and
prepaid fixed writer. The scratch and its permit must retire before the
callback returns on success or error, including unwinding. With that
lifetime proved, the four-callback cap limits simultaneous scratch charges
to 8 MiB. The existing encoder can charge up to 8 MiB of output backing
per callback before the runtime checks the 2 MiB reply ceiling. Four
active calls could therefore charge 40 MiB plus encoded-owner controls
for model and output together. Returned payload aliases, Open replies
and other projections compete in the same 64 MiB, 64-operation ledger.
The 2 MiB scratch value is a test envelope. Establish
a conservative sum for this operation's requests, including transient
work, before changing any guarantees. A real allocation or required
accepted page that exceeds it invalidates the candidate. No additional
captured source, Session credit or Query payment is part of the experiment.
[Runtime caps and projection entry](../../crates/prisena-format-worker-runtime/src/job.rs#L105) · [Existing output permit and alias](../../plugins/formats/delta/native/src/document_projection.rs#L268)

## Before and after experiment protocol

Use the same locked toolchain, target, SDK/profile and exact local Delta
fixtures for strict and candidate artifacts. Record commit IDs, dependency
lock hashes, feature strings, artifact hashes, target, OS and host policy.
Use the same real admission and transport path. The existing component and
Host tests below are baseline probes with current test names. The
candidate-specific cases that follow would extend them in C2b.
[CDF baseline fixtures and Host tests](../../plugins/formats/delta/native/host_tests/actions_tests.rs#L53) · [Runtime alias, shutdown and panic probes](../../crates/prisena-format-worker-runtime/src/job.rs#L9689)

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-delta actions_tests
cargo test --locked -p prisena-format-worker-runtime --lib \
  actual_projection_
bun run default-worker:check --plugin delta
PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run worker:build
```

1. **Wire and source evidence.** Run the existing two-declaration and
   checkpoint cases. Generate disposable zero-, one-, 100- and 101-CDC
   fixtures with bounded accepted metadata and escaped text near the
   admitted cell boundary. Exercise page start, next page and invalid
   offsets, wrong Session and unsupported request fields. Compare exact
   accepted JSON, links, provenance, visible codes and subjects, with
   Developer Detail checked under both Host policies. After Open, mutate
   or remove fixture sources and verify the same retained reply and no
   new reads. Test both sides of the model envelope, transport ceiling
   and aggregate ledger limit. Verify any existing over-limit refusal
   retains its class and ordering. [CDF and action fixtures](../../plugins/formats/delta/native/host_tests/actions_tests.rs#L91)
2. **Allocation and failure injection.** Use a request observer scoped to
   the callback and leave the allocator and operation under otherwise
   identical policy. Record requested allocation count, sum and peak by
   model/validation/encoding family, actual reserve count and peak,
   response bytes and per-call timing. Inspect all allocation families
   against a precomputed layout bound, including serializer temporaries,
   error carriers and permit bookkeeping. Inject deterministic failures
   into fallible allocation/reserve sites at each prefix, including
   before any model, after partially built rows and at output reserve
   and writer creation. This tests allocation-refusal behavior without
   depending on host memory pressure. For abort-class failure, test the
   supervised child-loss and retry behavior separately. Require exact
   typed failure or the existing Worker-loss behavior, with no minted
   reply on refusal. [Existing capture/delivery controls](../../plugins/formats/delta/native/src/document_projection.rs#L95) · [Runtime owning-panic probe](../../crates/prisena-format-worker-runtime/src/job.rs#L9778)
3. **Cancellation, ownership and contention.** Pause at controlled points
   before model work, during page construction and before framing.
   Cancel through the real call token and verify the first failure,
   rejected new growth and release of partial scratch. Keep a settled
   reply and a framing alias after the callback ends. Release the File
   and any other Session owners and verify that the captured value and
   descriptors retire under their original payment and that payment
   refunds while the output alias is still held. The encoded owner's
   separate permit refunds at its last alias. Exercise
   one then four concurrent projection calls, a fifth callback refusal,
   and competition with existing owned payloads close to the 64 MiB or
   64-operation limits. Check exact terminal categories, observed
   ledger peak and zero after draining. Repeat after refusal and
   cancellation to check renewed capacity. [Ledger lifecycle](../../crates/prisena-format-worker-runtime/src/projection_memory.rs#L291) · [Four-callback gate](../../crates/prisena-format-worker-runtime/src/job.rs#L3063) · [Encoded owner](../../plugins/formats/delta/native/src/document_projection.rs#L317) · [Ownership tests](../../crates/prisena-format-worker-runtime/src/job.rs#L9689)
4. **Assess and roll back.** Use the same warmed and cold fixture schedule
   for baseline and candidate. Compare repeated timing distributions and
   sampled PID RSS/footprint, with the PID's artifact and epoch recorded.
   Count model quote sites, ledger reserve calls, and the ordering and
   ownership obligations the format author still carries. Require a
   real reduction in bookkeeping, proof that all requests in the closed
   profile fit the chosen envelope, and no new refusal, lifetime or
   evidence regression. If any threshold, ownership proof, or native
   check fails, drop the experiment and rebuild the strict selection.
   If it passes, finish the locked source/cohort and full Worker
   selections plus matched confined and native checks for that exact
   candidate. Confirm that the default Parquet product selection still
   exercises only its existing path. Publish candidate limits and
   evidence for review before proposing any wider scope.
   Use the existing Parquet probe's Darwin sampling method in a
   Delta-specific runner for this experiment.
   [Parquet resource probe](../../scripts/probe-plugin-runtime.py) · [Development and checking commands](../BUILD.md) · [Native acceptance](../LOCAL_ACCEPTANCE.md)
