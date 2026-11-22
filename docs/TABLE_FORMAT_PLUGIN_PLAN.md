# Delta Lake and Iceberg plugin migration

Approved on 2026-10-22: complete local read-only development plugins through
incremental PRs, merging each after verification and independent review.
[ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)
owns scope; [PLUGINS.md](PLUGINS.md) owns the current plugin contracts.

The Host test inventories map current ownership and feature gates.
The source-bound records below retain the artifacts and test paths of their
original verifications.
[Delta Host test inventory](../plugins/formats/delta/native/host_tests/README.md) ·
[Iceberg Host test inventory](../plugins/formats/iceberg/native/host_tests/README.md)

The table development Workers report classified failure details at local
boundaries. The scoped Delta and Iceberg proofs record the source and
accounting contracts.
[Delta failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-delta-failure-evidence) ·
[Iceberg failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-iceberg-failure-evidence)

## Delta CDF Worker memory pilot

The M3 decision is **go** for the named Delta development CDF profile.
The explicit Delta memory-ceiling selection admits the CDF model and
validation scratch through the process limits. The exception applies to
`delta.cdf.v1` in an armed epoch. Ordinary Delta uses the strict CDF path.
The Actions projection and Open continue to pay their original model
requests. [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md)

### Source and artifacts

The strict Release Worker comes from `ac21a3dc684d0cc8f8105d03a32e7df156891035`.
The candidate was rebuilt byte-identically after integration at
`27c25e905918df25dfc9bee37b04fb2e072e7d6e`. The first comparison used
the same lockfile, named Delta memory-ceiling selection and Release flags
for both Workers. The final integration adds a Host-only HDFS test dependency.
Both Workers use Build Identity `3f3b87f09d2bb980`, Rust 1.98.1 and
arm64 macOS 27.0.1 (26A434). The delivery merge adds HDFS NameNode and
DataNode dependency edges and rebuilds the named Delta Worker to the same
bytes.

| Evidence | SHA-256 |
| --- | --- |
| Strict Release Worker | `8aa8b240a7bea4f2bbf05cb5e0b39b3c380716aec0bc363a6b2446d46c001aa8` |
| Candidate Release Worker | `7f12a5690c66bd88e1fd84685b8ec6733f41093fa7f65e3dedcf82b97942ced1` |
| Original paired lockfile | `beb1fe86111ba7de0cbcfde6a69e32213356a4ab59c9933634c59c750c4228dd` |
| Integrated lockfile | `bf82916510ae9db8ec1243aeae307e4f1a04ce92b1999c828513814354f139bc` |
| Delivery lockfile | `aa494c3052bf758627b79a11b381b4ffcf33bb3bcb3d558dd581aa6729763c1b` |
| Signed native Host at `777553c73ef3496596f9725cd3d9fdd795402dd5` | `10fcb3301b108cad985bd21a92ace0b52196b0f04ff0a6219d95d8aef9a9bd62` |
| Its signed Release sidecar | `b0c655e6796895df6592acb41bd25b9a85d12996af069d3630af3dfffb6b4d77` |
| 101-member fixture, Version 1 JSON log | `71263628db0fe43a3bceea4b19980079239e8e077b37bcbc247c5d5d63266e51` |
| 101-member fixture, first CDF reply | `1ca8601a3fe547dd925d61598db44be836b8a24e319d015e26acf45d210c7d52` |
| 101-member fixture, last CDF reply | `61be1d895aaccd89349b14386f1882ffe959596cb02910e36b05f842ffb6b815` |

The three edited adapter files have 1,586 lines, down from 1,591 in the
strict source. `document_projection.rs` is 367 → 376, `lib.rs` is
839 → 839 and `footer_document.rs` is 385 → 371. The total includes the
test observation code inside the adapter. The test drivers live in their
Host test modules.

### Allocation and result checks

The candidate removes the allocation and lease of the 2,528-slot model
payment table. The strict fixture made 50, 76, 2,452 and 2,456 model and
control reserves on the first pages of 0, 1, 100 and 101 members. The last
page of the 101-member fixture made 80. Each corresponding scoped
candidate page made zero model and control reserves and retained the
single encoded-owner reserve.

Four admitted concurrent callbacks for the 100-member fixture reached a
strict ledger peak of 12,240,528 bytes and a candidate peak of 6,372,100
bytes. The latter consisted of four original encoded-owner leases. The
fifth call received `CapacityExceeded (worker-capacity)`. The source
descriptors retired with the owning Session while the four result aliases
kept their separate leases. The last alias drops returned the ledger to
zero.

Exact reply bytes match for all five measured pages, including escaped
paths and the second page. An additional read after removing the backing
log returned the original bytes from the captured Session. Invalid
requests, invalid windows and foreign ownership kept their refusal order
and subjects. A canceled gRPC call reached the original call token,
returned its ledger to zero and allowed another call from that Session.
At a fixture reply cap of 1,592,952 bytes, the same 1,592,953-byte encoded
page reached the real reply gate and refused. The smaller next page
remained readable. The existing large-Version Bun round trip through Raw
and Bytes passed with the shared formatter.

The callback retains its declared request and reply caps, 100-row window,
source-free Session authority and shared admission. The encoded result
retains the 8 MiB counting ceiling, the 2 MiB transport gate and original
payment for its fixed Vec and Arc controls through the last framing alias.
The existing Job and Session limits, Open CaptureRuntime payments and
Query and Preview source and account contracts govern their own work.
[Fixture and lifetime tests](../plugins/formats/delta/native/host_tests/cdf_pilot_tests.rs)

### Confined pressure and paired cost

Four concurrent CDF calls returned the exact page in each confined Release
artifact. With a second operation holding the soft threshold, a CDF
checkpoint refused with `operationMemoryLimit` and the same Session
remained readable. Sudden Rust allocations and C pressure retired the
pressured epoch with `workerMemoryLimit` and Retry restored work. Ten
candidate C bursts had observed footprint overshoot of 0.19 to 12.89 MiB.

The independent C trace used the pinned M0 harness and 96 MiB trigger.
Each 2 ms trial observed crossing before the 512 MiB touch cap and reaped
its child. All ten post-signal readings were available. The two overshoot
series fit the 64 MiB trial margin.
[C trace source](https://github.com/prisena/prisena/blob/437de11c90f70e8e9544fda03baf8b0ce9b5d701/spikes/m0-worker-memory/watchdog.c)

| Trial | Crossing interval ms | First overshoot MiB | Post-signal lifetime overshoot MiB | Touched at detection → reap MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 3.022 | 3.61 | 3.78 | 96 → 96 |
| 2 | 3.018 | 40.22 | 40.38 | 132 → 132 |
| 3 | 3.014 | 15.50 | 15.69 | 108 → 108 |
| 4 | 2.558 | 28.95 | 29.09 | 120 → 120 |
| 5 | 3.015 | 41.27 | 41.41 | 132 → 132 |
| 6 | 2.860 | 14.83 | 14.94 | 108 → 108 |
| 7 | 3.013 | 27.02 | 27.02 | 120 → 120 |
| 8 | 2.481 | 32.97 | 33.16 | 124 → 124 |
| 9 | 3.018 | 7.91 | 8.03 | 100 → 100 |
| 10 | 3.014 | 41.66 | 41.77 | 132 → 136 |

The final timings use the Job event channel for Open, Preview and Query.
Each round has 11 alternating pairs after warm-up, with 10 workflows per
side in a pair. Elapsed time covers the Host operation and CPU uses V4
Libproc. Both rounds qualify against 4% CPU and 3% elapsed time.

| Operation | Initial CPU / elapsed | Integrated CPU / elapsed |
| --- | ---: | ---: |
| Open | +0.96% / +1.35% | +2.19% / +0.13% |
| Preview | +2.52% / +1.82% | +1.65% / +0.64% |
| Query | +0.87% / +0.90% | +0.55% / +0.99% |
| CDF | −3.77% / −0.22% | −4.44% / −1.76% |

The earlier zero-filled writer increased CDF CPU by 7.52% and the final
path kept the fixed-capacity writer from the strict encoder. A test-harness
run that polled in 5 ms steps reported Open wall time +3.67%. The
event-based same-Worker control encountered one strict Preview source
validation refusal. Its repeat completed timing and measured CDF wall
+3.68% with identical artifacts. These runs record the source refusal and
scheduling variation alongside the two matched strict/candidate rounds.
[Paired probe](../crates/prisena-default-worker/src/host_query_tests/spawned_worker/memory_ceiling/cdf_pilot.rs)

The signed App opened the 101-member fixture, displayed the first 100 and
the final member, and returned to the first window. A second Window
displayed ordinary Preview and the 601-row Query. After a cooperative
refusal, both the ordinary Query and CDF navigation continued on the ready
Worker. The integrated provider inventory, cohort, locked default and
checked-data runs passed 43 and 90 tests with warnings denied in both
modes.
[Native smoke](LOCAL_ACCEPTANCE.md#delta-cdf-memory-pilot)

The first full Worker matrix recorded one `deltaSourceValidationFailed`
in the existing composed ordinary Delta Query test. That test passed 12
isolated repetitions on each of the candidate and strict main artifacts.
The strict composed run passed 453 tests at
`1a0276433be1d24c5646238a55ad04714a28b292`.

All 40 Worker selections passed 6,331 tests across 73 executions and
all-target Clippy with warnings denied. The first 37 selections passed in
the initial run. The final three tests and strict checks were rebuilt after
removing stale Cargo artifacts left by the strict comparison build.

## Delta retained Actions memory trial

The M4 decision is **go** for the original `delta.actions.v1` projection in the
named Delta development epoch. It shares the armed model and validation
path with the qualified CDF projection. Unconfigured epochs keep original
model payments. Open keeps its CaptureRuntime payments. Schema, History,
Metadata, Files, Raw, Checkpoint, State, Value and Bytes already use their
own encoding routes and keep those contracts.
[ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md) ·
[Stage #1199](https://github.com/prisena/prisena/issues/1199)

The callback assembles the captured list, detail and byte windows from
the immutable Session. It uses Rust-owned model and JSON storage. The
selected Worker also includes the C Zstandard and liblzma codecs, which
have their own allocation paths when selected reads invoke them. The
Host footprint watchdog covers the process containing those calls.
[macOS and codec allocation inventory](research/macos-worker-memory-interfaces-20261121.md)

The strict Release source is `8179d7221f057960b36808dd2e491cf02183ac2f`.
The candidate implementation was tested at
`1b85327ff2711c8156d60fa06ef68b368ef97b5a`. Both use the named opt-in
selection, Build Identity `3f3b87f09d2bb980`, Rust 1.98.1, arm64 macOS
27.0.1 (26A434) and the same lockfile. The Worker rebuild at
`1f841b99896367332d0d27c88afd9011fe9d9a9c` is byte-identical after the
Host integration. The integrated Host moves the Job control wait to an
absolute deadline and its failure-cause ledger records that same timeout.

| Artifact | SHA-256 |
| --- | --- |
| Strict Release Worker | `747d601b7e5e94cb4401a3769059dbe00683358fa1f6570f53b5563031df5f75` |
| Candidate Release Worker | `383d5f2d0703c0595eed5ea4c9b7b1cfcc15560b02f01cc10e6d0acc7a88ec4f` |
| Paired lockfile | `aa494c3052bf758627b79a11b381b4ffcf33bb3bcb3d558dd581aa6729763c1b` |

The edited adapter sources go from 1,215 to 1,214 lines, including their
test observation code. The common constructor removes the separate
strict Actions constructor while retaining the existing strict mode.
The 100-row list removes 2,242 model and control reserves. The captured
detail and its second byte window each remove 63. Each page keeps one
encoded-owner reserve. Four actual concurrent callbacks reduce the
ledger peak from 2,983,464 to 217,404 bytes, the latter comprising the four
original encoded leases. Their last aliases return the ledger to zero.

The 0, 1, 100 and 101-member fixtures preserve 12 exact list, detail and
byte-window replies. The 101-member fixture spans two list windows. Valid
JSON whitespace inside one captured entry exercises its second byte
window. All five CDF control replies also match byte for byte. Removing
the captured log's backing file preserves the retained Action replies.
Invalid schema, version, identity, ordinal and byte window and foreign
ownership retain the original failures. A real gRPC timeout cancels its
original token, mints no reply and readmits the same Session. The same
54,279-byte page fails the actual response gate at a fixture cap of
54,278 bytes, after which the smaller next page succeeds.

The encoded result retains the 8 MiB counter ceiling, the 2 MiB reply gate,
original Vec and Arc control payment and last-alias lifetime. The existing
four-callback admission, shared payload ledger, request bounds and owning
Session persist.
[Projection tests](../plugins/formats/delta/native/host_tests/cdf_pilot_tests.rs)

### Paired and native verification

Each Actions phase uses 11 alternating paired observations after warm-up
and 64 retained calls per observation. CPU is the supervised Worker's V4
Libproc delta. Elapsed time includes the Host call and framing. The same
Worker control stayed within 4% CPU and 3% elapsed, with maximum increases
of 2.72% and 0.63%.

| Operation | Initial CPU / elapsed | Integrated CPU / elapsed |
| --- | ---: | ---: |
| Actions list | −29.72% / −7.68% | −29.15% / −7.98% |
| Captured detail | −1.66% / −0.02% | −4.67% / −0.92% |
| Second byte window | −9.48% / −2.50% | −7.93% / −1.93% |
| Open | +0.70% / −0.56% | +0.05% / +0.58% |
| Preview | +2.11% / +2.05% | −0.13% / +0.89% |
| Query | +0.25% / +0.54% | +0.02% / +0.35% |
| CDF | +0.07% / +0.03% | −0.01% / −0.28% |

The event-timed Open, Preview, Query and CDF comparison uses the M3
workloads. The confined Actions run completes four healthy calls. A
concurrent Query holding the soft threshold causes the Actions checkpoint
to return `operationMemoryLimit (rust-requests)`. The same Session
subsequently returns its strict bytes. Sudden Rust refusal and C
footprint stop retire the pressured epoch and Retry restores work.
[Native Actions timing probe](../plugins/formats/delta/native/host_tests/actions_paired_probe.rs)

Ten real C bursts on the strict and candidate Workers recorded maximum
observed overshoots of 12.41 and 12.36 MiB. The independent pinned C
harness quantified crossing and touch progress at the same 96 MiB
trigger. All ten 2 ms trials crossed before the 512 MiB touch cap and
fit the 64 MiB overshoot margin through the post-signal reading.

| Trial | Crossing interval ms | First overshoot MiB | Post-signal lifetime overshoot MiB | Touched at detection → reap MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 3.020 | 5.38 | 5.47 | 96 → 96 |
| 2 | 3.013 | 6.66 | 6.75 | 100 → 100 |
| 3 | 3.011 | 46.25 | 46.34 | 140 → 140 |
| 4 | 2.924 | 40.42 | 40.63 | 132 → 132 |
| 5 | 3.014 | 51.66 | 51.80 | 144 → 144 |
| 6 | 3.018 | 4.89 | 5.05 | 96 → 96 |
| 7 | 2.857 | 38.19 | 38.33 | 132 → 132 |
| 8 | 3.014 | 48.28 | 48.42 | 140 → 140 |
| 9 | 2.756 | 7.28 | 7.42 | 100 → 100 |
| 10 | 2.359 | 28.42 | 28.58 | 120 → 120 |

The signed App verified both list windows of 109 Actions, Version 1
action 4 and the original byte offsets 0 and 8,192. It returned to the
first byte window and opened the CDF control with the same ready Worker.
The signed Host SHA-256 was
`dcb165bf143af7e25ca0b9f53e2143dd8bd9ad0002feb3a4a74e38fa14da1ae7`
and its signed Worker was
`f075c71550cb60341d0bf5ee5e07a3173598be4b0887b83e9fcecd92240a9927`.
[Native Actions smoke](LOCAL_ACCEPTANCE.md#delta-retained-actions-memory-trial)

Delta source and cohort checks, the locked default and checked-data
provider tests with 43 and 90 passes, and their strict Clippy passed.
The Delta scoped four-selection gate passed 911 tests across ten
executions. The gate and the named ceiling selection passed
warnings-denied Clippy. The integrated lockfile SHA-256 is
`a0f2f8f7a47e9f8c77699ff08577feeb43475bf87895dce6946b8b474240cf96`.

## Delta Preview memory trial

The M4 decision is **go** for the named Delta development Preview. It
covers the operation-local encoder scratch in an armed Worker epoch.
[Stage #1200](https://github.com/prisena/prisena/issues/1200) applies
[ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md)
and the [ADR-0204 LiveRead contract](decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md#decision)
to `delta.preview.v1`.

The eligible allocation family is the flat Rows encoder's temporary
retainer, row slices, UTF-8 and Binary cell truncation, column and header
models, IPC measurement and final IPC scratch, FlatBuffers, and bounded
temporary encoding errors. The encoded result carries only the fixed
writer's original Vec and permit-backed Arc. Source buffers and original
Arrow and read-error aliases keep their separate P/W leases. Preview uses
the same execution Task and physical plan, Required source verification,
stop and actual join. The runtime seals the original LiveRead account at
zero before returning either slot.

The [physical codec gate](../crates/prisena-parquet-admission/src/physical/pages.rs)
admits uncompressed and Rust Snappy data on this Delta source route.
The Rows writer uses uncompressed Arrow IPC. The named build links C
Zstandard and liblzma for other codec routes. Native synchronization
controls retain their original reservations. The Host watchdog covers
the whole Worker footprint, including allocations beyond the Rust
counter. [Codec inventory](research/macos-worker-memory-interfaces-20261121.md)

### Source, allocation and frames

The strict Release source is `60cd900c055859c28bfcb03cd11baf62d8009d61`.
The [strict probe](../plugins/formats/delta/native/host_tests/preview_pilot_tests.rs)
was fixed at `e71d6b68727183daeb83d8e6d0f362f154b06f69` before replacing the
payments. Both Release builds use the same lockfile and named selection,
Build Identity `3f3b87f09d2bb980`, arm64 macOS 27.0.1 (26A434) and Rust
1.98.1. The candidate code was tested at
`5a82bec6e18e6ce48329dd136b609e7006e777fd`. The named Release Worker
rebuild is byte-identical at integrated source
`3a9280191769271b1a7e99944cabc07d02897f8f` after the Host and frontend
integration from [#1213](https://github.com/prisena/prisena/pull/1213).
[The later HDFS fixture merge](https://github.com/prisena/prisena/pull/1222)
changes the standalone spike and Changelog. The checked application,
Worker and lockfile inputs are identical at that merge.

| Artifact | SHA-256 |
| --- | --- |
| Strict Release Worker | `ed4dcaad50f87a5218718b5b81d537968b20e502c5409a6ad86377f8ef8c640b` |
| Candidate Release Worker | `f320c0299ba56076c1018c1de47392d17df10e2c20ffb4809fbd9ceb7832d917` |
| Paired lockfile | `a0f2f8f7a47e9f8c77699ff08577feeb43475bf87895dce6946b8b474240cf96` |

The Delta adapter's Preview source shrinks from 255 to 243 lines. The
shared SDK grows by 83 lines to reuse the same admission, batch checks and
encoder. The Worker runtime grows by eight to expose the epoch reading
through the actual LiveRead receiver. The armed path removes one W pool
reservation and one scratch sublease per Preview. It keeps the exact flat
quote for admission and eliminates its duplicate calculation. The unset
path keeps the original W and scratch sublease.

Four overlapping submitted jobs honor the single actual Delta Preview
slot and complete on the same Session. For a 100-row window each strict
LocalLiveRead account peaks at 216,720,289 bytes. The armed candidate peaks
at 150,994,944 bytes, a reduction of 65,725,345 bytes of reservation.
The unset candidate reproduces the strict peaks. The result holds its
2,097,368-byte permit through the last alias, after the LocalLiveRead
account has drained. These figures come from separate ledgers.

The Snappy fixture has 601 rows and long Unicode and Binary cells. The
strict and candidate outputs match across the following actual confined
Preview frames. The 1 MiB policy keeps exactly rows 0–73 and marks the
window byte-limited.

| Window | Frame bytes | SHA-256 |
| --- | ---: | --- |
| 100 rows at offset 0 | 1,403,356 | `bbc3ff1ff41f95155a66accd4b421752e160ae51b5484b6a45ca7235d3c7436f` |
| 3 rows at offset 99 | 18,776 | `9daf0425fdcf17b68e601e8b4b0a8260907945df32d7ab54a97c92f11f04c079` |
| Last row at offset 600 | 2,395 | `e72f2889dd24e452e966f1919869548062988ef8e616ee43c25710591c8d560a` |
| Empty window at offset 601 | 985 | `1f186f76fd7bd1c8e41aea1df41bf8c511e2f79380cec276ea952ca8bc8bc76d` |
| 1 MiB policy at offset 0 | 1,041,882 | `c76928218f740451fbb8273da287f2d6a57d3682ab6710c63586fee4ec247540` |

Malformed private requests keep `privateSchemaMismatch (delta-preview)`.
Limits above 100 take `invalidDocument (documentLimitExceeded)` before
private request decoding. Existing tests exercise ordinary cancellation,
changed source Revision, bad physical footer, missing member and recovery.
A concurrent Query at the soft threshold refuses Preview with
`operationMemoryLimit (rust-requests)` and leaves the same Session and epoch
readable. The sink preserves that classification at a write checkpoint.

### Paired cost and watchdog

The event-timed workflow uses one warm-up and 11 alternating pairs with ten
independent workflows per observation. CPU uses the supervised Worker's V4
Libproc delta. Elapsed time includes the Host operation. The identical-worker
control has maximum paired median increases of 1.49% CPU and 1.93% elapsed.
Paired medians satisfy the 4% CPU and 3% elapsed gates.

| Operation | Initial CPU / elapsed | Integrated CPU / elapsed |
| --- | ---: | ---: |
| Open | +0.37% / +0.32% | −2.84% / −0.99% |
| Preview | +0.13% / −0.01% | −0.48% / −0.41% |
| Query | +0.12% / −0.01% | −0.45% / −0.33% |
| CDF | −0.54% / +0.05% | −0.40% / −0.20% |

The integrated Host repeats the confined comparison of all five frames,
the soft refusal and recovery on the same Delta Session and epoch.

Ten actual C bursts per confined Worker yield maximum observed overshoots
of 20.06 MiB for strict and 16.44 MiB for candidate. Those runs also cover
both Rust refusal paths, confirmed epoch retirement across Windows,
independent Parquet work and Retry. The independent C harness repeats ten
2 ms trials at the 96 MiB trigger. Every crossing appears before the
512 MiB touch cap and fits the 64 MiB margin through the post-signal reading.

| Trial | Crossing interval ms | First overshoot MiB | Post-signal lifetime overshoot MiB | Touched at detection → reap MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 3.012 | 47.30 | 47.63 | 140 → 140 |
| 2 | 3.019 | 1.52 | 1.52 | 96 → 96 |
| 3 | 2.247 | 35.11 | 35.28 | 128 → 128 |
| 4 | 3.024 | 2.97 | 3.08 | 96 → 96 |
| 5 | 3.023 | 1.03 | 1.11 | 92 → 92 |
| 6 | 2.776 | 4.02 | 4.27 | 96 → 96 |
| 7 | 3.022 | 7.05 | 7.23 | 100 → 100 |
| 8 | 3.016 | 6.80 | 6.95 | 100 → 100 |
| 9 | 3.049 | 42.86 | 43.05 | 136 → 136 |
| 10 | 3.009 | 5.14 | 5.31 | 96 → 96 |

### Native application

Both signed Apps opened the 601-row uncompressed table and showed the
0–49, 50–99 and returning 0–49 Preview windows, Unicode values and the
4,096-character truncation notice. Format Workers showed the first Delta
epoch ready with the 64 MiB Rust request limit and the 96 MiB footprint
trigger. Both Apps quit normally.
[Native Preview smoke](LOCAL_ACCEPTANCE.md#delta-preview-memory-trial)

| Signed artifact | SHA-256 |
| --- | --- |
| Initial Debug Host | `2f9bdf4e73dca9276fc9e0ad1ffe4386ca28047b2e9648e2baa3cb2f15518e0e` |
| Integrated Debug Host | `03f2257f51290f5447c3dc57875dcdec4db832176aecd4d57570cf42526c603c` |
| Release Worker in both Apps | `d6f50d32ed51fa7968757e1bfce7e6cfdda2fdfbf2b842091c1e0e1b20f472ac` |

### Automated verification

The complete 40-selection Worker matrix passes 6,357 tests across 73
executions and warnings-denied Clippy. Delta provider source and cohort
checks pass, with 43 default and 90 checked-data locked tests and strict
Clippy for both modes. The integrated locked workspace passes 3,794
tests across 94 executions and warnings-denied Clippy. The integrated
frontend build and 121 related Bun tests pass. The Host graph, format
registration, 114-wire-schema check and both failure ledgers pass.

The first integrated workspace run failed the remote Range Channel
shutdown test's polling assertion. An isolated repeat waited in the
fixture's Worker thread join. In a separate build of main at
`90c1a69a31775f5ef85bbd2b7415281f2385c019`, fifteen of 24 isolated
trials passed and nine exceeded the eight-second test window. The full
integrated workspace retry passes, including that test.

## Delta Query memory trial

The M4 decision is **go** for the temporary filter-decision vector in
the named Delta development Query.
[Stage #1201](https://github.com/prisena/prisena/issues/1201) tests the
filter-decision vector in the ordinary `delta.query` provider under
[ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md).
DataFusion 55.1.0's logical filter-pushdown rule reads the vector in its
local `supported_filters` binding. Every Delta entry is `Unsupported`.
The rule retains the residual filter and drops its enum vector before
returning the logical plan. The vector holds only plain filter decisions.

The armed Query exemption removes that vector's P sublease. The exact
Layout calculation and the 16-invocation mechanism gate still run in
their original order. The per-kind registry counts the invocation in
both modes. The original allocation path reserves P before the vector
in an unset epoch.
[Delta provider wrapper](../plugins/formats/delta/native/src/query_execution.rs)

The exception is within
[ADR-0198](decisions/0198-fund-current-query-source-planning-and-execution.md#owned-controls-payloads-and-runtime-boundary)
and the logical planning lifetime of
[ADR-0202](decisions/0202-prepare-one-actual-query-context-before-provider-binding.md#decision).
The original Task, actual Query pool, prepaid provider and validation
guard, source-driver controls and published rows preserve their original
P/W ownership. The held-descriptor loop, classified read tickets and
Bytes and error aliases continue through
[ADR-0200](decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md#prior-storage-and-owners).
Required verification, input-wide temporary FD limits, stop and actual
drain precede the value and account settlement barriers. The original
value owner stays through last alias and Results encoding.
[ADR-0222](decisions/0222-retain-original-query-value-owners-through-result-encoding.md)

The native constructor's selected path/seed work uses its aggregate C
payment. Selected file ordinals share an invoice with the lasting
iterator control and file ID. The shared result encoder and the runtime
control stack keep their distinct existing budgets. These families stay
on their original paths. The checked leaf continues to use uncompressed
and Rust Snappy data. The named artifact links C Zstandard and liblzma
for other routes, and the watchdog measures the process footprint.
[Codec inventory](research/macos-worker-memory-interfaces-20261121.md)

### Strict baseline and ownership observations

The strict source is `99c8bf5eb694bec686937839cf434ab16d99f456`.
The unchanged accounting probe is bound to
`512def75b3580fdece3d215a98095c2802dc5dc6`. Both Release builds use the
named ceiling selection and identical lockfile. The integrated local
Host is from `beb0ee6b9680e567d484023d6fd362e296c355b4`. Its rebuilt
Release Worker matches the original candidate bytes after the Host's
[NameNode failover integration](https://github.com/prisena/prisena/pull/1223).

| Artifact | SHA-256 |
| --- | --- |
| Strict Release Worker | `7a9d7b009cfdacadcf55d58eb888593ae8c66322b113144862e501270ecf6b94` |
| Candidate Release Worker | `89651e17b36299a4f5ff66975e35c484a8652728b1f16f296e82ce2f510eeadb` |
| Paired lockfile | `a0f2f8f7a47e9f8c77699ff08577feeb43475bf87895dce6946b8b474240cf96` |

The adapter file decreases from 2,318 to 2,314 lines by sharing the
existing typed error conversion when it reserves P. The runtime adds
five lines to expose the ceiling for the actual Query. The two
disposable Queries each make four nonempty filter-decision calls. The
strict path pays four 2-byte P subleases per Job, as does the candidate
with an unset ceiling. The armed candidate keeps the four mechanism
entries and omits those four subleases. Temporary observation code was
removed before the Release builds. The same actual account in each
mode measures 150,994,944 bytes at sampled peak, covering original
48 MiB planning and 96 MiB working reservations.

| Exact Results frame on the fixed file identity | Bytes | SHA-256 |
| --- | ---: | --- |
| Filtered aggregate | 51,365 | `3ce0cf5dc62f92374037a62b1e8ecc637322821e69cc035593e57728709abceb` |
| Residual window | 52,625 | `935f50ac8e94dc150762a00bf3aeb14a159007e2f91f3a53aeb5c0691defd1ff` |

The aggregate returns 12,020,601 and 96,164,727. The residual query
returns ids 100–149 in order. Both keep four Plan phases, and the
Run payload survives File closure. The read-only refusal is
`queryPlanningFailed (sql)`. Real ordinary and DV Query cancellation
joins the source and readmits the Session. A raw forwarded buffer keeps
the original W through its last alias. The two confined binaries verify
both raw frames and four submitted Queries on four Sessions. Two Query
slots allow an ordinary Query to observe a second Query holding the
soft threshold. The refused Query leaves the epoch live and recovers the
same rows on its original Session.

### Cost, watchdog and native acceptance

The event-timed comparison uses 11 alternating pairs after warm-up
with ten independent workflows per observation. Its Query contains
both residual predicates and one source scan. The identical-worker
control peaks at median increases of 0.80% CPU and 0.48% elapsed. All
paired phases stay within the 4% CPU and 3% elapsed gates.

| Operation | Median CPU change | Median elapsed change |
| --- | ---: | ---: |
| Open | −1.74% | −1.36% |
| Preview | +1.22% | +1.19% |
| Query | +0.27% | +0.35% |
| CDF | −0.18% | +0.76% |

Ten actual paired C bursts yield maximum observed overshoots of
16.48 MiB on strict and 19.94 MiB on candidate. Both Rust refusal paths
and the C footprint stop retire their epoch, leave the separate Parquet
Worker live and permit Retry. The independent 2 ms C trials each cross
the 96 MiB trigger before their 512 MiB touch cap and stay inside the
64 MiB margin.

| Trial | Crossing interval ms | First overshoot MiB | Post-signal lifetime overshoot MiB | Touched at detection → reap MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 2.462 | 29.02 | 29.05 | 120 → 120 |
| 2 | 3.016 | 6.70 | 6.86 | 100 → 100 |
| 3 | 3.023 | 3.16 | 3.30 | 96 → 96 |
| 4 | 3.009 | 38.38 | 38.52 | 132 → 132 |
| 5 | 2.686 | 1.11 | 1.20 | 92 → 92 |
| 6 | 3.009 | 44.97 | 45.09 | 136 → 136 |
| 7 | 3.012 | 42.55 | 42.67 | 136 → 136 |
| 8 | 3.015 | 41.83 | 41.95 | 136 → 136 |
| 9 | 3.014 | 9.22 | 9.38 | 100 → 100 |
| 10 | 3.008 | 35.08 | 35.19 | 128 → 128 |

The signed App shows 50 matching rows, an ID sum of 6,225 and all four
Plan phases. A native pressure Run reports
`operationMemoryLimit (rust-requests)`. The original SQL succeeds again
on the same Session and ready Worker epoch. The delivered Run remains
readable after closing its File. The App quits normally.
[Native Query workflow](LOCAL_ACCEPTANCE.md#delta-query-memory-trial)

| Signed artifact | SHA-256 |
| --- | --- |
| Debug Host | `643f258aef8a90f381aaff418b94520d9db450cf7d5b53b1391e106a7da6f2ee` |
| Release Worker | `0240576a2a863b9c76416b10a1d321f4b8ba53fcece52bdd91acc30c2ed52508` |

The 40-selection Worker matrix passes 6,362 tests across 73 executions
and warnings-denied Clippy. The locked workspace passes 3,800 tests
across 94 executions and strict Clippy. The Delta provider passes its
source and cohort verifiers, 43 default and 90 checked-data locked
tests, and strict Clippy in both modes. The named frontend build, Host
graph, format registration, 114-schema check and both failure ledgers
pass.

Across the three M4 Delta trials the edited adapter sources go from
3,788 to 3,771 lines. The respective records describe their original
encoded owners, source and Run payments, and reservations removed.
[Actions record](#delta-retained-actions-memory-trial) ·
[Preview record](#delta-preview-memory-trial)

## Delta legacy cause reductions

Delta keeps the original Job or held-source failure first. Preview and
final source validation borrow fixed explanations from recognized engine
and Delta-owned errors. Opaque causes use the fixed Preview or validation
stage explanation. Retained JSON distinguishes malformed from incomplete
UTF-8, and Preview and the held footer classify actual local context
identity failures. Ordinary Query admission classifies the original Job's
read refusal under the current binding labels. The ledger records the
remaining fixed refusals at the original constructor, projection, source
and alias boundaries.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Delta | 162 → 0 | 0 → 26 | 0 → 0 | 0 → 125 |
| Repository | 693 → 531 | 244 → 270 | 6 → 6 | 93 → 218 |

The independent provider harness lock records three existing application
dependency edges. The contract crate uses `chrono 0.4.45`, and the physical
Parquet admission crate uses `arrow-buffer 59.3.0` and `miniz_oxide 0.8.9`.
The offline comparison matched all package identities, sources and checksums.
The typed seed fixture copies the captured Add's optional tags into the
kernel descriptor. The DV prefix test selects version 1 of the existing
fixture, which contains the deletion vector, and keeps its original
NoDV, stock and public file-ID refusal assertions.

The four Delta-scoped Worker selections at `c83ef6a8e` passed 883 tests
across ten executions and strict Clippy. Three additional native tests
with Developer Detail exercised fixed Query admission reasons, bounded
engine wrapper inspection and a paid Delta error with zero P remaining.
The scoped paired development Worker at the same source had SHA-256
`83c245881c1bebd4af4338b4234ea36e264962ca2dafc0bbfcd84571bc22867d`.
It passed the three real confined probes for failure labels and ownership,
checkpoint sidecars, and ordinary Rows, SQL, held footers, Revision and
reap. The f985 Saved App and finite adoption evidence retain their
original source bindings below.

The independent provider harness passed 43 default tests and 90
`checked-data` tests in its locked offline modes, with strict Clippy in both.
Source inventory and cohort checks passed with the exact published and
checked source identities. The cause gate matched 1,025 reviewed exceptions
and left 531 legacy sites across the three remaining table plugins.

## Iceberg legacy cause reductions

Retained JSON distinguishes invalid from incomplete UTF-8. Held footer
requests describe incomplete JSON, schema refusals and general decode
failures. Footer encoding still reports the original receiver refusal first. Complete Open
and retained projection encoding borrow a fixed explanation from the
already paid encoding failure. Preview identifies its actual context,
encoding profile or funding refusal. Final Query verification keeps the
first source or funding failure and uses a fixed reason for the final
verification fallback. All Operation codes and subjects keep their
established labels.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Iceberg | 198 → 0 | 0 → 53 | 0 → 1 | 15 → 145 |
| Repository | 326 → 128 | 293 → 346 | 6 → 7 | 394 → 524 |

The independent classified file-read fixture names its existing recorded
read tuple to satisfy strict Clippy. It keeps the original assertions and
both checked source inventories.

At native source `83df45e9b`, the four Iceberg scoped Worker selections
passed 1,031 tests across ten executions and strict Clippy. The focused
footer request test passed with Developer Detail enabled. It covers the
Serde enum decoder's general refusal for a boolean Role and the distinct
incomplete JSON and schema refusal cases.

The paired Iceberg development Worker at the same source had SHA-256
`2ea0aa0b93aa2e60dde2fad272ecf38f0564036482ca7c5c1d26e0896fd5fed1`.
All four A3c confined tests passed on macOS 27.0.1 arm64. They exercised
the established Open, Raw, footer, Preview and Query failures, explicit
metadata selection, exact Raw bytes and ordinary Rows, SQL and held
footers. The tests checked Job, Session and Epoch attribution, account
retirement, Revision recovery and process reap.

Both bounded JSON leaf modes passed 29 tests and strict Clippy. The
official source verifier matched the exact archives, 456 Core and 106
Provider entries, and the recorded 37-file and five-file patches. The
cohort gate checked the independent P1 graph against 46 exact application
engine packages. The locked offline harness passed 61 Null and 62 native
Deflate tests and strict Clippy in both modes. The Complete OCF gate
checked 54 and 60 actual artifacts from the respective source-stamped
builds. The f985 acceptance below keeps its original source and artifact
binding.

## Current integration status — 2026-10-27

Finite ordinary local Delta Lake and Iceberg inspection, Document Rows,
bounded logical Preview and central read-only SQL have completed the scoped
native workflow at production source
`f985f5ff79d505da8bbc89dffb79fa939e728f8b`. The 35-fact
[native verification](research/delta-iceberg-local-read-only-native-verification-20261027.md)
records the actual Saved App, inputs, supported workflows and limits. The
full 122-command feature matrix now passes by explicit source composition.
Final documentation and independent review are complete. Publication is carried
by [#738](https://github.com/prisena/prisena/pull/738); its GitHub state records
the final merge. The qualified compiler source is `0bf72c902941bf8c1d9c2cbce37d54f31980c04b`: the
SDK handshake and seven Host feature-gate/oracle files change tests only;
production and native evidence retain their f985 source.

[#738](https://github.com/prisena/prisena/pull/738) is based on main and includes
the qualified code, source-bound final documentation and reviewed main navigation
merge. Its production implementation remains byte-identical to f985. #734/#736/#798/#802 are closed as
superseded by #738, with their branches, original reviews and evidence retained.
Their old 718-external graph is not revalidated or relabelled as this integrated
774-external graph. The root lock remains
`6153d2ced52b0754cd992300ef88f18525c3df8c8383ec4a4ba2e18887018c17`
(815 packages, 774 external identities, 3320 resolved edges). ADR-0229 remains
Proposed; this status update changes no accepted decision body.

The original 661 Rust record is an explicit source-equivalence composition:
workspace units at b763 pass 2255/0/30 ignored; Iceberg units at 623 pass
156/0/2 ignored; workspace strict passes at 46d952b5; selected units at cc4
pass Worker 316/0/28 ignored and Iceberg 156/0/2 ignored; selected strict passes
at 661. Source/static 7, wire 2, Host 1, the frontend build, 2419 Bun tests and
18 frontend selections pass at their recorded source. Four byte-identical
marks acquire forward mtimes: the raw frontend result remains stat-false,
with a separate passing content projection and actual post-Bun source snapshot.
The original records remain bound to 661, not a new whole-workspace run at f985.

The subsequent production repair preserves a real held-member/source failure
instead of classifying it as Unsupported. At f985 the affected native Iceberg
suite passes 159 tests, including three new classification cases; the exact
ordinary missing-member Host regression and recovery also pass. The original
661 73-artifact/backend proof is explicitly reused through 68 unchanged source
hashes and exact artifacts/fingerprints/markers; its OCF fresh:false remains a
661 compilation fact. A new ordinary f985 release-bin event compiles native
Iceberg fresh:false and binds the new Saved App/Worker to that unchanged closure.
The App result is `/private/tmp/prisena-row-f985-component-reuse-v3/app-01/RESULTS.json`,
SHA `282bf62815dd73a1637b8ddc5b92de359cd00ed7eb118523a77e0360b81c7c05`.
The changed native implementation is not qualified by the older App bytes.

Two actual confined Rows tests complete through four list/run calls against
that Saved f985 Worker. The independently copied cc4 test executable supplies
unchanged, explicitly compared closed-test/harness/writer source; no fresh f985
test-executable code generation is claimed. The result SHA is
`29acc548022d770a061809d167063843368494836eadd824c7ca97ad520faf01`.
Real ordinary writer exports provide the two byte-inventoried native fixtures.

On the Saved f985 pair, Delta returns COUNT/SUM(id) 601/180300; Iceberg returns
COUNT/SUM(id)/COUNT(region) 514/65792/384. Both Preview windows, Plan/Profile,
read-only refusal/recovery, controlled hold cancellation, sourceChanged and
restored new Open, and held Parquet footer declarations are observed. Retained
Runs remain readable after File close. Closing all Runs gives source FD 0,
fresh Open succeeds in the same Workers, and normal Quit is followed by the
Host and all five Worker PIDs disappearing. System/light/dark and the measured
400×270 main window are covered. GUI observes descriptors, not invented
cross-process numeric Job accounts or child exit-code 0; deeper cancellation,
account/alias and delete-role footer checks retain their separate test evidence.
FACTS SHA is `28881b8c710a97547eb2dd02b330ed8410efcd9eda14b033500f7b326c507a40`.

Native implementation includes Delta JSON/checkpoint reconciliation,
multi-file DVs, finite flat NoDV Name/Id mapping/evolution, captured action/CDF
declarations and held active-Add footer inspection; Iceberg includes finite
current-Snapshot Complete Null/raw-Deflate metadata, held Parquet data/delete
members, position/equality/mixed deletes, flat field-ID evolution, stable
Identity partitions and held footer inspection. GUI does not exhaust every
semantic family; the verification record distinguishes native cases from
unit/confined coverage. Normal Preview/physical callbacks use Some profiles.

Historical CDF rows, table-member Page detail, member Bytes/physical Preview,
ORC/Avro child detail and out-of-profile wide/non-flat row families remain
unavailable with explicit reasons. Delta captured-metadata Bytes, independent
standalone file Open and logical table Preview/SQL retain their contracts.
The closed Preview Rows encoder accepts at most 16 flat output columns and
100 rows. Footer facts are declarations with uncaptured statistics labelled
NotCaptured, not inferred applied deletes or Page/index evidence.

After f985, S6a of the [table-format Document alignment plan](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
adds Delta's SQL metadata tables (ADR-0234). A row-admitted Query also
registers `files`, `tombstones` and `history`: one row per active Add, Remove
tombstone and captured JSON commit. Each is built from the retained
inspection when a plan scans it and paid from the Query's original planning
P. The tables read no source and add no Session retention. Rust, Host and
Browser Mock checks cover them, and the spawned confined rows gate queries
them on a branch-built `delta-development` Worker. The f985 native workflow
predates them, so their native acceptance is outstanding.

Dependency #731 is merged as `f81011db4e957737f9d9717cf32871470b77b40f`;
its exact 23d9 compiler/release/backend/App/11-confined/native compatibility
remains in the [dependency record](research/iceberg-application-dependency-selection-20261025.md#mainca-synchronization-verification--2026-10-27).
That earlier dependency-only evidence remains separate from the completed
f985 Rows workflow.

| Final verification field | Source-bound actual status |
| --- | --- |
| Full current 122-command feature matrix | PASS by explicit source composition: original ordinals0–59 actually exit0 at 4d6, then ordinals60–121 actually exit0 at 0bf72c90 after the test-only repair. The new62 calls complete in1136.133s and all four guards pass. RESULTS is `/private/tmp/prisena-row-f985-component-reuse-v3/matrix-04/RESULTS.json`, SHA256 `1cdcf4e8b668aaf9bafcd7132de446438ee233c0e43e5c54450f48d881c6b571`. No fresh whole-script execution is claimed; `standard_success_marker=false` is preserved. Original whole-false/resource-stop records remain unchanged. |
| Final compiler/source bridge | Matrix source0bf72c90 differs from App/native sourcef985 only in the reviewed SDK test and seven gated Host test files. The original4d6 prefix60 has exact compilation-scope exclusion proof; its binding is `/private/tmp/prisena-row0bf-matrix-tail60-preparation-v1/PREFIX60.json`, SHA256 `6dc03bc26349eee493473ae1b934bcf75ac3dd235149b2e99c9bf3d8a29948cc`. App/cohort/native facts retain their actual sources. The final documentation commit is a docs-only child of0bf, not a new compiler/App/native cohort. |
| Final PR source, docs and independent review | Qualified code0bf, final Markdown-only child76 and the reviewed main integration are published through #738. Final Standards/Spec documentation reviews and the actual merge-tree review report no P0–P2 findings. All7142 non-Markdown/non-spike application paths remain exact to0bf/76; all181 main decision files are preserved. The final merge is recorded by the linked PR, not inferred from an old local evidence file. |

Parquet remains the only default product. Remote stores, catalogs, Generate
and default-product promotion remain outside this local read-only scope.
Historical sections below preserve their original source and failure/pending
statements; this section owns current status.

## Historical integration status before source661

The active row integration is draft [#738](https://github.com/prisena/prisena/pull/738).
At exact Rows `520f17ef`, the fresh six-command follow-up passes formatting,
Complete Null44 tests and strict, native-Deflate47 tests and strict, and the
unified Worker299 passed/0 failed/26 ignored plus native-Iceberg156 passed/
0 failed/2 ignored. All source/evidence/app/input guards pass. All three former
evolution/delete-combination Open refusals now succeed with the original48MiB
Open ceiling, quote amounts and actual row/SQL assertions unchanged.

The final narrow repair retires only the original Schema temporary permit after
capture and the second semantic Value validation have both actually dropped
their scratch, before caller Header/ReaderBuilder construction. Schema graph,
Header, row, error and Arrow-alias payments remain separate and unchanged.
Independent source review reports no P0–P2 findings; new tests cover each real
interruption checkpoint, phase retirement and q/q-minus-one before the reader.
The earlier Header/key-slot quote alternative was not implemented. Original
failures and conservative guard refusals remain preserved at their own sources.

Normal merge `be64ef33` now integrates fixed-main shared #798/#802 ancestry
while preserving the exact reviewed tree `8fc660da`, all latest Rows repairs,
lock815/774/3320 and all718 parent external identities/checksums. Independent
Standards and Spec reviews, exact object/replay checks and separate phase review
cover the merge resolutions. The merged source is still UNCOMPILED_UNRUN;
Row520 passes do not qualify it. Fresh stable combined-source checks, artifact/
backend/closed-Worker qualification and native acceptance remain required.

Shared contracts have separate main-based draft
[#798](https://github.com/prisena/prisena/pull/798), now `6b4ca5c3`: canonical
early Query result ownership, source-funded Runtime carriers and original-P
Rows encoding, preserving main's718 external identities. Its frontend build,
2418 Bun tests and light checks pass at `6eadf76e`; its own Rust/artifact/native
qualification remains separate. Draft [#802](https://github.com/prisena/prisena/pull/802)
at `b824a437` adds held-current-table matching without a new descriptor or row
permission. Its first Runtime command stopped at four parent test `StreamExt`
compile ambiguities before tests executed. Four redundant test-local imports and genuine test-observer/precondition
defects are repaired. At childa7ac, Runtime203/0/5 and strict pass; SDK default
and test-support each155/0/0 and Query75/0/2 pass. A test-only byte literal
Clippy correction is followed by a fresh passing b824 strict-only tail. This
is explicitly split-source evidence, not a single current-source four-group
run; production Runtime/SDK and manifests remain byte-identical across that
last test-literal correction. Independent source reviews retain their exact scopes. ADR0229 remains
Proposed. Fixed-main/shared semantic integration precedes final row qualification.

Dependency prerequisite [#731](https://github.com/prisena/prisena/pull/731) is
separately published at fixed-main `23d9eb6c`. It passes1904 workspace tests,
175 selected Worker tests, both strict gates, wire/Host/frontend checks,
2418 Bun tests and its full122-command selection matrix. Fresh independent
Delta default43 tests plus strict and Iceberg Null40 plus54-cohort/strict also
pass. The Delta default ending artifacts are independently saved before the
checked-data mode starts; Iceberg Null evidence is being saved before native-
Deflate. All14 current-source compiler obligations now have actual passing records,
including checked-data89 plus strict and native-Deflate41 plus60-artifact/
strict. The first ordinary release build succeeds but the original fresh-OCF
gate refuses a cached event; its original failure remains. Seven exact OCF
cache files were independently saved and removed under the authorized target
cleanup, and a fresh ordinary cohort retry is running. Current artifact/bundle
and native compatibility gates remain required. Original resource-stopped attempts remain
non-passes; these dependency results do not qualify row implementation.

The work is parallelized by dependency: shared Runtime/SDK qualification,
Delta/Iceberg source and semantic repairs, and fixed-main integration/review
prepare independently. At most two Rust groups run at once, each with one
compiler job and its original resource guards; native UI acceptance has one
application owner. A failure blocks its dependent acceptance, not unrelated
source work. Merge order remains verified shared prerequisites, dependency
adoption, then table consumers. Source-only or metadata-only PRs do not complete
the approved local read-only scope.

Historical dependency source `7c7d7f02` separately completed its full96-command
matrix, four independent harness modes,73-artifact gate,11 fresh compatibility
tests and scoped native ORC/Avro/Parquet plus Delta checkpoint/Iceberg selected-
JSON checks, including themes,400×270, retained Runs, source-FD0 and normal Quit.
Those results do not qualify `23d9eb6c`, the new Complete path or this row
implementation. The [dependency record](research/iceberg-application-dependency-selection-20261025.md)
retains exact source and artifact bindings.

Ordinary generated Delta and Iceberg factories implement finite same-Open
capture, Document Rows/query hints, central read-only Query and actual-Task
bounded Preview. Source includes Delta checkpoint/JSON-tail reconciliation,
multi-file DV, finite flat NoDV Name/Id mapping/evolution, action/CDF declarations
and held active-Add footer inspection; Iceberg includes Complete Null/raw-Deflate
metadata, position/EQ/mixed deletes, flat evolution, stable Identity partitions
and held data/delete footer inspection. Implementation is not accepted behavior:
remaining semantic tests, source/Layout/artifact/closed-Worker qualification,
historical-feature reconciliation and fresh combined native Open/Preview/SQL/
cancel/revision/retained-Run/FD/Quit and appearance checks remain open. Historical
CDF rows are unsupported. Remote/catalog/Generate/default-product promotion
remains deferred. No metadata-only or source-only slice completes the approved
local read-only goal. Entries below preserve prior sources and failures.

## Outcome and boundaries

Deliver local Delta Lake and Iceberg inspection, bounded Preview and read-only
SQL through the existing Inspection Document and Query/Run path. Preserve the
default Parquet selection. Remote stores, catalogs, Generate and product
promotion are deferred by the owner's explicit scope choice. The completed
ORC/Avro work remains recorded in [its own ledger](FORMAT_REINTRODUCTION_PLAN.md).

The archive `archive/v1-formats-20260926` supplies algorithms and regression
cases, not adapters to restore wholesale. Inventory and classify every local
historical feature during P1; carry supported behavior forward or state its
exact restriction. A metadata-only slice is intermediate delivery, not
completion of this migration.

## PR sequence

Independent workstreams start from verified `main` and progress concurrently.
A dependent implementation may be prepared on its predecessor's branch while
that predecessor is reviewed; record that dependency in its draft PR and rebase
onto verified merged `main` before final acceptance. A dependency, authority
change or decoder warrants a separate PR when it has a distinct review gate;
individual source-budget observations do not each require a PR.

### Parallel execution, approved 2026-10-25

The owner requested parallel implementation after reviewing the serial pace.
The P0–P8 table is a deliverable and acceptance map, not a global execution queue.
Delta P4 and Iceberg P5/P6 do not depend on one another. Their common generic
source, Session, Job, Query and Document interfaces are already merged and are
reused by both implementations.

| Workstream | Concurrent implementation | Integration dependency |
| --- | --- | --- |
| Delta constructor and planning | Finish the current original-P/C ownership and source-derived bounds, including real first errors and retained aliases; then complete the supported Preview/Query P/W bill | Production rows require this work plus the physical reader, actual producer drain and final Required fence |
| Delta physical reads and semantics | Implement the held-member `ExactRangeSource` adapter and checked physical handoff in focused modules; prepare DV/mapping/checkpoint/partition/evolution cases against existing fixtures | Can be implemented and reviewed while constructor/planning work runs; activate only after their combined budgets and actual-source tests pass |
| Iceberg dependencies | Adopt the separately approved inventoried core0.10.1/provider0.12.0 cohort, preserving existing identities and recording shared-feature changes | Independent of Delta PR completion; complete its dependency/source/layout checks before claiming application adoption |
| Iceberg complete capture and rows | Move bounded manifest-list/Manifest capture and official normalization behind the existing table-source interface; implement the executing-TaskContext reader factory and deletes through the existing Query path | Capture can be prepared alongside dependency adoption; actual rows require both and the physical/delete/task-drain gates |
| Semantic and presentation acceptance | Prepare historical-feature reconciliation, independent oracle fixtures and Document tests for both formats | Source implementation can run concurrently; fresh confined/native evidence binds the final integrated artifact |

Keep source ownership separate: Delta and Iceberg use independent worktrees and
branches; shared Host/SDK contracts and generated registration are coordinated
at integration. Publish coherent draft PRs while independent checks and review
run. Merge independent PRs when their own checks and review pass; merge dependent
PRs after their declared prerequisites. No additional owner confirmation is
needed for the already approved local scope and sequential validated merges.

Schedule heavy builds against measured disk/memory headroom; a build queue does
not block independent code, fixtures, documentation or review. Run focused gates
as code changes, the full affected gates at stable PR sources, and the combined
matrix/native workflow at integration. Preserve earlier results under their
actual source/cohort rather than rerunning unchanged work or retagging evidence.
In particular, Iceberg's approved shared compilation features may change Delta
Layouts: final integrated budget qualification must use that actual combined
cohort. Parallel work does not waive prior payment, bounded capture, source
closure, independent review or native acceptance.

### Source-account scope, clarified 2026-10-26

The required P/W bill is the source subdivision of
[ADR-0198](decisions/0198-fund-current-query-source-planning-and-execution.md),
not a bound on every allocation made by DataFusion while a table is present.
It covers native metadata/provider construction, source-owned schema/value/error
storage, explicit SDK source controls, readers/normalizers and all retained aliases.
Existing central Query parsing, ordinary Analyzer/optimizer work, runtime task
bookkeeping and Run evidence retain their engine ownership; native source
payloads must not be relabelled as framework storage to avoid their bill.
Format-specific futures, closure captures and adapter wrappers that own source
work or payloads still need their source-derived P/W payment; only ordinary
opaque engine/runtime bookkeeping uses the existing framework treatment.
The current Query/runtime contract, original account composition, read-only SQL,
exact-plan evidence and actual shutdown/join remain required.

The nine `Required` variants in the historical test-only
`logical_quote.rs` describe its fixed `read_table -> limit` whole logical
allocation experiment. They are not nine additional production source-account
gates, and its incomplete conditional sum is not a P allowance. Apply them by
ownership rather than by the fact that a request occurred inside DataFusion:

| Historical diagnostic family | Current source-integration obligation |
| --- | --- |
| Central constructor/default rule allocation identities | Keep the actual central context and rule identities; do not price their ordinary constructor/rules into native P |
| Actual provider, no logical plan/constraints, raw schema | Authenticate the admitted native provider/configuration and retain original schema/provider payment; arbitrary views/constraints are outside that finite diagnostic profile |
| DF-common/SQL/sqlparser/std artifact | Keep the pinned application graph and real build identity; central SQL parsing is not a native source constructor |
| Std | Price collection requests made by native source construction/readers using the selected source; central engine collection work retains engine ownership |
| BTree node source/field inventory | `DFSchema::check_names` belongs to the central logical experiment, not an additional native source debit |
| Fixed internal table-name parser/formatting | The central `read_table` internal-name conversion belongs to the engine; plugins continue to receive no SQL |
| Optimizer formatting/log sink | Ordinary optimizer formatting and custom tracing retain engine/runtime ownership |
| Recursive protection/stack runtime | Keep the selected engine features and actual runtime cleanup; do not invent a source-memory margin for them |
| Source-owned first error/unwind lifetime | Prepay each reachable native source error/control and preserve its original cause/payment through actual last alias and unwind; ordinary SQL/optimizer errors retain engine ownership |

D6 keeps the Snapshot, reconciled NoStats and original-source lifetime probes
with the shared Worker tests that supply their actual context and allocator.
[Snapshot test inventory](../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)

The ordinary Query integration point already exists: the Worker prepares one
actual Task/runtime, validates its Query pool/account, and lends
`QueryTableRequest` to native provider binding. The native implementation admits
one P from that exact Task before its first source constructor, returns the
provider/guard and a separately paid source-free result owner, and receives fresh
W through the actual execution factory. It neither receives nor parses SQL.
The current test-support probe exercises this path; fixed source bills,
production factory adoption, complete semantic/physical gates and fresh native
acceptance remain unfinished. Production rows stay disabled until those gates
pass. Historical proof bodies and their original incomplete-quote results remain
unchanged.

### 2026-10-26 integration checkpoint — test-support source

At this historical test-support checkpoint the parallel implementations
exercise both formats through the ordinary Host Query path. The factories at
that source remain Delta metadata-only and Iceberg selected-JSON-only. Later
normal Complete metadata source wiring is recorded below; none of these
checkpoints alone enables Rows or completes P4–P8.

| Actual source | Focused result |
| --- | --- |
| `253bb6ba` | Delta native45 pass; later changes in this checkpoint only adjust test imports/oracles |
| `dd688215` | Delta14 Host parents and14 exact fresh children pass; Iceberg native94 pass |
| `a8d11b6e` | Iceberg9 ordinary/held Host tests and3 captured-Document Host tests pass; Delta, Iceberg and five-format Worker all-target strict Clippy pass |

Delta's ordinary8192/automatic-partition configuration now passes six consecutive
SQL Jobs, cancellation/recovery, a real empty physical file with false declared
statistics, source-change refusal/new-Open recovery, and missing nullable fields
from an older physical schema. Its checked input admits the actual original
source under the official zero-copy Local/GlobalLimit nodes; copying/foreign
children still refuse. See the
[format-source record](research/delta-row-source-composition-20261025.md#2026-10-26-actual-combined-caller-results).

Iceberg's actual projected514-row input retains the unchanged500-row Results
window, with the exact ordered prefix and real COUNT(non-null)=384. Original
value/offset/validity aliases retain their paid reader until the final alias is
dropped inside the actual Job after its final source fence. The captured
Document checks build/validate/encode before the existing publication transition;
they do not yet implement production response transfer or retained projection
funding. Failed Query Runs may retain real plan evidence; their tests fetch it
once, verify zero result bytes/appropriate coverage, and acknowledge it.

The first REDs remain under their original sources. The completed source/archive
and cohort checks preserve both vendor inventories, manifests and pins. Full
independent harnesses, stable-PR affected checks, production wiring and fresh
paired/native acceptance remain separate. The next concurrent source packages
are Delta genuine zero-Add tables, Iceberg canonical field-ID renames, and the
shared owner-preserving Document response handoff. Build serialization only
orders heavy compiler use; it does not serialize those implementations.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope decision, this plan and current-document routing | Facts, links, immutable ADR bodies, independent review, diff check | Merged [#693](https://github.com/prisena/prisena/pull/693) |
| P1 | Independent exact-cohort dependency and semantic probes for both formats; historical local feature inventory | Locked tests and strict Clippy; DF55.1/Arrow59.3 graph; real snapshot/deletion/mapping tests; rejected capabilities recorded; application manifests unchanged | Merged [#694](https://github.com/prisena/prisena/pull/694) |
| P2 | Generic directory recognition, bounded descriptor-relative member discovery, truthful table summary and confined source-access proof | Generated contracts; no-follow/traversal/FIFO/overflow/cancellation tests; real spawned confined Worker; all affected automated gates and native smoke | P2a merged in [#695](https://github.com/prisena/prisena/pull/695); P2b–d merged in [#696](https://github.com/prisena/prisena/pull/696) as `3a60446e`; actual table workflows remain P3/P5 gates |
| P3 | Delta bounded log/checkpoint capture, immutable Version evidence, metadata-only generic plugin and development selection | Replay/extent/path/budget/source-change tests; paged Documents and real recordings; native Open/navigation | P3a merged [#698](https://github.com/prisena/prisena/pull/698) as `14099275`, tested source `00168e0e`; P3b-1 merged [#699](https://github.com/prisena/prisena/pull/699) as `15158676`; P3b-2 merged [#700](https://github.com/prisena/prisena/pull/700) as 4f50e993; P3b-3a merged [#701](https://github.com/prisena/prisena/pull/701) as 21975e9b; P3b-3b merged [#702](https://github.com/prisena/prisena/pull/702) as `f78197d5`, native tested source `b753ff93` |
| P4 | Delta snapshot-correct Preview and Query, admitted local detail capabilities | Add/Remove, checkpoints, deletion vectors, mapping, partitions/schema evolution, fresh scans, SQL guard, exact Results/Plan/Profile, cancellation and revision fences; native smoke | Historical P4a [#703](https://github.com/prisena/prisena/pull/703) (`81c8d0be`) and P4b [#704](https://github.com/prisena/prisena/pull/704) (`7f45130f`, verified `871394b9`) retain their source bindings. Finite ordinary Delta implementation and scoped native Preview/SQL/Plan/Profile/refusal/cancel/revision/footer/lifetime workflow pass at f985; exact broader-family coverage and limits are in the current record. The passing feature-matrix composition and final review are recorded above; publication is carried by #738. |
| P5 | Iceberg bounded metadata/manifest capture, immutable Snapshot evidence, metadata-only generic plugin and selection | Snapshot/schema/spec IDs, manifests/entries/statuses, metrics/deletes/path/budget tests; real recordings and native Open/navigation | Historical selected-JSON checks at 984db983/305cd0f5/37454827 remain separate. Finite current-Snapshot Complete capture and JSON compatibility have recorded component/App/closed-Worker bindings and scoped f985 native Open/navigation. Unsupported metadata/codecs/families retain explicit reasons; feature-matrix composition and final review pass; publication is carried by #738. |
| P6 | Iceberg snapshot-correct Preview and Query | Position/equality deletes and sequence rules, field IDs/schema evolution, partitions, repeated scans; exact Results/Plan/Profile, SQL guard, cancellation/revision fences; native smoke | Position/EQ/mixed delete, field-ID evolution and stable Identity implementations retain semantic unit/confined coverage. The finite ordinary f985 native Preview/SQL/Plan/Profile/refusal/cancel/revision workflow passes; GUI does not claim every delete/evolution family. Exact bounds and unobserved cases are recorded; feature-matrix composition and final review pass; publication is carried by #738. |
| P7 | Complete format-owned structure/detail presentation and local feature reconciliation | Each historical local feature classified and tested or explicitly limited; all appearance modes and 400×270; no invented evidence or format branches in shared UI | Bounded actions/CDF declarations and held Parquet footer inspection are implemented. Scoped f985 native footer/data-role navigation, three appearances and measured400×270 pass. Historical CDF rows, table-member Page/Bytes/physical Preview, ORC/Avro child and out-of-profile wide/non-flat families remain explicitly unavailable; feature-matrix composition and final reconciliation/review pass; publication is carried by #738. |
| P8 | Combined selection, full acceptance and documentation closeout | All automated selections; confined/native workflow at recorded commits; Parquet regression; clean diff and explicit remaining limits | Scoped f985 native workflow and compatibility are complete. All122 feature-matrix commands pass by the explicit4d6-prefix60/0bf-tail62 composition and reviewed production/test-only source bridge. Final documentation and independent PR review pass. Publication/merge is carried by #738; the linked PR records its final state. |

## P1 questions and evidence

P2 is split into reviewable prerequisite slices: P2a source-lifetime read-only
extensions and bounded member discovery; P2b declarative directory recognition;
P2c truthful optional file summary; P2d explicit metadata-file/root selection.
P2a's security contract is [ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md).
No table plugin is advertised until its required slices pass.

P3 is split into P3a (complete JSON history from Version 0 and metadata-only
plugin) and P3b (bounded checkpoint capture and replay). P3a refuses missing
JSON history or a latest Version that requires checkpoint decoding, rather
than selecting an older Version. P3 includes both slices; P3b completed its
scoped local acceptance below. Preview and Query are P4. This split changes
delivery order, not approved local scope.

P3b is delivered as three dependent slices: P3b-1 shares the existing bounded
Parquet header protocol and adds zero-tree Compact footer-shape/count preflight;
P3b-2 admits the actual metadata/schema construction and selected Page/codec/
encoding/batch paths; P3b-3 integrates complete checkpoint instances, sidecars,
JSON tails, Version evidence and native acceptance. P3b-3a first implements
the complete pure state path using actual checked physical decoding; P3b-3b
connects native source closure, retained Documents, recordings and native
acceptance. Both are required. P3b-1 is a prerequisite,
not checkpoint-decoding authority. [ADR-0192](decisions/0192-share-bounded-parquet-protocol-primitives.md)
refines the former parser-confinement scope without changing any source pin.


- Archived Delta uses a DF54 provider and an older kernel. Investigate an
  exact published DF55-compatible successor first, with caller-owned,
  mutation-denying storage and snapshot-aware scans. Exercise JSON replay,
  Remove/Add, V1/multipart/V2 checkpoints, DV paths and malformed vectors,
  logical/physical mapping, partition/stat pruning and additive evolution.
  Inventory the historical CDF leaf and local child-file detail separately;
  inspection must distinguish current rows, historical metadata and CDF.
- Archived Iceberg uses an immutable DF54 upstream route. Probe a current
  exact source/provider against the application cohort. Exercise static
  metadata selection, manifest lists/entries, v1/v2, position/equality deletes,
  sequence applicability, field IDs and evolution; classify v3/Puffin/DV,
  non-Parquet data and encryption explicitly before claiming support.
- Compare complete bounded logical results with independent official-reader
  fixtures/oracles where available. A `MemTable` roundtrip or a plain Parquet
  `ListingTable` proves neither format's snapshot semantics.
- New fixtures need deterministic tracked generators or immutable upstream
  provenance and small bounded copies. Preserve canonical Parquet data and
  existing historical reports. Keep spike locks/targets separate.

## Source, evidence and implementation seams

At the P1 baseline, native authority already represented `TableRoot` /
`TableRootWithMetadata`, but bounded member discovery, directory recognition
and explicit metadata selection were missing. P2a separately supplies confined
member discovery; P2b–d implement literal directory-marker hints and an explicit
root-plus-metadata native entry under ADR-0190. The execution ledger records
remaining integrated/native gates; no table adapter is advertised by these
prerequisites. Recognition does not select a Version or Snapshot. Iceberg's
explicit metadata picker binds exactly the user's selection; no arbitrary
lexicographic filename or directory timestamp chooses latest metadata.

Prove member opening/listing in a spawned Seatbelt-confined Worker, including
renamed roots, symlinked intermediates, escapes, special files and concurrent
replacement. Do not broaden the profile to all files to make a probe pass.
Retain the exact member descriptor/witness for admitted evidence; whole-table
Revision checks need positive and negative metadata observations and selected
Version/Snapshot identity, not directory mtime alone. Bound before allocation,
collection and decompression, with cancellation and deadlines throughout.

P2c makes the common Overview file size and source modification time optional
omitted facts, with Rust-generated schemas and validators. Known ordinary-file
facts keep their JSON form; unknown facts are omitted from File/Run tooltips.
Tables can state measured captured-metadata bytes and declared active-data
bytes as separate, provenance-bearing facts; neither is a fabricated
single-file size. Session opening time remains a separate publication fact.

Each table leaf owns its format semantics. Each adapter owns its Document,
Session and provider handoff through `prisena-plugin-sdk`; no second executor
or Run renderer is needed. The Worker graph gate currently forbids depending
on another declared format's leaf. Review any narrow table-container reuse
(for example checked Avro manifests) explicitly, retaining plugin-crate and
Host engine isolation. Do not bypass that gate with hidden duplicate decoders.

Open admits a complete capture within stated source, decoded, retained,
entry-count, depth, string and deadline bounds, or fails. Retained projections
perform no I/O. Paged deferred Documents and lazy Outline listings use current
generic limits. Preview stops incrementally at row/cell/payload limits; Query
reserves working memory, uses fresh source-backed scans, drains readers and
checks the frozen Revision before publishing. Feature/protocol refusal must
remain distinguishable from source changes, cancellation and budget refusal.

## Production parser admission after P1

The exact-source preparation audit identified gates beyond P1's compatibility
and logical-row tests. They are required work, not evidence of implemented
application hardening:

- Delta: preflight short inline and sparse/high-index DVs before decoding or
  mask allocation; bound complete external DV objects, roaring structure and
  row indices. Checkpoint/sidecar Parquet needs structural footer/count and
  compressed/decoded Page/value gates before standard readers allocate.
  Source-byte limits and Arrow batch size alone do not establish these bounds.
- Iceberg: preflight metadata and embedded schema JSON before expansion, and
  fully decode/preflight OCF structural records before official Manifest
  collection. The exact Apache Avro route has an empty zstd-level metadata
  indexing hazard and schema-driven Fixed/collection allocations. Its global
  512 MiB guard is not a per-Job aggregate budget. Existing Avro `inspect`
  seeks past payloads and cannot by itself prove datum admission.
- Freeze the exact bytes that passed preflight. Every provider path, including
  sidecars, deletes and CDF, must stay inside the admitted finite source
  inventory. Delta's direct presigned-URL branches require explicit refusal;
  a custom ObjectStore alone is insufficient. Prove Query-specific engine
  settings and actual blocking/delete-task drain; Open settings, LIMIT and
  dropping a future do not prove those properties.
- Reuse of checked syntax or physical-file detail needs an explicit narrow
  shared seam and source policy. Keep format semantics and UI in each plugin;
  no hidden cross-plugin dependency, duplicate private decoder or V1 action
  tree. CDF and child-file inspection remain P4/P7 reconciliation work.

A bounded JSON-only metadata slice or restricted codec/feature subset may land
as an intermediate stage. Name its exact refusals and remaining gates; it does
not complete either read-only plugin. Adopted sources, hardening patches and
concrete resource ceilings need their own reviewed implementation and evidence.

## Verification and merge discipline

Every implementation PR follows the [repository matrix](../AGENTS.md#verification-matrix)
and [native checklist](LOCAL_ACCEPTANCE.md), with exact commands/results,
tested source commit and limitations. The repository has no CI: an empty check
list proves nothing. Run format, locked workspace unit tests and strict
Clippy; Bun tests/build; generated wire/plugin/mark checks; import/selection
and engine-free Host/Worker gates as affected. Recheck the inventoried ORC/Avro
source gates if their handoffs change.

Changes to Host/runtime/protocol additionally run ignored spawned-Worker unit
tests and native GUI acceptance. Real Worker recordings support Browser Mock
visual checks only. Check light/dark/system, minimum window, source mutation,
Open Latest, read-only SQL refusal, held-Query cancel/recovery, Session close
and Worker loss/retry. Record exact expected fixture rows and aggregates.

Read the complete diff and obtain an independent review. Resolve actionable
findings, then merge using the verified head SHA and confirm resulting main
before starting a dependent slice. Never merge an unverified implementation
or mark this goal complete while a required native gate remains outstanding.

## Execution ledger

- P0 began from clean `main` at `0af5bbfc` on 2026-10-22. No open PR targets
  this work. The owner explicitly selected local read-only development scope
  and authorized sequential merges after verification and review.
- Initial source audit found the P2 recognition/listing/Overview gaps above.
  Historical Delta and Iceberg engine cohorts are incompatible with today's
  application. Candidate upstream compatibility is still a probe requirement,
  not an admitted application dependency. No implementation or new native
  acceptance is claimed by P0.
- P0 merged as `826892e0` in [#693](https://github.com/prisena/prisena/pull/693).
  Local links and diff checks passed; ADR-0155's original body was compared
  byte-for-byte. Independent review found missing decision-index routes,
  corrected before merge. P1 starts from this verified main commit.
- A disposable forked-process mechanism probe on 2026-10-22 applied the exact
  current local Worker Seatbelt profile, without source extensions. Delivered
  file `pread`, directory `fstat` and both Python and libc descriptor-based
  listing succeeded. Direct and nested member `openat` failed with `EPERM`;
  no-follow symlink opening failed with `ELOOP`. Unrelated path reads remained
  denied and the separate allowed scratch control succeeded. This identifies
  a P2 containment prerequisite; it is not Host/Worker or native acceptance.
- P1 adds isolated [Delta](../spikes/delta-plugin-reintroduction/README.md) and
  [Iceberg](../spikes/iceberg-plugin-reintroduction/README.md) probes. Delta
  uses published `deltalake`/core 1.1.2 and published kernel packages, without
  Git dependencies. Iceberg uses the official integration's new
  `apache/datafusion-iceberg` repository at immutable `b641e5eb`, with its
  matching official core at `5b82ab99`. This is compatibility evidence only;
  application adoption and any Rust-floor change require a dependency ADR.
- Both independent locks preserve DataFusion 55.1.0 / Arrow and Parquet
  59.3.0. Standalone checkers verify Delta's 47 shared package identities and
  three exact new protobuf helpers, and Iceberg's 46 engine packages plus its
  two immutable Git identities. Application `Cargo.toml` and `Cargo.lock`
  remain byte-identical to P0's merged revision.
- Delta's 13 locked tests pass: real Remove/Add/DV rows and `COUNT(*) = 8`,
  name/id/nested mapping, schema evolution, partition/stat pruning, V1 and
  V2/sidecar checkpoints, protocol/catalog/foreign-DV refusals and write
  denial. Its 66 immutable fixture payloads total 133,757 bytes, with complete
  file-set, length/hash and no-symlink checks. Independent physical decoding
  established V1's exact values `[0,0,1,2,3,4,5,6,7,8,9]`; the provider returns
  that complete vector (11 rows, sum 45). The V2 fixture returns sum 990.
- Iceberg's seven locked tests pass: v1/v2, explicit historical and empty
  Snapshots, field-ID rename, position/equality deletes, projection/filter/limit
  and partition evolution with sequence/partition association. The generated
  deletion fixture returns exactly `(1,east)` and `(4,west)` through a
  caller-filled frozen storage inventory. Unknown reads, every mutation
  method and deserialized authority fail; no default backend participates.
- Independent review found incomplete Delta fixture-set validation and
  post-read fixture bounds, corrected before merge. The complete selected
  inputs and shared engine identities are now checked. Historical local
  feature inventories explicitly retain CDF/detail and broader malformed-input
  work for P4/P7. These probes establish neither application source/budget
  enforcement nor a confined Worker, generic UI or independent-oracle pass.
- P1 final verification passes for both independent workspaces: rustfmt,
  locked tests (20 total), all-target warnings-denied Clippy, cohort checkers,
  local links and diff checks. Independent review confirms the corrected
  complete fixture inputs and evidence claims, with no remaining actionable
  findings. macOS emitted the existing large-test-binary compact-unwind linker
  notice; Delta also reports a transitive `proc-macro-error2` future
  incompatibility. Both linked test suites execute successfully. Neither
  notice is suppressed or treated as native acceptance.
- P1 merged as `e6b6a681` in [#694](https://github.com/prisena/prisena/pull/694).
  P2a starts from that verified main revision.
- A second disposable confined-process probe on 2026-10-22 issued the exact
  read-only source-root extension of ADR-0189. Member/nested reads and listing
  succeeded only after consumption; raw write/create/truncate/rename/delete
  and outside-root reads were denied. Final release denied new member opens;
  previously opened descriptors still supported `pread`. The scratch control,
  unchanged-source audit, child timeout/output bounds and reaping passed.
  This is mechanism evidence only, not production source-decode, supervision
  or native GUI acceptance.
- P2a adds ADR-0189's coupled Host grant preparation, source-lifetime read-only
  extension, redacted native protobuf and complete bounded member discovery.
  The ordinary runtime suite passes 133 tests (five ignored), including eight
  new boundary/failure regressions; core/contract/Host targeted suites pass
  214/46/68 tests. Workspace tests pass 1,104 tests, with 24 ignored.
- The ignored production runtime mechanism proof passes 37 checks in a real
  re-executed confined child. It uses the production descriptor inbox/source
  decoder, independent Rust directory listing and member helpers; its parent
  issues fixture tokens directly, so it proves neither Host startup/admission
  nor table semantics. Checkpoints, capacity limits, missing-versus-denied,
  FIFO/symlink/traversal, raw OS write/outside denial, overlapping grants,
  explicit release and final Drop are covered. In the post-issue moved-root
  case, source installation succeeds and member opening returns
  `SourceChanged`; replacement bytes are never delivered.
- Frontend build, 11 selected-bundle flavors, 2,367 Bun tests, plugin/mark
  generation and engine-free Host graph checks pass. The first sandboxed Bun
  run could not reach the existing Icon Composer `actool` service; rerunning
  with native test access passes the full suite. Application dependencies and
  the root lock remain unchanged. Final Rust/Worker/native gates remain
  pending until recorded below.
- P2a final automated checks pass: workspace rustfmt and warnings-denied
  all-target Clippy, regenerated/current 96 wire schemas and both generated
  TypeScript outputs, all Worker feature/library/catalog combinations, and a
  fresh default Worker build. All six ignored spawned-Worker tests pass under
  real confinement, covering Open/Preview/Query, Generate, timings/diagnostics,
  Worker loss/retry, shutdown and cleanup. The final runtime rerun passes
  133 ordinary tests plus the 37-check confined proof. Native GUI regression
  remains pending. Existing macOS compact-unwind linker notices are retained.
  The sandboxed Worker gate was blocked only by its existing Generate token
  issuer; the complete rerun with native access passed. A permission-literal
  Clippy finding in the new test was corrected before the final pass.
- P2a implementation is `bf6ae6c4`, published in draft
  [#695](https://github.com/prisena/prisena/pull/695). A clean standard
  `bun run app:build --debug` produced a paired debug Host / optimized Worker
  bundle from that commit. All six spawned tests also pass against the actual
  bundled Worker, and the optimized runtime mechanism proof passes all
  37 checks. These strengthen backend evidence; they do not replace GUI
  acceptance. The computer-use tool reports the Mac locked and unable to
  unlock automatically, so GUI regression and merge remain pending the owner's
  manual unlock. Independent P2b–d preparation continues in a separate managed
  worktree from verified P1 main, keeping the P2a acceptance source clean.

- P2a native source/runtime smoke completed on 2026-10-22 after manual unlock,
  using the paired app built from `bf6ae6c4` (Host/Worker hashes and actual startup
  build `812d712eb4f20b37` recorded). [The native record](research/table-source-native-acceptance-20261022.md)
  covers real Open/Preview/structure/Bytes, exact Query Results/Plan/Profile,
  read-only refusal, cancel/recovery, source-change fences and fresh Open Latest,
  Worker epoch loss/Retry/Reopen, Generate/output Open/cancel and FD/quit cleanup.
  The first unsuccessful Generate-cancel attempt is distinguished from the later
  canceled unpublished task. Retained Bytes are distinguished from a newly
  refused unheld window. No full historical GUI matrix or table-plugin support
  is claimed. Minimum native size was not achieved; P2a has no visual change
  and P7 keeps the real formats' minimum-window gate. This closes #695's
  affected native gate; final evidence review and exact-head merge follow.

- The following P2b–d evidence was recorded on pre-rebase implementation
  `8763232d` from P1 main. Its test counts do not verify the combined tree.

- P2b–d preparation from P1 main adds source-v10 directory marker recognition,
  optional omitted file facts and explicit root/metadata selection under
  ADR-0190. Synthetic declarations exercise the generic path; no Delta/Iceberg
  plugin or native table acceptance is claimed. Final integrated checks,
  independent reviews and native acceptance remain pending.

- P2b independent review found that a remote-only same-format rule could veto
  local recognition. Local evaluation now filters every rule by its own local
  Open authority before probing. Differing-rule symlink/FIFO regressions pass;
  Host tests pass 74 tests (four existing ignored) and all-target strict Clippy.
  Generator tests pass 13 tests / 248 assertions, import-boundary tests pass
  18 tests, and plugin/mark generation plus engine-free Host graph gates pass.
- P2c independent review found no remaining issue in omission/non-null/known-zero
  facts, file producers, File/Run summaries, binding reuse or opening clocks.
  Documentation review corrected baseline/current wording and checked 452 local
  file links. P2d source cleanup and combined final/native gates remain pending.

- P2d independent review corrected direct Explorer target-shape validation and
  unified pre-dispatch source cancellation across chooser, Workspace, Open
  Latest and published-output acquisition. New source commands use a live
  native Window/existing-owner lookup under one registry lock. Review confirmed
  bounded early-cancel/overflow/unique-ID semantics and found no remaining
  source issue. This is a narrow source-entry repair, not global Window repair.
- P2b–d ordinary verification passes: model/contract/Host/core/schema suites
  total 402 passed / four ignored; Tauri lib 127 passed / four ignored; strict
  all-target Clippy for these packages; 2,385 Bun tests; frontend build and
  11 selections. The full Bun run first exposed an old Retry fixture with no
  discovery Entry; adding the actual file Entry preserved its original reason
  and the full rerun passed. Full post-integration workspace/Worker/spawned
  checks, visual/native acceptance and merge remain pending. No actual table
  plugin or completed read-only format is claimed by these prerequisites.

- P2a merged as `a0a57593` in [#695](https://github.com/prisena/prisena/pull/695),
  preserving the verified `2e84580f` source tree and its completed affected
  native smoke. P2b–d draft [#696](https://github.com/prisena/prisena/pull/696)
  now uses that main as its integration base. The historical results above
  remain bound to their original implementations; combined automated and
  native acceptance must be recorded at the rebased implementation before
  this draft can merge.

- The pre-rebase P2b–d implementation was `8763232d`, published as draft
  [#696](https://github.com/prisena/prisena/pull/696) from verified P1 main;
  documentation commit `432595a9` recorded its remaining gates. Its generated-
  wire check confirmed all 98 schemas and both TypeScript outputs current;
  whole-workspace rustfmt and local link/diff checks passed. It initially
  awaited #695's separate native gate and verified-main integration. Those
  P2a prerequisites are now complete; combined Rust/Worker/native acceptance
  for the rebased P2b–d implementation remains pending. Source/fixture review
  corrections were included in the original implementation commit.


- P2b–d integrated against verified P2a main `a0a57593`. Frontend verification
  at `848edb02` passes 2,385 Bun tests, build, all 11 selections and the
  plugin/mark/import/Host graph gates. The subsequent independently reviewed
  Rust-only consumer fix `b4df8408` reads ordinary-file facts from retained
  source evidence and updates two known-file `file_size: Some(real_bytes)`
  assertions; it changes no frontend or generated wire inputs. At that combined
  implementation, workspace tests
  pass 1,132 with 24 ignored, strict all-target Clippy/rustfmt pass, and all
  98 schemas plus both generated TypeScript outputs are current.
- The combined complete Worker gate first stopped at its disk guard (code 75).
  Only this task's completed test executables (8.4 GiB) were cleaned, then the
  entire gate restarted and passed with code zero. Fresh Worker build, all
  six ignored spawned-Worker tests and the 37-check confined runtime proof
  also pass. Existing compact-unwind linker and frontend large-chunk notices
  remain documented; neither interrupted work nor mechanism evidence is
  relabeled as a GUI pass.
- [The P2b–d native record](research/table-directory-native-acceptance-20261022.md)
  binds the paired app to `b4df8408`, actual startup build `31e1ee56e4920128`
  and executable/fixture hashes. Native chooser cancellation left no Opening
  or Worker; Open/known-file summary/first Preview, exact aggregate
  Results/Plan/Profile, valid DDL refusal, real Query cancel/recovery, Workspace
  file entry, fresh Open Latest, source-change Query refusal and restored
  source recovery, plus published nation output Open, were observed. Browser
  System/Light/Dark screenshots use actual 400×270 viewports. The native idle
  Worker loss/Retry/Reopen returned Ready at the observed epoch-2 identity,
  then nation Query returned 25 / ALGERIA. After all 13 test tabs closed, the
  live restarted Worker had no fixture FD paths; native Quit ended Host and
  Worker with a clean capture-command exit. Initial epoch-1 observation,
  fresh Preview/Bytes mutation, Generate cancel and native minimum-window
  acceptance are not claimed in this run; the earlier P2a record stays
  separate. No directory plugin exists yet, so P3/P5 retain the actual
  directory/two-picker format workflow gates. Independent evidence review
  confirmed the hashes, counts, links and these scope limits with no remaining
  actionable finding. Exact-head merge remains before this prerequisite closes.

- P2b–d merged as `3a60446e0b74320ddb96042774b94715621af308` in
  [#696](https://github.com/prisena/prisena/pull/696). Its tree matches the
  reviewed `db0ed24b` publication head; the preceding implementation-bound
  automated and native records remain intact. These generic prerequisites
  establish no Delta/Iceberg adapter or real directory-plugin acceptance.

- An independent shared-JSON prerequisite under
  [ADR-0191](decisions/0191-share-bounded-json-allocation-admission.md) extracts
  `prisena-json` from Avro's lexical schema preflight. Avro is its first
  application caller; Delta/Iceberg metadata/semantic expansion and Iceberg
  complete manifest/list datum admission remain separate implementation gates.
  This parser slice started from verified `a0a57593` and is now rebased onto
  verified `3a60446e`, including merged directory-selection prerequisites.
  Its 14 shared-JSON unit tests and strict Clippy passed before this rebase;
  combined Avro/application verification and affected native acceptance were
  still pending at that point. This preparation added no table plugin or
  provider adoption; the subsequent scoped verification is recorded below.

- The shared-JSON implementation `a84630bb` passes the integrated locked
  workspace suite (1,148 passed, 24 ignored), including 14 JSON and two Avro
  wrapper regressions, workspace rustfmt/strict all-target Clippy, 98 schemas
  and both generated outputs. Checked Avro source verification and its
  independent locked 26-test harness pass. The JSON normal graph has no
  production dependencies. All four affected Avro Worker feature modes pass
  tests and strict Clippy; this is not the full 18-combination Worker gate.
  Frontend verification passes 2,385 Bun tests, build, 11 selections and the
  plugin/mark/import/engine-free Host gates.
- [The scoped JSON native record](research/json-admission-native-acceptance-20261022.md)
  binds that source to actual paired executable hashes and `avro-development`.
  Native valid Avro Open/rows/Query, escaped duplicate-key refusal before
  Session publication, valid recovery without manual Retry, Parquet control,
  same-live-Worker fixture FD release and native quit pass. The first wrong
  File-menu entry is explicitly excluded from parser evidence. Startup build
  `31e1ee56e4920128` repeats the P2 identity and is not treated as a unique
  commit hash. No full historical/loss/cancel/source-change/appearance matrix,
  table plugin or Delta/Iceberg semantic admission is claimed. Independent
  evidence review confirmed the counts, hashes, fixture transformation and
  scope with no remaining actionable finding; exact-head merge remains.


### P3a — complete JSON metadata plugin

- Implementation source `00168e0ede9dad376177314add103647600fc605` adds the
  local `delta` declaration/selection, pure bounded JSON 0..V replay and
  paged generic Documents. `prisena-plugin-sdk::local_table` freezes exact
  input bytes/member descriptors; discovery is rechecked at Open publication,
  required inputs define the fixed Version. The adapter seals independent
  source/semantic retention once and retains no Open Job runtime.
- The leaf admits metadata after shared lexical preflight, including complete
  history, Add/Remove compound DV identities, schema/mapping/partition
  declarations and retained source JSON. Missing history and
  checkpoint-dependent Versions fail explicitly. No data/DV/CDF payload,
  checkpoint decoder, Preview or Query is admitted. P3b and P4 are still
  required; this is not completion of P3 or the migration.
- The actual DataFusion graph unifies serde_json IndexMap storage. Immutable
  admitted JSON wrappers and independent layout/allocation regressions cover
  both this graph and default BTreeMap storage. SDK independent review found
  and fixed missing listing scratch accounting and reuse of a cached final
  retained counter; focused tests cover the fixes.
- Locked workspace tests pass 1201/24 ignored, strict Clippy/rustfmt and wire
  checks pass. All 22 Worker modes pass; six spawned Worker tests and the
  confined mechanism's 37 checks pass. The frontend has 2390 passing tests,
  build and 13 selected bundles plus generated/import/mark/Host gates. Real
  Worker recording contributes 12 retained projections, no rows or Query.
- [Native acceptance](research/delta-json-native-acceptance-20261022.md) binds
  the paired executable hashes to that source. Directory chooser/Explorer
  Open, generic pages/raw windows, stable Revision across independent Opens,
  old-Version retention versus explicit latest acquisition, missing history,
  escaped duplicate JSON and checkpoint-required refusal pass. Parquet count
  remains 6000; retained Run ownership, zero fixture FDs after close and full
  process shutdown pass. Native appearance modes and browser 400×270 were
  inspected; no native minimum-frame claim is made.
- Independent Standards review has zero hard violations/two non-blocking
  maintainability suggestions; Spec review has no actionable finding. Default
  Parquet selection and existing external dependency/source identities remain
  unchanged.


### P3b-1 — shared bounded Parquet protocol prerequisite

- [#699](https://github.com/prisena/prisena/pull/699) starts from verified
  `14099275`. ADR-0192 shares the existing bounded Page-header protocol in
  `prisena-parquet-admission`; Parquet retains the private field recorder and
  all original recorder tests. The root lock adds only this path package and
  caller edge; external versions and source identities remain unchanged.
- A separate zero-tree Compact footer walk checks known Parquet 59.3 wire
  shapes, required/union fields, count/length/depth/work limits, integer widths,
  duplicate IDs, text UTF-8 and interruption. Independent tests cover every
  exact/one-smaller limit and scanner allocations. Review found and fixed
  collection Boolean zero acceptance, empty List/Set types and extended sizes.
- This enables no upstream untrusted metadata constructor or checkpoint/row
  decoder. Complete schema expansion, unknown-extension interpretation, Page/
  codec/level/dictionary/Arrow admission and complete checkpoint recipes remain
  P3b-2/P3b-3. The source audit and crate guide state these boundaries.
- Native Parquet regression at `9b7bbb85` passes real Open/Preview, a Data Page
  V2's exact header field-to-byte selection, decompressed/physical entries,
  Query 6000 with four plans/255 observations, source-change refusal and fresh
  Revision recovery. Retained Runs hold two source FDs after File close; all
  Tab close releases them on the same live Worker, then native Quit ends both
  processes. [The acceptance record](research/parquet-protocol-native-acceptance-20261022.md)
  binds executable hashes and exact scope; no new native minimum-frame or
  checkpoint acceptance is claimed.
- `04ed32d6` changes only an existing Avro test helper: a real Query can
  reorder its dictionary while retaining correct symbols, so comparing raw
  keys to Avro ordinals was a false failure. A deterministic full-record
  permutation test reproduces it; symbol lookup and wrong/null-symbol checks
  pass, as do 100 independent cross-batch Query processes. Production behavior
  is identical to the natively tested source. Independent Standards/Spec
  incremental review finds no actionable issue.
- Complete workspace verification passes 1229 tests/24 ignored, strict Clippy,
  rustfmt and wire generation (98 schemas/two outputs). The helper has 28
  tests. Frontend verification passes 2390 Bun tests, build, 13 selected bundles
  and generation/import/Host gates. All 22 Worker selections pass tests and
  strict Clippy, including the Avro assertion regressions in their feature
  modes. Both independent review axes have no remaining actionable finding;
  exact-head merge remains pending at this ledger entry.

- P3b-1 merged as `15158676dc5c9c1870d91eb13dd81bdf6bd18694` in
  [#699](https://github.com/prisena/prisena/pull/699); its tree matches the
  reviewed `5c1f7d08` publication head. P3b-2 begins from that verified main.

### P3b-2 — checked physical Parquet helper

- Extends the same crate behind explicit `physical`; the default Header/footer
  surface stays lightweight. Published Parquet/Arrow 59.3, bytes/CRC and Snappy
  dependencies already exist in the root lock; only dependency edges change.
  No experimental feature, new Variant dependency or source patch is selected.
- Strict two-pass footer capture, flattened schema/path/extent proof and
  constructor reservations precede metadata construction. Selected complete
  Page payloads, levels, dictionary indices/expansion and cross-column
  Map/Struct coherence precede public checked-Page-to-Arrow handoff.
- This is a pure memory helper with unit acceptance, not a Delta Open route.
  Checkpoint instance/sidecar closure, replay, Version identity and actual native
  checkpoint acceptance remain P3b-3; table Preview/Query remain P4/P6.
- Initial joint tests found and fixed the historical absent dictionary-offset
  layout, while explicitly selecting the intended PLAIN fallback in V2 writer
  fixtures. Preparation now shares one cumulative work budget. The helper has
  70 passing tests and strict Clippy with `physical`; the 13/5/7-row immutable
  checkpoint/sidecar samples match the trusted reader. Default mode has 28
  passing tests/Clippy. Independent decoder source audit found no actionable
  issue; its suggested 512-column dictionary allocation stress test passes.
  Initial Standards and Spec reviews each found the same decoded-byte counter
  mismatch: Page headers were omitted. The implementation now counts every
  consumed header with decoded payloads before allocation; single-page,
  dictionary/multi-page and cross-Row-Group exact/one-smaller regressions pass.
  Standards and Spec rechecks each have zero remaining actionable findings.
- Final implementation source `5a1986f7d8bfc2ca4f7090e86fcff4ff2c2baecf`
  in [#700](https://github.com/prisena/prisena/pull/700) passes Rust format,
  1,271 workspace tests (24 ignored) and strict workspace Clippy with
  `--features prisena-parquet-admission/physical`. Workspace feature unification
  exposed one empty-array assertion inference ambiguity; using `is_empty()`
  preserves the regression and the complete rerun passes. Wire remains at
  98 current schemas and two matching generated outputs.
- The complete Worker gate passes all 22 feature selections and their strict
  Clippy checks, SDK/native-plugin/isolated-writer modes and graph gates.
  Frontend verification passes 2,390 Bun tests, build, all 13 selection bundles,
  plugin/mark generation, import-boundary tests and the engine-free Host gate.
  Icon compilation requires the native Xcode service outside the filesystem
  sandbox; the complete frontend rerun in that environment passes. All 661
  external Cargo package/version/source/checksum identities are unchanged.
- No application selection enables this optional physical helper, and no new
  native checkpoint acceptance is claimed. P3b-3 must integrate and natively
  verify the complete checkpoint/sidecar/JSON-tail recipe before P3 is complete.


### P3b-3a — complete pure checkpoint state path

- Begins from verified merged main 4f50e993 in #700; the merge tree equals
  independently reviewed publication head d846621d. Adds an explicit optional
  Delta checkpoint entry with actual checked physical reading, no fake decoder.
- Complete classic/multipart/V2 JSON/Parquet recipes and exact sidecars feed
  shared typed action constructors and one state reducer, followed by the exact
  JSON tail. Origins distinguish base state from real historical commits.
  Native Open at this historical checkpoint remains on its JSON-only entry.
- Physical and semantic allocations share one stack ledger through RAII permits
  and a current-control batch callback. Source members are counted once, all
  661 external Cargo package/version/source/checksum identities stay unchanged.
- Integration tests exposed the standard all-null CDC schema column and a
  noncanonical List name in generated fixtures. The former is recognized while
  real CDC state rows still refuse; the fixture now uses the admitted element
  name without relaxing production physical checks.
- Independent semantic audit found path uniqueness, signed transaction values,
  required-field/presence, domain and per-commit uniqueness gaps. All six
  groups are fixed and independently rechecked with zero remaining findings;
  signed transactions and missing required fields also have actual Parquet
  regressions. The complete checkpoint suite passes 119 unit tests plus one
  doc test in both isolated/default and preserve_order JSON-map graphs, with
  strict Clippy. Real 13/5/7-row checkpoint/sidecar state and all generated
  topologies pass. Default/native-plugin and helper component checks pass.
- Final implementation source a8babc313a547991580bd906d18c7d91e9f514db
  in [#701](https://github.com/prisena/prisena/pull/701) improves required-field
  diagnostics with static field names and zero-allocation/real Parquet NULL
  regressions. Its focused suite passes 120 unit tests/one doc test and strict
  Clippy; the full affected workspace rerun passes 1366 tests/24 ignored,
  rustfmt, strict Clippy and wire generation (98 schemas/two outputs).
  The preceding semantic source passes all 22 Worker selections with strict
  Clippy and SDK/native/writer/graph gates; frontend checks pass 2390 Bun tests,
  build, 13 selections and generated/import/Host checks. Both independent
  Standards and Spec rechecks have zero remaining actionable findings.
- [The scoped native JSON regression](research/delta-checkpoint-leaf-native-json-regression-20261022.md)
  binds a8babc31 and paired executable hashes. Real JSON pages/raw windows,
  duplicate/missing-field/checkpoint-required refusals, retained old Version,
  explicit latest selection, missing-source refusal and restored Retry pass.
  Parquet Preview/count 6000/Plan/Profile pass. Completed Run ownership,
  zero source FDs on both live Workers after Tab close and observed full native
  shutdown pass. This is not native checkpoint acceptance; P3b-3b and
  P4/P5/P6/P7/P8 remain required.


- P3b-3a merged as `21975e9b0fbf6539cf689f560d0a7f5bc243ee7f` in
  [#701](https://github.com/prisena/prisena/pull/701); its tree matches reviewed
  publication head aa9414be. The primary checkout fast-forwarded to that main.

### P3b-3b — native checkpoint integration

- Begins from verified 21975e9b. Connect the same checked leaf to native Open,
  exact Root/Part/Sidecar capture, complete recipe Revision and final SDK fence.
  Preserve the one 64 MiB semantic reservation and separate input/Document
  scratch lifetimes within the existing transient ceiling.
- Add generic checkpoint/member/retained-state and full decoded-value pages.
  [ADR-0193](decisions/0193-allow-retained-byte-window-projections.md) permits
  captured member Bytes to use declared retained projections with the same
  fixed grid/coherence/epoch rules as live windows.
- Generic transport/Workbench checks pass 66 tests and TypeScript check;
  SDK focused checks pass 17. Native Delta component checks pass 22 tests,
  including original control-character JSON Bytes fallback; its strict Clippy
  passes. The Delta-only Worker suite passes 43 tests/10 ignored, including
  real topology/empty-tail/member/byte/source/limit/conformance cases; strict
  Clippy passes. One old metadata-column assertion and one missing-sidecar
  source-error expectation were corrected to the actual new shape/category.
- A writer-only helper creates/verifies the intentional five-file
  test-data/delta-checkpoint-v2 source: C8 JSON root, actual Parquet sidecar
  and JSON9, with two real data files. The actual Worker records 45 retained
  projections for nine Functions, zero rows and no Query. Six Bun recording
  regressions validate every response, exact original text/bytes, state and
  provenance. Extra source/resource review found no actionable issue before
  the bounded original-text fallback refinement.
- Complete checks at `b753ff93` pass 1384 locked Rust tests/24 ignored,
  rustfmt, strict all-target Clippy, 98 wire schemas/two outputs, all 22
  Worker modes and their strict/dependency/SDK/native/writer gates, 2395
  Bun tests, build, 13 frontend selections and plugin/mark/import/Host gates.
  All 661 external package identities remain unchanged.

- Initial independent Standards review at 4cfebc01 found two P2 evidence/
  identity issues and one P3 guide mismatch; Spec review found one P2 null/
  string distinction issue. Corrections mark decoded/escaped value Code as
  decoder-native, preserve explicit source value types, and mint canonical
  decimal log identities. Unsafe numeric private identities refuse; safe old
  numeric requests remain compatible. A real Bun parser/stringifier roundtrip
  above the safe-integer bound then successfully requests actual retained
  original JSON and Bytes through the Host.
- The corrected native component passes 27 tests; Delta-only Worker passes
  43 tests/11 ignored, and the explicit Bun interoperability gate passes.
  Real Worker projections were re-recorded, and all 72 affected frontend/
  recording checks pass. Independent Standards/Spec implementation rechecks
  have zero remaining findings.
- [Native checkpoint acceptance](research/delta-checkpoint-native-acceptance-20261022.md)
  binds b753ff93 and paired hashes: V2 JSON root with checked Parquet sidecar,
  retained state/Bytes, exact large log identity, typed null values, immutable
  old Version/Open Latest, missing/damaged member refusal/recovery, JSON-only
  regression and Parquet Preview/count 6000/Plan/Profile. Both live Workers
  release all test-source descriptors after the last owner closes, and native
  Quit ends Host and Workers. Browser System/Light/Dark/400×270 remains
  presentation evidence. The separately confined Worker additionally opens
  V2 Parquet; the unconfigured opt-in pressure probe is disclosed separately.
  P3 is locally accepted; P4/P5/P6/P7/P8 remain required.


- P3b-3b merged as f78197d5dbe8de6134ea851e1616227840b71e86 in
  [#702](https://github.com/prisena/prisena/pull/702); its tree equals final
  publication head 5a9327c6. The primary checkout updated from the clean tested
  implementation to the clean squash merge after checking documentation-only
  differences.

### P4a — excluded provider read-context source proof

- Begin from verified f78197d5. The complete published core 1.1.2 archive is
  inventoried under third_party/deltalake-core, with seven modified files and
  one new API module. Only the independent checks workspace selects it.
  [ADR-0194](decisions/0194-inventory-delta-provider-read-context-source.md)
  separates this source choice from later application adoption and Rust-floor
  decisions.
- Actual scan Sessions reach metadata-engine and reader hooks; direct DV
  physical footers have a separate hook, and selected DV descriptors are
  admitted before conversion. Full selected Add URLs reach a required
  admission callback before query/fragment information can be lost. Checked
  pruning errors propagate. Serde loses authority but retains required intent;
  checked COUNT cannot fold unverified Add counts.
- Preserve actual DeltaScanExec and default caller semantics. Trusted
  delegation and explicit owner/started-task probes establish their recorded
  scopes only. Production checked handlers, streaming Page/Arrow and DV
  preflight, finite descriptor closure, full producer drain, Preview/SQL and
  native integration remain later P4 slices. P5/P6/P7/P8 remain required.
- Source/cohort verifiers pass: complete 4036-file published inventory and
  exact patch; all 433 other P1 registry identities are unchanged and 47
  shared engine packages still match the application. The eight-file source
  patch passes locked offline library compilation. At clean 2d9026e7, 31
  actual-provider tests (nine baseline/22 new), strict all-target harness
  Clippy, harness/source fmt and diff checks pass. Independent Standards and
  Spec source reviews each have zero remaining findings.
- The [proof record](research/delta-provider-read-context-proof-20261022.md)
  separates trusted routing from production admission. It records exact
  Session/reader/plan behavior, cold metadata replay, complete URL/serde/write
  refusal, malformed COUNT and actual owner/started-task cleanup. A P2
  selection-resolver owner gap found in an extra API audit is fixed and covered
  by a parked-pool regression. An independently decoded physical/default
  reference corrects the original V9 test assumption to 44 rows/IDs1..44;
  cooperative cancellation and Tokio abort are both accepted terminal paths.
  Untouched upstream compiler/linker notices and initial failed assumptions
  are disclosed. Final documentation rechecks precede publication.

### P4b — owned checked-data handoff

- [PR #704](https://github.com/prisena/prisena/pull/704) begins from verified
  81c8d0be. The shared physical helper adds an owned captured-source scan over
  the same checked Page/RowGroups path; each retained batch has a prior lease
  and a verified file-order physical position. The SDK direct batch source
  shares the existing blocking producer/drain and original working reservation.
- The excluded official provider selects the checked FileSource without a stock
  fallback. Its complete Delta plan validates the actual execution Session,
  runtime, pool and settings before child work. Closing the current Query scope
  atomically closes new source registration before draining producers.
- At clean 871394b9 the excluded checked-data suite passes 48 cases, including
  real DV rows across five Row Groups, filter-before-limit, fresh scans, scalar
  mapping/evolution and explicit refusal paths. The baseline suite passes 31.
  Strict harness Clippy and source/cohort checks pass. The application dependency
  graph, Rust floor, Delta capabilities, wire and native permissions do not change.
- Affected workspace gates pass: 1395 Rust tests/24 explicitly ignored, strict
  Clippy, 2395 Bun tests, build, wire, Host and selection gates. Independent
  Standards and Spec implementation reviews each report zero remaining findings.
  Two explicitly selected confined spawned-Worker regressions pass against
  the exact bundled Worker (Parquet and Delta checkpoints). A fresh four-plugin
  native build completes; its affected existing-caller GUI regression passes
  ORC/Avro/Parquet Preview and SQL, Delta checkpoint/Bytes, retained Runs and
  source-FD release before observed Quit. ADR-0195 accepts this finite contract.
- The [source-bound proof record](research/delta-owned-checked-data-proof-20261023.md)
  retains exact identities, finite ceilings, initial failed assumptions and
  resource-audit corrections. Its captured-file proof is not the production
  data profile. Range acquisition, complete metadata/DV admission, source closure,
  Query drain and native Delta Preview/SQL remain required. P5–P8 remain required.


### Shared OCF prerequisite

- Begin from verified merged 7f45130f. Move the existing OCF capture, schema
  graph and checked synchronous reader into shell-free `prisena-ocf`; the three
  modules remain byte-identical and Avro reexports every old public name.
  The neutral light mode has JSON-only dependencies, while checked records and
  five codec features preserve the existing inventoried Arrow Avro paths.
- Avro keeps its unchanged fixture generator, compatibility tests and native
  authority/Document/Preview/Query scheduling. The lock adds one local package
  and replaces Avro's JSON edge with OCF; all registry identities and dependency
  edges remain unchanged. The source inventory and checked patch are unchanged.
- The initial feature matrix passes tests/strict Clippy in light, checked,
  each codec and all-codec modes. The current Avro compatibility suite passes
  20 tests; the two moved schema tests and one new lazy-framing case belong
  to the neutral suite. A disposable 1025-row/205-Block rich Deflate fixture
  decodes all rows/15 fields and SUM(id) 525825 through the preserved API.
  Full rebased workspace/Worker/native acceptance is now recorded below.
- ADR-0196 accepts the bounded shared ownership at tested b26b9dab in
  [#705](https://github.com/prisena/prisena/pull/705), merged as `ee75e24a`. Full gates pass 1396 Rust
  tests/24 ignored, 2395 Bun tests, eight OCF feature modes, strict Clippy, source,
  independent reader harness and Host/frontend/full Worker checks. Fresh native
  Avro rich Preview/full SQL returns 1025/525825/−525825; Parquet returns 6000.
  The same live Host/two Workers release all source FDs after their retained
  Runs close, before observed Quit. [The integration record](research/shared-ocf-integration-proof-20261023.md)
  retains exact moves, failures and acceptance boundaries.
- The extraction adds no CompleteOcf proof, pre-schema resource/error
  bridge, Iceberg parser/plugin or data capability. Full datum/constructor/flush/
  EOF admission, raw metric/semantic checks and P5–P8 remain required.


### P4c-1 — private metadata and column-storage seams

- [PR #706](https://github.com/prisena/prisena/pull/706) builds on merged
  ee75e24a. Both borrowed and finite-owned readers use a metadata-only view,
  complete-footer preparation with absolute u64 geometry and one compact-column
  loader before the unchanged Page/RowGroups/Arrow path. Public APIs, captured
  8 MiB limits, cumulative work/values/decoded budgets, errors and leases remain.
- Clean 07c05996 passes 1404 workspace tests/24 ignored, helper physical89 /
  protocol28 and strict Clippy; actual excluded Delta baseline31/checked48 and
  source/cohort gates pass. The original nine-file factoring diff is byte-identical
  to independently reviewed 639acb42 at f69762be after rebasing onto #705. A final
  Spec P3 found two failed arithmetic results could compare equal in the private
  footer seam; a real failing three-case test precedes explicit refusal in
  07c05996. The independent source recheck reports zero remaining findings.
- Fresh native Delta V9/checkpoint8/sidecar2rows12chunks22pages/Bytes, further
  window at 16384 and Parquet Preview/count6000/Plan/Profile pass. The same live
  Host/two Workers release all source FDs before observed Quit. The
  [source-bound acceptance](research/checked-reader-storage-refactor-acceptance-20261023.md)
  separates these scopes from later ranges/current-Query funding/data profiles.
  Production Delta rows, metadata/DV admission, Iceberg and P7/P8 remain required.


- P4c-1 merged in [#706](https://github.com/prisena/prisena/pull/706) as
  `1eae2d5e29844d329f191538a6b34c0e4c30fb75`; its tree equals reviewed
  `43d2f6af`. Fixed-source 07c05996 has separate fresh native acceptance.

### P4c-2 — explicit complete-column ranges

- [PR #707](https://github.com/prisena/prisena/pull/707) begins from verified
  merged 1eae2d5e. Add a named narrow source profile with
  extent/request/column/scratch/cumulative bounds and an opaque source/lease API;
  keep captured 8 MiB and every existing decoder ceiling unchanged. Reuse the
  checked scanner, cursor and RowGroups/Arrow handoff. ADR-0197 records the
  source-profile decision separately from later application integration.
- Extend the excluded actual official-Delta caller with an explicit range mode
  over finite immutable fixture storage. Both modes share adaptation, prior
  actual-pool ownership, global positions/DV/filter-limit semantics and current
  Query registration/drain. Callback byte counters establish actual callback
  delivery only, not descriptor I/O or avoided reads.
- Source review found macOS's first Mutex lock allocates a separate 64 B native
  Box. Its exact64B prior owner allowance and eager initialization now pass
  dedicated real allocation/refusal/lifetime regression, after an actual failing
  first-stats probe. The earlier broad aggregate peak alone did not isolate it.
  Real8MiB captured files still read through both APIs;8MiB+1 refuses before
  allocation. Helper109/28 and strict modes pass. Rootabca16dd passes workspace
  1424/24ignored and strict Clippy. Initial Standards0; Spec found one P3 for
  missing range mapping/evolution coverage. The two added actual cases pass at
  c0857a62, bringing independent checked60/baseline31, with strict/source/cohort
  gates and an independent zero-remaining Spec recheck.
- Fresh c0857a62 native Delta checkpoint/sidecar/Bytes and Parquet Preview/
  count6000/Plan/Profile pass. The same Host/two Workers release all source FDs
  before observed Quit; exact paired hashes are retained in the
  [scoped acceptance](research/checked-column-ranges-proof-20261023.md).
  This is existing-caller regression, not native range or Delta row acceptance.
- Production planning/execution funding, held descriptors/revision closure,
  complete metadata/DV admission, native Delta Preview/SQL, broader profiles,
  Iceberg and P7/P8 remain required. This range facade is not goal completion.


- P4c-2 merged in #707 as `240118289c0e13743831b7d39e62941ea09916c8`;
  its tree equals final reviewed b12821e2.

### P4d-1 — real Query P/W source funding (verified, PR #708)

- Begin from verified merged 24011828. SDK planning P precedes metadata/source
  constructors; actual source execution admits W on its real current pool.
  Original P/W each have one fixed atomic subdivision, with P+sum(W) real pool
  composition and move-only leases. W retains P through last aliases.
- The opt-in direct factory shares the existing producer/queue/drain. Its
  declaration and owned driver controls are prepaid from selected exact-source
  layouts, including native locks and real32-slot channel blocks. Legacy Fn2/
  Fn3/SourceWorkingOwner and zero/tiny allowances keep their existing semantics.
- ADR-0198 separates resource binding from Session/source identity and owned
  source controls from ordinary opaque engine/runtime/tracer bookkeeping. No
  source/error payload is hidden by that exclusion. Exact pool/clone/alias/
  error/blocked-send/drain/control tests and actual Worker cohort composition
  are verified at `a25bd121`: SDK 82/82 (workspace-unified 84), actual Worker
  cohort 1/1, workspace 1,448 passed / 24 ignored, frontend 2,395, strict checks and
  the excluded official provider 60/31. Independent Standards/Spec reviews have
  zero remaining findings after the real Arrow last-alias acceptance test.
- Fresh native acceptance of the shared legacy driver passes ORC 4/10, Avro
  3/6/−6, Parquet 6,000, held-Query cancel/recovery, four plan phases/actual
  Profile, Delta V9/CP8/sidecar Bytes and same-process cleanup. All source FDs
  are zero after File/Run close; native Quit leaves no app/Worker process.
  [The scoped report](research/query-source-funding-acceptance-20261023.md)
  binds exact source/build/fixture identities and distinguishes this regression
  from native adoption of funded table rows.
- This selects no production P ceiling, classified real I/O, held data/DV
  closure, provider dependency or row capability. Complete metadata/DV admission,
  native Delta Preview/SQL, Iceberg and P7/P8 remain required.


- P4d-1 merged in [#708](https://github.com/prisena/prisena/pull/708) as
  `0e9cc836ce05c0b8a00ad4b9bfeaebf1c96fd898`; its tree equals final reviewed
  `8f5c1d56`. Native/source evidence remains bound to the recorded tested source.

### P4d-2a — funded classified held-member reads (verified, PR #709)

- Begin from verified #708. ADR-0200 records optional current-Query P/W-funded
  Metadata/Data delivery on the existing held-descriptor loop. One original
  memory subdivision and one shared I/O transaction survive clones; typed
  failures/Bytes/Arrow keep their original leases through last aliases.
- The scope only stores original input identity and borrows the covered input
  and current Job per read. It does not loan bare Open metadata/FD beyond their
  original owner, retain an Open deadline, reopen a path or mint another budget.
- Nineteen new cases and all 101 standalone SDK tests pass; the workspace
  feature graph runs 103 SDK tests. Whole workspace: 1,467 passed / 24 ignored,
  strict Clippy and source/cohort gates pass; official provider 60/31 and both
  strict modes pass on the identical source in its reused normal target.
- Actual RED tests exposed a first-I/O-error masking bug; Query completion now
  preserves it while still running post-read gates. Legacy precedence and
  original assertions remain unchanged. Initial Standards review found 0 issues;
  Spec required u64 class/total overflow coverage. Two actual passing additions
  close that gap without changing production code; final review has no remaining
  Spec finding. Both final independent review axes report 0 remaining findings.
- Fresh native source `c961ec82` passes Delta V9/CP8/sidecar/Bytes and Parquet
  Preview 0–49 of 6,000, Query 6,000, four plan phases and 255 Profile observations,
  retained Run after File close and same-process FD/quit cleanup. [The scoped report](research/funded-table-member-reads-acceptance-20261023.md)
  binds exact source/build/input/observations and excludes native funded-table
  adoption from this existing-caller regression.
- Actual Job/source/expiry end-to-end, Query-funded namespace verification,
  source activity/queued-task drain/final fence, native context/provider and
  metadata/DV constructors remain later required work. No row capability,
  dependency/lock/wire/permission or production ceiling changes here.


- P4d-2a merged in [#709](https://github.com/prisena/prisena/pull/709) as
  `56d1ad21deaad148e750a6d2a3140c7b86464e2e`; its tree equals final reviewed
  `98455546`. Both final independent reviews have zero remaining findings.

### P5 prerequisite — neutral complete OCF admission (verified, PR #710)

- Begun from verified #708 and rebased onto verified #709 `56d1ad21` without
  changing the 54-file selected-source freeze. ADR-0199 selects optional Complete
  records on the existing shared OCF/checked reader, one current original ledger,
  an explicit acyclic nullable family, all-column EOF and owning failures.
  Native Deflate is separately gated by exact source/backend/build identity;
  default light and current Avro behavior stay unchanged.
- Actual selected-source ten-mode unit/strict matrix passes: light/checked/each
  legacy codec 3 tests, Complete null 30 and native/all 33. Exact actual artifact
  cohorts accept leaf null/native/all 46/52/62 and independent consumer 61/62.
  Consumer units 5/6, full-OCF requested-Layout cases 25/32 plus 5 borrowed raw
  checks and 2 positive controls in each mode pass, with source pre/post equality.
  Original source traces match in all three modes (199 inspect comparisons;
  checked/all add 124 reader comparisons); legacy Avro 20 passes. Frozen
  prototype evidence stays distinct from these real selected Cargo builds.
- Rebased `096873b6` passes workspace 1,467/24 ignored, strict Clippy, full
  Worker selections, Host/wire/registration/fmt/diff gates, frontend 2,395 and
  selected-bundle checks. The independent checked-reader own-normal-target
  harness passes 26 and both strict modes; earlier shared-target passes stay
  historical. Standards review reports 0; Spec found a P2 same-version source
  replacement gap in the artifact gate. Real RED exposes 36 wrongly accepted
  replacements; the corrected 12-test suite pins reviewed registry identities
  and both locks. Corrected 977e8738 actual cohort reruns pass 46/52/62 leaf
  and 61/62 consumer artifacts; independent Spec recheck confirms P2 resolved.
  Both final independent publication reviews report 0 remaining findings. The
  typed public failure keeps its original cause and guards together; raw Arrow
  aliases require the success or failure token plus caller container owners.
- Domain raw checks and fixture provenance stay in the excluded consumer.
  This enables no Iceberg declaration, official metadata normalization/provider,
  held-member authority or row capability; P5/P6 and P7/P8 remain required.

- Fresh 977e8738 native Avro Preview/all fields, 3/6/−6, real long-Query
  cancel/recovery, write refusal, actual Block stored/decompressed Bytes, source
  mutation/retained Header/Open Latest pass. Parquet Preview/count6,000 and
  actual Plan/Profile pass. Retained Runs remain readable after File close;
  same-PID source FDs all reach zero before observed Quit/reaping. The
  [scoped acceptance](research/complete-ocf-admission-acceptance-20261023.md)
  binds exact source/build/fixture/binary identities and explicitly excludes
  native Complete/provider/table-row adoption from this regression.

- P5's Complete OCF prerequisite merged in [#710](https://github.com/prisena/prisena/pull/710)
  as `22d6b47bfd625d4030bac8b1fc28a5873b3935e9`; its tree equals final reviewed
  `edbf6d9d`. This does not change the planned Iceberg P5/P6 row states.

### P4d-2b — funded Required source/activity fences (verified, PR #711)

- Begin from merged #709 and rebase onto verified #710 without changing any
  of the 12 tested implementation files. ADR-0201 records one original-input
  CAS slot and P-funded Required verification using the legacy verifier, actual
  current-Job request/completion gates and no second runtime/FD allowance.
- Move-only activity registers before queueing; the opt-in funded table source
  shares the existing producer. Idempotent synchronous stop is separate from
  joining. Unique wait/final tokens fence late reads, actual task cleanup,
  in-flight tickets and source failures. Safe aliases may remain paid after
  source quiescence but must release before the real Job account terminal.
- Final pre-rebase selected checks pass SDK112, strict SDK/test-support and
  selected Worker; full selected Worker52 passed/16 preexisting ignored. Four
  real submitted-Job probes include source cancel/release, original local/Worker
  account zero and actual NativeAccess listing concurrency/cleanup. Original
  root+member2 has checkpoint peak5 then2; four extra FDs remain the conservative
  policy, not a claim that four were observed. Independent P and legacy attempts
  perform no second listing while busy; complete/error/panic release the slot.
- Exact source-owned Shared216+Arc16+three native64-byte boxes=424 is observed;
  one-less prior P refuses before constructors. Listing scratch retains the
  existing separate conservative64KiB DIR policy. Preserved RED includes real
  post-stop completion-gate race and escaped receipts correctly fencing actual
  terminal accounts; fixes preserve every previous assertion.
- Rebased source e927d294 passes workspace1,478/24 ignored, SDK114 unified,
  strict/full Worker/Host/wire/registration/fmt/diff, frontend2,395/build/selection
  and official provider60/31+bothstrict in its reused normal target. Initial
  independent Standards/Spec each report0. Fresh native ORC4/10, Avro3/6/−6,
  Parquet6,000/realcancel+recovery/Plan/Profile and DeltaV9/CP8/sidecar Bytes pass;
  same-PID sourceFDs all reach0 before observed Quit/reaping. The
  [scoped report](research/funded-table-source-fences-acceptance-20261023.md)
  binds source/build/inputs and separates mechanism from legacy GUI regression.
  Final independent Standards/Spec publication reviews each report0; merged
  [#711](https://github.com/prisena/prisena/pull/711) as12fb497e, with the exact
  reviewed d39d17c1 tree.
- No production Session retention or
  pre-provider context, Preview resource policy, metadata/DV/provider/normalizer
  or Delta/Iceberg row capability is supplied. Those remain required.


### P4d-2c — one actual pre-provider Query context (verified, PR #712)

- Begin from verified merged12fb497e (#711). ADR-0202 prepares the existing
  actual Query runtime, Session and retained TaskContext before synchronous
  binding, then uses those exact resources for planning/drain. All-outcome
  stop precedes cleanup; actual runtime join and terminal account-zero stay
  separate fences. Generated Rust signatures and their exact assertion agree.
- Original19-source selected301/20 ignored and strict pass. At0cb81cdc full
  workspace1,478/24 ignored, strict/full Worker22modes/Host/wire/registration/
  fmt/diff pass. The corrected generator assertion passes full frontend2,395,
  build/selection/inventories/marks at test-onlyf47fc0de. Standards finds1P2
  test-unwind join issue; test-only0e26f656 fixes guard order. A real missing-stop
  mutation fails normally in5.54s; restored five tests/selectedstrict pass.
  Standards recheck reports0 remaining; Spec reports0. Production source bytes
  stay identical across those commits. Final independent publication
  Standards/Spec reviews at5120b70a each report0.
- Clean0e26f656 passes7 actual Parquet spawned tests plus Delta checkpoint,
  official provider60/31+bothstrict/source/cohort in its own normal target.
  Fresh native ORC Preview4/SQL4/10, Avro3rows15fields/3/6/−6/write refusal,
  Parquet6,000/realcancel+recovery/Plan/Profile and DeltaV9/CP8/sidecar Bytes
  pass. Retained Runs stay readable after File close; all sourceFDs reach0 on
  the same processes before native Quit/reaping. [The scoped report](research/actual-query-preparation-acceptance-20261023.md)
  binds exact source/build/input and separates ordinary-file lifecycle probes,
  #711's TableRoot mechanism and later native provider adoption.
- No dependency/lock/wire/capability/permission or production ceiling changes.
  Original Session admission retention, Preview resource policy, complete
  metadata/DV/provider/normalizer admission, production limits, Delta rows,
  Iceberg and P7/P8 remain required.


- P4d-2c merged in [#712](https://github.com/prisena/prisena/pull/712) as
  `04990efb0a1a1beb04dd33ed06d790d485a7f4ab`; its tree equals final reviewed
  `6447de48`. Both final review axes report0 remaining findings.

### P4d-2d — retain the original Session bill through cleanup (verified, PR #713)

- Begin from verified merged04990efb (#712). ADR-0203 adds optional covered
  Session publication and adopts it in native Delta's existing metadata-only
  path. Original capture prepays keys/single wrapper, one original process
  reservation becomes a unique token, and independent final audit/seal precedes
  move-only publication. Source authority still retires immediately; original
  credit waits for actual S/FD cleanup. Legacy mode stays available.
- The source-only stage has8 files/16 new test functions, all byte-identical
  after safe rebase. First real focused SDK17, Delta28, canceled-real-Delta
  Open1, source-fence/nativeFD5 and DeltaHost18 pass. Independent lifetime audit
  finds1P2 original paid-key Drop order; a real fixed-slot allocator pointer
  case fails before repair. Owned release now drops original keys before final
  S/token, including explicit whole-store destruction outside the runtime lock.
  The original admission-ledger poison policy and legacy semantics remain.
- Final9-source freeze adds the narrow test-only allocation pointer query and
  two regressions (18 new test functions total). Corrected SDK Session19/all127,
  Delta28, source-fence/nativeFD5, DeltaHost18 and relevant SDK/Delta/selected
  Worker strict pass. Actual running/genuinely queued one-slot × Session/process
  release retains original credit and memberFD1 until cleanup; a second real
  Open refuses until then and succeeds afterwards in the same epoch. The
  consumed-payment cancellation test separately proves rollback cannot be reused
  and original global credit remains until actual S/token cleanup.
- At9e4e0c38 workspace1,494/24 ignored, SDK129 unified, strict/full Worker22
  selections/Host/wire/registration/fmt/diff, frontend2,395/build/selection/
  inventories/marks and official provider60/31+bothstrict/source/cohort pass.
  All9 source bytes match the reused own-normal provider check worktree. Real
  seven Parquet spawned cases plus Delta checkpoint pass on the exact bundle.
  Initial formal Standards and Spec each report0; final publication reviews
  are recorded on the PR.
- Fresh native verifies Delta old captured Bytes after a temporary latest-JSON
  corruption, failed fresh Open without V8 fallback, restored new V9/sidecar
  Bytes, ORC/Avro Preview+SQL, write refusal, Parquet6,000/cancel/recovery and
  Plan/Profile. Old/new Delta Session FD8→4→0 is independent; retained Runs
  remain readable after File close, then same-PID sourceFDs all reach0 before
  Quit/reaping. [The scoped acceptance](research/covered-session-admission-acceptance-20261023.md)
  binds exact source/build/content/restoration evidence and limitations.
- No dependency/lock/wire/permission/capability or numeric production ceiling
  changes. Table Preview accounting, complete metadata/DV/provider/normalizer
  admission, production P/W profiles, Delta rows, Iceberg and P7/P8 remain
  required; this lifetime prerequisite does not complete them.


### P4d-3a — runtime-owned local LiveRead accounts (verified, PR #714)

- Begin from verified merged #713 `d8e2ab9b`. ADR-0204 proposes one optional
  compiled LiveRead resource core, unique actual Job account, zero/seal/close
  lifecycle, local plus ordinary scheduling gates and fatal accounting fences.
- Current adapters remain None. This mechanism selects no production limit,
  engine pool/context or row provider and changes no Query cohort policy.
- Focused runtime150/5 existing ignored, SDK127, CSV8 (actual generated
  wrapper), selected five-plugin Worker92/20 existing ignored and relevant
  eight-crate strict Clippy pass. The generator's13 tests/250 assertions pass.
  One initial new-test source-reference mismatch is corrected to the actual
  remote Session association; no production assertion is weakened.
- Shared checked per-consumer arithmetic preserves Query cohort transactions.
  Actual submitted Jobs cover clean/error/panic/cancel cleanup, zero/nonzero
  leaks, pre-close stale mutation, fixed/local ordinary gates, credential
  early exits, nonpreemptive settings decrease, Query isolation, fallible
  refusal and truthfully recorded infallible overrun. Generated Functions and
  assembly forward the compiled hook; all production adapters remain None.
- At3001593 workspace1,513/24 ignored, frontend2,395, full22 Worker/strict/
  Host/wire/registration/build/selection/inventories/marks pass; seven actual
  Parquet spawned tests plus Delta checkpoint pass on the unchanged new bundle.
  Initial Standards/Spec each report0; final publication review is on the PR.
- Fresh native verifies ORC/Avro Preview+SQL/write refusal, Parquet6,000 and
  ordinary cross-join cancel/same-File recovery, Delta checkpoint/sidecar Bytes,
  latest-JSON refusal/restored V9, post-Retry FD8→4→0 and final same-PID zeros/
  Quit/reaping. A heavier filtered triple join reaches the unchanged30-second
  drain/fenced epoch on both714 and accepted713; actual paired-binary RED,
  EXPLAIN/sample and successful ordinary controls establish the existing limit,
  not universal cancellation or a714 fix. Retry/reopen succeeds separately.
  [Scoped acceptance](research/local-live-read-account-acceptance-20261023.md)
  records exact source/binary/input/diagnostic evidence and boundaries.
- Actual Preview pool/context composition and production profile admission,
  complete metadata/DV/provider admission, Delta rows, Iceberg and P7/P8 remain.


### P4d-3b — gated Delta active-data source closure (scoped verification complete)

- Begin from verified merged #714 `b6f56ed8`. One metadata Open body gains an
  internal strict NoDV source-candidate policy. Existing generated factory and
  private request remain metadata-only; explicit native `test-support` tests
  select strict behavior without new row capabilities or product selection.
- Allocation-free leaf classification declines known unsupported semantics
  before data acquisition. Strict binding holds only current active Adds in
  the same joint128-member/133-descriptor profile as hint/selected metadata.
  All prefix source/size/budget/cancel errors abort Open with original cause;
  shallow exact-storage payment/audit and covered publication stay original.
- Strict fixed-V revision includes recipe/Add identities and required held
  witnesses; hint/future commits do not retarget it. No data bytes, physical
  schema/rows, official provider/normalization or partition transform is admitted.
- Early independent source review found P2 role aliasing on macOS: lexical
  spelling alone permits case/hardlink aliases of metadata as data. The source
  fix adds pre-open reserved-directory case checks plus held metadata/hint
  device/inode separation; data/data hardlinks are not deduplicated. Seven real
  submitted role-alias cases supplement earlier coverage. The unchanged tests
  produce genuine pre-fix RED (6 fail/12 pass) and then all18 pass after exact
  restoration. Fixed `fa33a003` focused/feature/strict/full gates pass, including
  workspace1,518/24 existing ignored, frontend2,395 and the full22 Worker matrix.
- [The scoped acceptance](research/delta-held-data-native-acceptance-20261024.md)
  binds the exact `fa33a003` source and unchanged Host/Worker pair. Normal native
  ORC/Avro/Parquet workflows, cancel/recovery, Delta checkpoint Bytes and
  malformed-latest refusal/recovery pass. After all four Files close, six Runs
  remain and Run6 retains6,000/Profile255; the same five PIDs' fixture source-FDs
  change [0,1,1,1,4] to [0,1,1,1,0], then all0 after Run close. Normal Quit and
  independent ps/lsof inventory confirm process reaping. All8 input hashes and
  both binary hashes remain unchanged. Alignment onto actual main3c2b251f
  preserves1,767 application/source-control entries; two excluded OCF proof
  scripts equal merged #718. Fresh32 control/native30/Host36 tests, strict
  workspace, format and diff pass at ea698fc1. Final independent publication
  review remains required; this is no native row claim.
- Strict factory tests are in-process. Prior confined member-open mechanism
  and normal spawned/native metadata regression are separate; actual strict
  confined row composition is a later activation gate. Complete provider/
  metadata/DV/physical/Preview profiles, Delta Preview/SQL, Iceberg and P7/P8
  remain required.


### P4d-3c — one actual local context and Snapshot component (component and existing-caller native compatibility verified)

- Proposed ADR-0206 combines the existing resource core and typed engine options
  in one compiled hook, cached in selected declaration values. An opted actual
  Job lends one original runtime/Session/task Arc/finite pool through the
  generated synchronous callback outside block_on. Local spill is disabled;
  all production adapters remain None. Native source stop/drain/final validation
  and original P/W/value/error last aliases remain distinct producer duties.
- Historical b6f56ed8 focused tests and d811's17-source equality on private fa33,
  followed by composed9f684e81 workspace/strict/selection/frontend checks, remain
  recorded at their original sources. They are not relabelled as main results.
- After #721 merges, main638aaf82 plus a recorded uncommitted22-path composition
  adds the17 sources, a6-line pure control getter and4 Snapshot component files.
  No Cargo/lock/core/MSRV/provider/ADR-0211 adoption occurs. Candidate-only format
  and minimal std/DF-common map typing repair preserve the quote/assertions.
  The initial E0631 compilation failure runs no tests and remains recorded.
- Actual Snapshot02 passes18/0/0. Each cold/warm clone requests25,037 bytes in354
  requests; fresh mark24 and state Box1,840 give the named26,901-byte component.
  One-less original P/pool refuse before cloning. Real read_table28,042 is not
  compared to that partial quote. A synthetic owning-error case holds27,396
  until final Shared-alias cleanup observes both priced controls deallocated,
  then returns the actual account to zero. This proves no native DTO transfer.
- The10 focused gates pass: selected Worker86/16 existing ignored, SDK127,
  CSV-only35/7 existing ignored, actual generated callbacks2,2 strict gates,
  registration, generator13 and format/diff. An initial nonexistent SDK query
  feature argument fails before compilation; corrected argv resumes unchanged
  source, preserving both attempts. Actual417 artifact events select27 identities
  on locked Rust1.98.1/DataFusion55.1/Arrow59.3. The observed Tokio unit lacks
  parking_lot and DF-common lacks backtrace; these are this unit's facts only.
- [The source proof](research/local-live-read-context-snapshot-proof-20261024.md)
  binds base,22 hashes, commands, artifacts and failures. VarProviders=None
  proves no Some/foreign-map/history/full-budget branch. Complete Preview
  constructor/planning/physical/working/frame/error budget or admission is not
  supplied or enabled by the test-only partial quote and its4 required items.
- The historical638+22-path subsequent13 standard gates all pass, preserving
  that source and its two prior pairs: workspace1,526/24 existing ignored/61
  suites, workspace strict, all22 Worker selections/strict, Host/registration/
  wire/import/frontend-selection, frontend2,395/build, marks, format and diff.
  Default lifecycle Worker units do not cover Snapshot18 or the8 context cases;
  explicit feature cohorts remain separately identified, not added to workspace
  totals. The historical native-pending statement is superseded only by the
  fresh source-bound compatibility observations below.
- After#719 merges, fresh89f3befd on actual main586a724a keeps all4 Snapshot
  files and21/22 original mechanism source hashes; only the parent Host-test
  file incorporates Iceberg. The generated Iceberg wrapper is aligned with the
  new SDK contract. Root locka42 has693 packages; all660 prior registry
  identities remain, with the independently pinned Git vault source separate.
  This is no core/provider/MSRV/ADR-0211 application adoption.
- Fresh Snapshot01 passes18/0/0 in50.529s with419 actual artifact events and
 27 selected units/53 files; clone25,037+mark24+Box1,840 remains26,901 while
  full read_table28,042 remains separate. Old Snapshot02's53 artifacts were
  preserved before rebuilding. Fresh focused10 and exact confined Parquet7/
  Delta1/Iceberg2 plus separate operation conformance1 pass.
- The new five-format pair builds in227.370s. Native Parquet Preview0–49 then
 50–99of6000/COUNT6000/Plan4/Profile255, ORC Preview4/COUNT4/SUM10/Plan4/
  Profile214, Avro Sample3×15/aggregate3,6,-6/Plan4/Profile223 pass. DELETE
  visibly fails with queryPlanningFailed(sql); the same Avro aggregate recovers.
  Delta selected9/checkpoint8/two members/50.0KiB and member0 Bytes, plus
  Iceberg explicit controls-member/wide Snapshot/raw UTF-8-and-hex pass. This
  is existing-caller compatibility while all production hooks remain None.
- Closing5Files leaves4 successful Runs and same live Host/five Workers;
  source FDs are0/1/1/1/0/0, then all0 after allRuns close. Normal Cmd+Q reaps
  all6 with13input/newpair hashes unchanged. No new appearance/minimum/source-
  mutation/remote observation or Some-profile authority is claimed.
- Fresh current-parent standard13 passes: workspace1556/24 existing ignored/
  65suites227.735s, strict68.227s, full26Worker matrix629.383s, Host/registration/
  wire98+2/imports,15frontend profiles, Bun2398/0/build,114marks,format/diff.
  All13 source/pair guards remain equal; the matrix has no interruption/disk
  stop. Final independent review/merge remain separate. ADR-0206 stays Proposed;
  production budgets/profiles, Delta/Iceberg rows and migration remain required.


### P4e-1 — official typed reconciled seed (main-based source verified)

- ADR-0207 accepts one focused import inside the inventoried excluded core. It
  preserves genuine root, fixed Version, selected recipe, original P/M/schema
  and every active Add through official configuration and canonical scan-row
  construction. The caller supplies complete admitted replay authority.
- The process-only NoDV/NoStats route retains raw stats, full predicate residuals
  before limits and actual DeltaScanExec execution. Actual queued/running
  metadata owns activity through cleanup; new errors preserve their original
  concrete owning source. Application Delta remains metadata-only.
- Historical source c0bfc520 on merged #714 b6f56ed8 passed 42 default / 71
  checked-data tests, both strict modes, source/cohort and focused format gates.
  Independent absolute row oracles corrected a generated Add-envelope fixture
  bug. Review then identified the missing promised multipart case; source
  10352527 added genuine 6/7-row checkpoint parts, absent earlier history and
  a Remove tail with exact stock/leaf recipes and literal physical row oracles.
  Its private 9f684e81-based run passed 43/72 and both strict/source/cohort/format
  gates. These results and the original finding remain historical evidence.
- Main-based source 90e3cd56 is built directly on merged b6f56ed8. All 21 source,
  harness and inventory files equal final private a141d808. B1 uses existing
  merged SDK/Delta APIs and is independent of pending #715/ADR-0205 runtime
  source closure and ADR-0206 actual-context work. At clean99f539a5 on this
  actual parent, fresh default43 /checked-data72 tests (zero ignored), both strict
  modes, source/cohort, harness and16-source format gates pass. All nine rounds
  preserve equal pre/post source; the full main-to-head diff check passes.
  Independent Standards and Spec reviews at 3b954a9b each report 0 remaining
  findings. B1 merged in [#716](https://github.com/prisena/prisena/pull/716) as
  60a5a67cd9b53ff80c13471d41f460734fb1433c with the reviewed 56a0951b tree;
  no native gate is replaced.
- The trusted finite fixture prepays 96 MiB on its actual Session pool and
  retains original owners through every alias. This is not a production
  constructor/layout bound. Root dependency/MSRV adoption (application 1.94,
  core 1.95), production P/W, actual native Query/Preview and complete physical/
  source/drain admission remain required. DV/mapping/wider physical profiles,
  Iceberg and P7/P8 remain required. The
  [source-bound record](research/delta-typed-seed-proof-20261024.md) separates
  executed proof from those later gates; no additional PR or native acceptance
  is assigned by this source branch.


### P4e-2 — excluded execution handoff and metadata controls (main-based source verified)

- Source f472433737139921c274fa07b1fdb20ac06535ad is based directly on actual
  merged main6fa21acf7f81c166a93f7419b0fa36cc1b362e0d. All25 changed paths stay
  inside the inventoried excluded core; 7,406 protected paths, application/SDK
  sources and all manifests/locks remain unchanged. Only the independent checks
  workspace selects the patched source.
- Default-no-op hooks validate/lend the actual execution Arc before child work
  and admit format rebuilds before cloning/delegation. The real Delta stream
  retains that Arc through lazy opening and cleanup. Metadata consumer failures
  preserve original owning errors; named factory types supply pure requested-
  Layout controls. This does not implement a native caller or total P/W budget.
- Both capacity-100 channels and genuine zero/one-seed same-Version NoDV replay
  remain. The private initial two compiler errors and four semantic failures are
  retained: actual payload alignment16 and the empty JoinSet fourth allocation
  corrected the narrow transport derivation. Private42/81 and15 traces/709
  requests remain historical; they are not main-based output. The broader
  Scalar/layout gate still refuses alignment16, and arithmetic for known std/
  parking_lot lock shapes does not constitute a new actual std allocator witness.
- Fresh f472 default43/checked-data82 tests pass with zero ignored in86.691s/
  94.727s. Both strict modes, source/cohort, harness and22-source format, and the
  full main-to-head diff check pass: nine gates, each with7,431 equal pre/post
  source inputs and the unchanged active binary pair. Source inventory is4,036
  original files/18,019,405 bytes,16 patched/six added; cohort preserves433
  registry identities,28 exact root proof identities,47 shared packages/three
  helpers and the same three feature-edge additions.
- Independent Standards and Spec reviews at f472 each report0 actionable
  findings. The complete public213-line multipart checkpoint/Remove-tail/missing-
  part regression is unchanged, present once, SHA-256
  `2b5f37c14c754e47a74f1e3ce907f036522c052d4cab193c8698e6ced503f40c`.
  The [source-bound record](research/delta-execution-controls-proof-20261024.md)
  preserves exact commands, source binding and historical corrections.
- Application dependencies/floor, native Delta metadata-only capabilities,
  declarations and permissions remain unchanged. This slice supplies no new
  ADR-0209 policy approval, native constructor/error/bootstrap allowance,
  physical/source/provider admission or Delta Preview/SQL acceptance. It changes
  no application backend/bridge and therefore adds no new app-native smoke gate.
  Separate Iceberg #719 native work, including its later completed305cd0f5
  minimum-window cohort, is not acceptance of these excluded mechanisms.
  Later Delta stages/P7/P8 remain.


### P4e-3 — Delta decoded JSON key policy (leaf, shared-reader, Worker and metadata-native verified)

- The neutral `preflight_with_rejected_keys` accepts a borrowed caller list and
  reuses each existing paid decoded key. Each list iteration prepays one work
  step, then uses the existing byte/length comparison and checkpoint meter;
  empty/duplicate entries cannot create unmetered traversal. The old neutral
  API passes an empty list and preserves its prior counters/schedule. No format
  name, arbitrary callback, second decode, key copy or heap owner is added.
- Delta rejects the two exact decoded object keys
  `$serde_json::private::RawValue` and `$serde_json::private::Number` in its real
  shared parser before Value construction. Literal/escaped/first/later/nested
  occurrences refuse; ordinary string values and suffix names remain admitted.
  These are two documented restrictions on legal JSON, not neutral grammar
  errors. `KeyRejected` carries only the original quote offset; earlier limits
  and original typed cancellation retain their precedence/identity.
- The actual RED keeps Delta's original unrestricted preflight entry while
  adding the refusal tests: raw-feature off/on each0 passed/3 failed, schema
  metadata0/1; neutral18 passes and every command has0 compiler errors. The
  GREEN changes the real shared entry, with a genuinely successful constructor
  positive control and original-cause identity checks.
- At d6bc3c7151234032985153618141e579b59af420 on main6fa21acf, all16 completed
  gates pass: neutral18, Delta64 in each of six no-checkpoint serde modes,
  corresponding strict checks, four-source format and diff. Each mode's actual
  serde library artifact features match both independently observed RawValue
  and Number reference branches. Source-wide workspace metadata is not used
  as a substitute. Initial gate09's runner bool.get/merged-output failure has
  a64-pass test summary but no persisted process exit and is not a passing
  gate; unchanged source/commands resume09..16. All7,419 protected paths and
  active binary observations remain equal throughout those runs.
- Standards and Spec reviews at d6bc each report0 actionable findings. Aligned
  source088d2162dac9b42476ce43156ad5850b1265de12 on actual main804761b23f69dcf7f71fe6a537dd29172dd23a25
  keeps all six fix files byte-identical; the30 upstream alignment changes
  match that main, with no conflicts and unchanged root manifests/locks. The16
  gates were not repeated for parent alignment. The
  [proof record](research/delta-json-key-policy-proof-20261024.md) preserves exact
  source hashes, commands, actual unit features, REDs and runner recovery.
- Memory ceilings, wire/generated schemas, manifests/locks, SDK/OCF gates,
  production feature selection and capabilities are unchanged. The parser's
  added slice is a source field, not a measured SizeDelta or completed stack/
  layout/native budget. At owning-doc source00882673, 34 checkpoint/OCF/Avro/helper
  checks pass, plus null/native Complete OCF gates binding 46/52 actual artifacts.
  At2f33c38e, all13 standard gates pass: workspace1,526 tests/24 existing ignored
  across61 suites, strict checks, all22 Worker selections, Host/registration/
  wire/import/frontend-selection gates, frontend2,395 tests/build, marks,
  format and diff. Eight actual paired Worker tests pass against a separately
  built release Worker/debug Host; the extra pressure probe selected in the
  original nine-test attempt failed before Open for a missing prerequisite,
  and that failed attempt remains recorded separately.
- The new2f33 native pair passes Delta version9/checkpoint8 acquisition,
  sidecar Bytes at offset20,000, both key refusals at bytes29/38, retained prior
  Bytes and valid retry after removing only the disposable commit10. ORC and
  Avro Preview/SQL, Parquet paging/COUNT/plan/profile, retained Run evidence,
  all-source-handle release in the same live cohort and normal Quit/independent
  reaping pass. The proof pins both binaries, input hashes and process identities.
  The preserved #719 pair and its separately completed minimum-window cohort
  remain separate from this #721 verification. No
  enabled native vulnerability, full budget, new row authority or migration
  completion is claimed.


### P5a-1 — inventoried Iceberg normalization (main-based source verified)

- ADR-0208 preserves complete official core 0.10.1 and provider 0.12.0 workspaces,
  exact Git archives/manifests/licenses/modes and canonical patches. Only the
  independent checks workspace selects them; application graph/floor and
  capabilities remain unchanged. This source proof adds no P5 metadata plugin.
- The checked-record namespace shares official V1 resolution, private DTOs,
  partition projection/conversion and per-occurrence inheritance. It requires
  exact writer shape/order/null branches and primitive Values; raw duplicate
  metrics/counts/bounds are checked before lossy maps. Schema::Map refuses,
  while Iceberg's ordered Array logicalType-map metrics retain their observations.
- Actual core scan contexts accept an injected metadata reader without missing/
  error fallback to raw cache/FileIO. The static provider's real DataSource open
  supplies the actual execution TaskContext Arc on every scan. Checked errors
  retain their original typed owner; ordinary routes and physical data/delete
  readers retain their previous behavior.
- Historical source 4dc795c0 on merged #714 b6f56ed8 passed 22 independent tests,
  strict Clippy, real host metadata/artifact proof, complete source/cohort,
  nine verifier refusal cases and 16-source format. Failed fixture-only
  compile/lint attempts and zero-finding private reviews remain historical.
- Source 7f647ac4 is now based directly on actual merged B1 #716 at 60a5a67c.
  All 583 source files/modes, including the historical source guides, equal
  4dc795c0. This source mechanism uses existing merged APIs independently of
  pending #715/ADR-0205 runtime and ADR-0206 actual-context work. On this actual
  parent, fresh 22 tests (zero ignored), strict, source/cohort/nine refusal cases,
  16-source format and actual host metadata/artifact gates pass. All five gate
  records preserve equal 588-entry source pre/post; actual artifacts prove
  46 exact engine units/features. Independent Standards and Spec reviews at
  04232785 each report 0 remaining findings. Normalization merged in
  [#717](https://github.com/prisena/prisena/pull/717) as
  752d24d504de030c4713e9ad0a68a96e5ba50278 with the reviewed 75c643 tree.
- [The source-bound record](research/iceberg-checked-normalization-proof-20261024.md)
  retains exact identities and failed attempts. Complete OCF-to-Value bridging,
  original P constructor/alias/error ownership, actual asynchronous metadata/
  delete/physical drain and final source fences, P5/P6 native plugin behavior,
  remaining Delta admission and P7/P8 remain required. This is no dependency,
  production budget or native row adoption.


### P5a-2 — private Complete OCF bridge (main-based source verified)

- The excluded harness consumes the actual Complete writer-only all-column OCF
  scan, retaining writer order/absence/null branches, bytes/IEEE bits, List/Struct
  and zero-column counts. CheckedValues is minted only after physical EOF; the
  same official V1/V2 normalizer handles the copied Values. No second decoder,
  SDK/OCF/reader production change or application authority is added.
- Two borrowed passes prepay exact Value layouts. Official constructors have an
  explicit prior 96 MiB trusted-fixture scope in one actual 512 MiB Session
  reservation. Warm process caches/setup are excluded; outputs/errors retain
  original payment through last Drop. These are finite observations, not
  production bounds or a cold-bootstrap policy.
- Historical initial source on 3e582ac4 passed 37 null / 38 native tests. Review
  found two proof gaps; three matrix tests added real sliced List/Struct offsets,
  exact/one-less copy payment, negative-count/sized arrays and later OCF blocks.
  Their first focused run was 3/3 green, followed by full 40/41 and strict/source/
  cohort/actual 54/60-artifact checks. No production fix was claimed for that step.
- Historical recheck at 21411f8a found the sliced test refunded its official
  permit while its parsed writer remained alive. The actual-Schema/Weak-ledger
  observer reproduced RED in round31; explicit remaining-object Drop before
  permit refund passed the same witness in GREEN round32. Final 40/41, strict,
  source/cohort and fresh 54/60 artifacts passed again. Independent Standards
  and Spec reviews at final private df218968 each report 0 remaining; the
  earlier P2 and actual failed/successful evidence remain preserved.
- Main-based source 62c497aa is directly on actual merged normalization #717
  752d24d5, after B1 #716 60a5a67c. All 13 bridge source paths and Git modes,
  including both frozen source guides, equal df218968. It uses existing merged
  APIs independently of pending runtime/source-closure or actual-context work.
  Fresh verification at 9205ed81 on this parent passes 40 null / 41 native tests
  with zero ignored/filtered, both strict modes, source/cohort/format and actual
  54/60-artifact gates. All 29 commands exit 0 with equal whole-source/owning-doc
  pre/post. Each mode rebuilds its actual OCF library; 53/59 other dependency
  artifacts are reused in this warm run. The 46 engine units/features, seven
  locals, 421-record lock and 32 Python controls pass. Independent Standards
  and Spec reviews at 0fb5c684 each report 0 remaining findings. The bridge
  merged in [#718](https://github.com/prisena/prisena/pull/718) as
  3c2b251f91480cd41e47f04689627993089d0835.
- The [source-bound record](research/iceberg-complete-ocf-bridge-proof-20261024.md)
  separates those historical phases from new-parent verification. Production
  constructors/cold bootstrap, original Query/source/deletion/physical ownership
  and drain, native P5/P6 acceptance, remaining Delta stages and P7/P8 remain
  required. No application dependency/SDK or native row adoption is included.


### P5b-1 — selected Iceberg JSON metadata (305cd0f5 functional/minimum; fresh37454827/main638 scoped smoke verified)

- Add the v10 `iceberg` declaration, shell-free `prisena-iceberg` leaf, native
  adapter and `iceberg-development.json` through the generic plugin path.
  Parquet remains the default. The existing two-picker workflow supplies the
  local TableRoot and exact selected regular JSON member. Recognition checks
  the literal `metadata` directory; Open does not list, discover a latest file
  or follow declared locations/references. No official core/provider dependency
  or application Rust-floor change is included.
- Admit v1/v2 JSON only: source 64 KiB, depth 24, 4,096 syntax nodes, 256 items
  per container, 4,096 aggregate container items, encoded strings of at most
  8,192 bytes each / 64 KiB total, 32-byte number lexemes and 16 Mi work steps.
  One reusable field-ID Vec is bounded by admitted nodes; fields are unique
  within each schema. Duplicate keys (including escaped spellings), snapshot/
  schema/spec/order IDs, invalid recognized integer domains, inconsistent
  current-schema/snapshot/default-spec/order references, v3 and unsupported
  structured type shapes refuse before publication. Optional admitted missing
  collections remain unknown; v2 still requires nonempty schemas and a current
  schema ID. Expired snapshot parents/log targets may remain historical.
  Missing v1 schema IDs and absent current snapshot remain unknown; explicit
  current null/-1 preserve their source declarations. Empty optional collections
  count declarations only, establishing no empty table or active rows/deletes.
- Lexical and semantic construction use checked prior quotes followed by an
  independent capacity audit. Lexical scratch drains before semantic work.
  The semantic quote covers 2,048 bytes/node, four times encoded source strings,
  inline storage and field-ID scratch, with a 16 MiB quote cap; the native
  working ceiling is 32 MiB rather than an unconditional constructor bill.
  Raw captured bytes are counted once through the SDK. Original covered
  admission and the selected metadata descriptor survive lookup release until
  last covered alias Drop. Retained pages do no source I/O. Tables page 32
  declarations. Raw windows retain at most 8 KiB of original source at UTF-8
  boundaries, as original JSON or explicitly labelled continuous lowercase hex
  when Code cannot represent legal DEL/C1 bytes. Hex uses two digits per byte
  and at most 16 KiB; offsets continue to refer to the original source.
  Oversized or unavailable parsed cells retain exact source access.
- Historical private-parent checks initially passed leaf 9 in both JSON maps,
  native 7, Host 5 with Query off and on, conformance, frontend 2,397, build and
  strict leaf/native gates. The first Host run exposed test observations before
  actual asynchronous Session release; a one-shot release barrier now waits for
  the actual remove event with original last-alias/FD/bill-zero assertions.
  No Host/SDK lifecycle or timeout was relaxed. Earlier lexical Clippy failures
  and a sandboxed actool/CoreSimulator attempt remain recorded; the latter's
  normal-permission rerun passed without source/test changes.
- Two independent evidence findings produced genuine semantic RED/GREENs.
  Unknown nested integers outside serde_json's exact signed/unsigned domain,
  decimal and exponent numbers can be parsed floats; any declaration containing
  one is now unavailable as a parsed table projection while original raw bytes
  remain exact. Exact signed/unsigned integer projections keep renderer bounds.
  Recognized schema/current/snapshot-schema, field/element/map/identifier,
  partition spec/source/field IDs, column/partition counters and minimum-snapshot
  retention fit their i32 domains; snapshot/sort-order IDs, sequence numbers,
  times and retention ages retain i64. Existing sign/reference rules apply to
  both groups. Opaque unknown integers are not narrowed. Unchanged regressions
  fail against
  the prior production functions and pass with the fixes restored; exact raw
  number and wide i64 assertions are preserved.
- At private 34cd431c, focused leaf 13 in both JSON maps, native 9, Host 5 with
  Query off and on, declared-operation conformance, strict leaf/native and a
  normal production-feature check pass. The real Worker recorder emits 14
  retained projections, zero row windows and no Query; all 207 other-format
  recordings stay byte-identical. Generated index and production Open/Page
  decoders accept the recording. Iceberg-only/development bundles pass.
  Browser presentation passes System/light/dark at 1280×720 and raw-source
  scrolling at 400×270, including exact 9007199254740993 and expired history ID7,
  without console warnings/errors. This is recorded-data presentation, not
  native evidence. The fixture fits one page/window and proves no multiwindow
  acceptance.
- Public-main code checkpoint 80722c9a imports the 44 source paths on actual
  merged bridge #718 at 3c2b251f, after B1 #716 and normalization #717. Existing
  metadata/covered APIs suffice independently of pending runtime/actual-context
  work. The unchanged main generator regenerated six outputs and its 12-output
  check passed; private runtime/CSV/Delta changes were excluded. Subsequent
  public fixes and actual-parent automated verification are bound to 267f430b
  below; historical private focused results remain separate.
- Review of public 9e034b3a found a Standards P3 glyph-resolution coverage gap
  and a Spec P2 in present legacy partition field IDs. Four focused legacy-ID
  regressions against the original functions actually produced 1 pass / 3
  semantic failures, zero ignored. f01c7a66 shares one borrowed, allocation-free
  positive-i32/duplicate/last-ID helper across modern and present legacy IDs;
  absent optional legacy field IDs remain absent. The native test now resolves
  glyphs from the outline, landing/deferred pages, every retained section and
  raw source through the existing catalog. This closes the missing glyph-
  resolution test coverage.
- The first public Bun attempt recorded 2,397 pass / 1 fail because its
  recording-format assertion still listed five plugins. 267f430b includes the
  sixth Iceberg recording in the existing discovery/validator replay loop and
  refreshes only the real public Worker source revision in Open. The real
  14-projection, zero-row-window/no-Query recording remains distinct from
  browser presentation and native GUI acceptance; all 207 other recordings
  remain byte-identical.
- The earlier workspace attempt was deliberately SIGINT-stopped at 91.381s
  to prepare the review fixes; it is not recorded as a test assertion failure.
  The first final Worker matrix reached the 8 GiB disk guard and was interrupted
  by SIGINT at 300.494s with source, active binary pair and 207 recordings intact.
  Only the idle merged #716 cache was cleared. The full original command then
  passed as reclaimed-12 in 528.117s, without changing profiles, limits or test
  parallelism. Both interrupted attempts remain preserved.
- At exact public source 267f430b41efc48369fb1e7ade88108dabad20d2 on actual
  merged #718 parent 3c2b251f, all 22 final automated commands pass: leaf 17 in
  both JSON maps, native 9, targeted Host 5 with Query off and on, conformance,
  production-feature and preserve-order strict checks. Workspace tests pass
  1,539 with 24 pre-existing ignored in 272.572s; workspace strict passes in
  58.736s. All 26 Worker selections pass tests and strict checks. Bun passes
  2,398 / 0 failures across 208 files in 42.336s; build passes in 16.588s and all
  15 frontend selections in 31.090s. Wire has 98 current schemas / two matching
  generated outputs; Host graph, all 12 declaration outputs, 114 current marks,
  ORC source 60/18/4 and Avro source 30/7 pass. Each command's 47-path
  source/API/lock guard has equal pre/post hashes, as do its active #715
  binary-pair observations and 207 other recordings. At completion all 53
  changed source/document/recording paths match the fixed 267f430b checkpoint;
  these observations adopt no private runtime context or native capability.
  The evidence is retained in
  `/tmp/prisena-iceberg-json-main-gates/FINAL-RESULTS-267f.json`.
- Independent Standards and Spec source reviews at 267f430b each report zero
  remaining findings. [Draft #719](https://github.com/prisena/prisena/pull/719)
  is the JSON-only publication candidate and at this historical point stayed
  draft pending native acceptance, later recorded separately below. All
  automated results above bind source
  267f430b, not native application/UI or confined acceptance.
- A later P2 raw-byte audit of source 267f430b / document head f96ae523 found
  literal DEL and C1 controls are legal JSON, but putting that original window
  directly into Code failed the model's text policy. An admitted document could
  Open and then fail its raw fallback with `documentInvalidText`. The real
  rawcontrol-25-red run executed five tests: 2 passed / 3 semantic failures,
  zero ignored, eight unrelated filtered, exit 101 in 20.991s. Original
  production was unchanged; ordinary UTF-8/raw and invalid-offset assertions
  were retained. Escaped control spellings had not covered literal source bytes.
- Source 8dc8fbb690ea61b6c086cdb9340815d5a8bb49bb keeps representable windows
  as original UTF-8 JSON. Otherwise the same retained raw operation emits
  `Captured bytes (hex)` with `language: text`, using existing `hex_of` to
  preserve every original byte as continuous lowercase hexadecimal. Window
  offsets, UTF-8 boundaries and next/previous links stay source-based. An 8 KiB
  source window expands to at most 16 KiB, exactly the existing Code bound;
  `2 * RAW_WINDOW <= MAX_CODE_BYTES` is asserted at compile time. No JSON is
  rewritten and relabelled as original. There is no new capability, wire type,
  source I/O, permission or Session/Open account.
- Open's `open_working_quote` covers the landing Document only and is not a
  retained raw-call reservation. The raw call bounds one at-most-16-KiB String
  plus existing fixed page/navigation and bounded serialization under the
  existing 2 MiB response cap and retained-operation concurrency. The expansion
  bound grants no additional source authority or allocation credit.
- Four new raw regressions bring native unit tests to 13. The five targeted raw
  tests, native 13, Host 5 with Query off/on, leaf 17 in both JSON maps,
  conformance and production recording decoder pass for the fixed source.
  Ordinary JSON/UTF-8, exact byte reconstruction for normal/hex windows, full
  8 KiB/16 KiB boundaries and a split multibyte character are covered without
  weakening old assertions. Independent Standards and Spec reviews at 8dc8fbb6
  report zero remaining findings. Those focused results are separate from the
  corrected full verification below and grant no native acceptance. The earlier
  all-22 267f430b gates and f96ae523 status/review closure remain bound to those
  past revisions.
- The follow-up workspace suite at 8dc8fbb6 passes 1,543 with 24 existing
  ignored in 207.504s. Its first strict attempt exits 101 after 3.718s on the
  new regression helper's chunk API idiom. a9ec61e9 changes only that test from
  `chunks_exact(2)` to fixed-array `as_chunks::<2>().0.iter()`, preserving the
  even-length assertion, production bytes and all semantic assertions.
  Formatting, five focused raw tests, native 13 and strict checks pass at a9ec61e9;
  its strict run takes 1.958s. This is a test-only style correction, not another
  production or raw representation change.
- Corrected raw verification passes all 23 listed commands with explicit mixed
  source binding: the 1,543 / 24-existing-ignored full workspace result is at
  8dc8fbb6 (207.504s). The test-only a9ec61e9 change has identical production and
  leaf README bytes, with the original even-length assertion preserved. No
  second full workspace run is claimed. Formatting, raw 5, native 13 and strict
  (1.958s), all 26 Worker tests/strict selections (357.287s), wire/Host graph,
  Bun 2,398 / 0 failures (43.774s), build (16.383s), 15 frontend profiles
  (31.128s), declarations, marks and source verifiers pass at a9ec61e9. Leaf 17
  in both maps, Host 5 with Query off/on, conformance and decoder results remain
  bound to their recorded 8dc8fbb6 runs. Each command's own 47-path guard has
  equal pre/post hashes, as do its #715 binary-pair observations and 207 other
  recordings; the completion's 53-path closure matches a9ec61e9. The two heads
  are not assigned the same hash. Actual commands/timings are retained in
  `/tmp/prisena-iceberg-json-main-gates/FINAL-RESULTS-raw-controls-a9ec.json`.
- The separate #715 predecessor has now passed closing its four Files and six
  Runs, source FD zero, normal Quit and process reaping; that cleanup is no
  longer a blocker. It supplies no #719 native acceptance.
- After alignment onto merged#715 main6fa21acf, clean305cd0f5 produces the actual
  paired Parquet+Iceberg application in216.144s. Both real Iceberg confined tests
  pass: explicit member/refusal/recovery, and complete retained mixed-hex/JSON
  reconstruction after source deletion. Current984db983 changes only a test
  condition among the1808 app build inputs; a deterministic synthetic fixture
  generator and provenance explanation are outside that build-input set.
- The existing Parquet crash/capture suite initially has6 pass/1 real
  StaleStateRevision failure. A test-only wait observes Failed and Retryable
  before caching the state revision; production revision checks remain intact.
  The unchanged pair then passes all7 confined Parquet tests. Source analysis
  supports a permitted recovery transition; the exact scheduling interleaving
  was not directly observed.
- Current984db983 passes workspace1548/24 existing ignored (216.379s), strict
  Clippy (46.445s), the full26 Worker matrix (309.057s), wire98+2, declaration12
  and formatting. Two earlier matrix attempts stop at the disk guard; their
  exit-2 results remain interruptions, not passes. Per-command1810 source
  guards and the native binary pair remain unchanged. Standards984db983 has
  zero remaining findings after fixture provenance; Spec305cd0f5 has zero,
  with an independent review of the test-only Retry observation correction.
- The [scoped functional native record](research/iceberg-json-native-verification-20261024.md)
  binds the new pair, selected older metadata, exact wide Snapshot ID, three
  Properties pages and three raw windows, System/light/dark hex, retained
  reads after mutation, fresh selected-member refusal and restored acquisition.
  GUI AX confirms a256-byte hex prefix; confined tests independently prove
  complete reconstruction. Native Parquet Preview/COUNT6000, four Plan phases
  and255 Profile observations pass; the completed Run survives File close.
  Source FDs reach zero on the same live Host/two Workers before normal Quit
  reaps all three. Fixture contents and both binary hashes remain unchanged.
- A later third cohort at the same305cd0f5 pair completes native400×270
  presentation: Host79856/Iceberg80205, macOS size400×270 measured at start/end
  and JPEG800×540. Overview/raw scrolling, actual inner hex horizontal drag,
  exact Snapshot9007199254740993 in AX with table scrolling, and
  System/Dark/Light/restored-System captures pass. Properties are explicitly
  temporarily unavailable at this size; no minimum-size Properties view is
  claimed. The inherited empty Bottom Panel was explicitly hidden before
  Document inspection. File close leaves those same two processes alive with
  source FD0; normal Quit then reaps both, with five input and old-pair hashes
  unchanged. The first functional cohort38699/45850/48522 stays unchanged;
  empty Start Host48712 is a separate second cohort. The three old2560×1410
  minimum-named images remain failed attempts. The source-bound record keeps
  these cohorts separate.
- After the main638 alignment and minimum-document commit, fresh source
  37454827 builds a new ordinary Parquet+Iceberg pair in206.375s. Exact
  confined commands pass Parquet7/Iceberg2, zero ignored. A new native cohort
  Host85023/Iceberg85128/Parquet85287 verifies the selected controls member and
  exact Snapshot9007199254740993, raw0 UTF-8/raw8192 hex, and Parquet COUNT6000/
  four Plan phases/255 Profile observations. After both Files close, the Run
  retains6000/255. Source FDs on the same live three processes change
  0/2/1 → 0/0/1 → 0/0/0, then normal Cmd+Q reaps all; five original inputs and
  new-pair hashes stay unchanged. New raw screenshot800×540 measures pixels
  only; no new macOS minimum-frame measurement, theme/mutation repetition or
  GUI Preview row window is inferred. Original305 full/minimum and984/main6fa
  automated records remain separate. Full standard-suite results and final
  document review remain separate publication requirements.
- Manifest/list/data/delete interpretation, active-file/delete counts, Preview,
  Query, Generate, wider P5, P6 rows/deletes, remaining Delta stages and P7/P8
  remain required. This slice is intermediate JSON metadata delivery, not
  completed read-only Iceberg support.

- Later main alignment37981f8e follows excluded-core#720/main804761b2. It keeps
  54 of the reviewed16f6a629's58 changed paths byte-identical and preserves both
  stages in four overlapping owning documents; all26 nonoverlapping upstream
  files equal main. Native build guards differ from305cd0f5 only in seven docs
  and the known test-only Retry condition; both binaries remain unchanged.
  Original tests/native observations stay bound to984db983/305cd0f5 onmain6fa;
  this source equivalence check is not a new full test/native acceptance. The
  [scoped record](research/iceberg-json-native-verification-20261024.md) gives the
  exact alignment. At that historical alignment the native minimum-window gate
  was unfinished; the later separate305cd0f5 cohort closes it, not the rebase.

### Caller-local Iceberg/OCF Value keys — scoped verification complete

- PR #723 locally restricts decoded `$serde_json::private::RawValue` and
  `$serde_json::private::Number` before Value construction and semantic/schema
  funding. Escaped/later/nested keys refuse; string values/suffixes and neutral
  defaults remain admitted. Comparisons use existing work; ceilings, original
  causes/owners, source/Raw authority, dependencies/features and None profiles stay unchanged.
- Separate vertical RED→GREEN, actual feature/codec/source/cohort checks and both
  independent consumer tests/strict/requested-Layout policies pass. Header.errors
  covers the new policy message without Schema payment. Full 13 standard gates,
  complete 26-selection Worker matrix, Bun 2398 and exact paired 7/1/2/1 pass.
- Fresh source `2cd0093c` five-format native regression refuses both keys through
  Avro/Iceberg, samples zero source FDs during each refusal and recovers in the same
  Workers. Avro/Parquet/ORC Preview and SQL, Iceberg selected metadata/Raw, Delta
  checkpoint Overview, retained Runs, zero source FDs after closure and normal Quit pass.
  The [verification record](research/value-key-guards-verification-20261024.md) binds
  actual results and limits; historical #719/#721/#722 identities remain separate.
- Complete still excludes raw/AP. This follow-up adds no table-provider/row,
  Iceberg/Delta Preview/SQL, official OCF provenance or full read-only migration
  authority. Broader dependency and table-row stages remain required.

### Intermediate Delta dependency/SDK selection — scoped verification recorded

- Owner-approved ADR-0209/0211 now have their exact accepted policy records.
  Native Delta selects inventoried core 1.1.2, defaults false, datafusion/rustls,
  through the root patch; ten engine-dependent manifests move to Rust 1.95,
  while tested 1.98.1 and unaffected leaf/Host floors stay unchanged.
- Controlled root resolution starts from 693/a42 and produces 751 packages
  (717 registry/33 local/1 Git), lock 2773662f. Only alloc-stdlib 0.2.4→0.2.2
  replaces an old registry identity; the other 659 and both Iceberg locals survive.
  Lock identity/edge review and selected compiled-unit qualification are
  recorded separately; fresh core and scoped paired/native compatibility pass.
  This slice merged in [#724](https://github.com/prisena/prisena/pull/724) as b761d52a.
- The SDK adds pure `funded_source_declaration_bytes<F>()` and known two-backend
  Notify/Semaphore costs under original P. The existing planning getter stays
  unchanged. Original source inventory/manifests/licenses/patch, 15 core source
  files and public 213-line multipart regression are preserved.
- #723 caller-local JSON restrictions remain a merged prerequisite with their
  own acceptance. The repaired SDK units pass both actual backends. Workspace/
  strict pass at b454be9d; the other eleven standard gates, including the complete
  26-selection matrix, pass at46d4f28a. That source changes only a test and its
  record, and the old workspace Worker units exclude that test. Snapshot18,
  OCF20, reader9 and seven supported actual Complete cohorts also pass at46d4.
  These source bindings are explicit; the thirteen gates were not all rerun at
  one head. Fresh independent core default43/checked-data82 tests, both strict
  modes and both format gates pass at46d4 using tested1.98.1; no actual1.95 run
  is claimed. The new same-source pair passes confined7/1/2 and in-process
  conformance1, real Parquet/ORC/Avro Preview/SQL/Plan/Profile, Delta/Iceberg
  metadata, recovery and File/Run/normal-Quit lifecycle checks. This slice
  merged in [#724](https://github.com/prisena/prisena/pull/724) as b761d52a; exact GUI limits are
  in the verification record.
- Current metadata code does not invoke the provider. All six production local
  profiles stay None; Delta remains Open+MetadataPreview. Row/Some-profile,
  complete P/W/consumer budgeting, remote/catalog and distribution acceptance
  remain separate. No Rows WIP or wider source/network authority is imported.
- The [verification record](research/delta-provider-dependency-adoption-verification-20261024.md)
  preserves initial failures/repairs, split-source standard results, component
  limits, core public Layout gate=false/kernel Scalar alignment16, the new pair
  and scoped GUI results, with the slice merged in [#724](https://github.com/prisena/prisena/pull/724) as b761d52a.

### P4 prerequisite — fixed Preview Limit source components (scoped verification recorded)

- On merged #724 main b761d52a, the named source quote now takes actual offset:
  offset 0 requires 2 FSC/Exec/OnceLock and 1 source Properties; positive offset
  requires 4/4/4/2 because the pinned rule recursively visits its rewritten child.
- The first actual 6/1 RED and independent source diagnosis remain preserved;
  the repair changes the quote and original-q admission, not just an assertion.
  Focused-02 passes 7 tests, zero failed/ignored; fresh core default 43/checked 89,
  both strict modes, source/cohort/format/diff pass on their frozen WIP source.
- Original 96 MiB fixture/Frame/payload/Weak assertions, global kernel Scalar <=8
  refusal and multipart 213 lines remain. Source provenance is a separate caller
  obligation; these finite parts do not buy queue/W/framer/errors or total budget.
- The ten root/application gates pass across explicitly bound sources: original
  workspace 1,569 passed/24 existing ignored and strict, then eight fresh gates
  including the full 26-selection Worker matrix/strict. A legal submit/fault test
  race and its later identity-conversion lint failure remain recorded alongside
  the single-function test repair; production and source quote inputs stay equal.
- The clean 48d7 source-bound pair passes actual confined 7/1/2 and separate
  in-process conformance 1, scoped Avro/ORC/Parquet Preview/SQL/retained Plan/Profile,
  raw-key refusal/recovery, ORC revision recovery, Delta/Iceberg metadata and
  bounded byte-prefix checks, File/Run source-FD release and normal Quit. The
  release Worker is freshly compiled and byte-equal to #724; this does not prove
  invocation of the new source quote or activate rows. The proof records this
  run's exact limits and the cases not repeated.
- This prerequisite merged in [#725](https://github.com/prisena/prisena/pull/725)
  as 1069d183. Original source/native results keep their earlier identities.
  Production profiles stay None and Delta stays metadata-only; local Preview/SQL
  and the wider Delta/Iceberg migration remain required.
- [Source proof](research/delta-preview-limit-source-proof-20261025.md) binds
  the first failure, offset repair, actual traces, source policy and remaining gates.


### P4 prerequisite — logical source components and current central origin

- On merged #725 main 1069d183, SDK owns the existing actual Session/task
  constructor and an identity borrow of original 48 rule Arcs plus planner. Worker Job/account
  authentication, actual runtime/pool, config clone count and join order remain.
  Same-named foreign rules/config and busy-state controls refuse; original-Arc
  restoration passes, without claiming generic no-mutation history.
- Test-only logical components retain the ordinary Analyzer/default25 pipeline,
  original resources and owning Snapshot check. A new small-N merge probe first
  exposes a real 416/480/544 versus 584/592/600-byte underquote; the named
  destination qualifier growth is corrected. A separate negative-rule fixture
  initially changes ConfigOptions via builder COW; restoring only the original
  config and asserting config/runtime/planner identity isolates the rule test.
- The repaired current parent module passes 30/0 failed/0 ignored (Snapshot18,
  logical10, origin2), bound to its frozen source. Both RED binaries/records
  remain preserved; independent origin source audit reports zero findings.
  All ten automated checks pass at the same frozen source, including workspace
  1,569/strict and the complete 26-selection Worker matrix/strict. The first
  matrix disk-guard interruption is retained; cache cleanup changes no source,
  lock, compiler flag or profile.
- The clean 0c302 current pair passes confined 7/1/2 and separate in-process
  conformance 1, scoped five-format existing-caller/table-metadata GUI compatibility,
  retained Results/Plan/Profile, source FDs 10→4→0 on the same six live processes
  and normal Quit. All 12 post-GUI guards pass; the complete eighth pair is
  preserved. Exact source/byte-prefix/lifecycle limits are in the proof.
- This prerequisite merged in [#726](https://github.com/prisena/prisena/pull/726)
  as c5cd2a10; its execution/native results retain their earlier source identities.
  Production remains None/metadata-only; all nine logical Required families and
  complete-quote Err remain. That stage supplied no actual Delta provider fixture,
  whole P/W, Some, getter-invocation or Rows acceptance. Native compatibility does
  not complete the migration.
- [Source and result bindings](research/delta-logical-origin-components-20261025.md)
  keep each actual stage separate; this is an unfinished local read-only migration.


### P4 prerequisite — genuine reconciled logical provider fixture

- On merged #726 main c5cd2a10, a test-support-only bridge holds the original
  strict submitted-Open CoveredSession, captured bytes and recipe witnesses.
  Original-task P/C precedes genuine typed NoDV/NoStats seed/provider construction;
  the fixed DeltaScanNext config has all three flags false and no schema override
  or file column. The ordinary central Session/rules are retained.
- Nine finite shapes, two offsets and two rounds run 18 actual Jobs/36 logical
  rounds with held schema-Arc/callback/zero-scan assertions. View/override-origin
  and metadata controls refuse. The initial P1 lifecycle finding is repaired:
  positive work retains the legitimate Host File, then a separate release probe
  observes real sourceReleased refusal while opaque ownership retains its FD.
  Paid errors retain original C; last errors/opaque Drop separately release C/FD.
- Reconciled-02 passes 3 and parent-02 passes 33, both zero failed/ignored;
  selected five-format strict passes on source inventory 6bebe587…. Core-01's
  source/cohort/default 43/checked 89/dual strict/format/diff gates pass at its
  earlier 885d09f3… source with unchanged core inputs. Compile/lint failures and
  the initial review remain recorded. Ten application gates pass at the same
  final inventory: original workspace 1,569/0/24 existing ignored and strict,
  then the eight-gate retry including complete Worker matrix/strict. The first
  matrix disk-guard interruption and source-preserving incremental cleanup remain
  recorded.
- Actual offline resolution preserves all 751 package identities/checksums and
  default/all-feature unions, adding only the optional native test-support kernel
  edge. No new GUI is required for this cfg-only scope; #726's prior GUI retains
  its historical identity and does not validate the new fixture natively.
- Trusted fixture P=128 MiB/C=96 MiB is no production budget. All nine Required
  families/complete Err remain, with production None/metadata-only and no physical
  scans, Some, complete P/W or Rows acceptance. The local read-only migration
  remains unfinished. [Scoped proof](research/delta-reconciled-logical-fixture-proof-20261025.md).


### P4 prerequisite — original local unwind payment

- On merged [#727](https://github.com/prisena/prisena/pull/727) main 7661f65a,
  the actual blocking outcome can hold the same already-funded payment through
  original panic/discarded-outcome Drop. Payload dies before payment; weak
  handle/Account links break retention cycles and owner release stays outside
  slot/account/runtime locks. It creates no allowance or arbitrary-result owner.
- The explicit test-only genuine Delta fixture installs its original C payment
  before QueryTableReads/typed copies. The old uninstalled entry remains. Real
  Host probes cover panic with naked provider schema, detached encoded-frame
  success, ordinary failure, cancellation, wrong Job/group/epoch, duplicate and
  late install, original payment/pool/account zero and separate source-FD last Drop.
- On source inventory 382fa72a…, runtime-02 passes 3, host-outcomes-01 passes
  3 tests/five submitted Jobs, parent-01 passes 36, all zero failed/ignored, and
  selected five-format strict passes. Workspace 1,572/0/24 existing ignored and
  strict also pass. The combined ten application gates pass at this same source,
  using the initial two commands plus the final eight-command retry. Two earlier
  Worker matrix disk-guard interruptions (390.329/98.565 s) remain non-passes;
  source-preserving idle incremental cleanup permits the complete 330.945 s
  matrix/strict retry. The clean 122ef source-bound build, actual confined
  7/1/2 plus separate in-process conformance 1 and scoped native regression pass.
- Native compatibility covers Avro/ORC/Parquet Preview/SQL, failure/revision/held-
  cancel recovery, Delta/Iceberg metadata and sampled Bytes/Raw, and Parquet
  Generate/readback. Keep Preparing cancel, normal 6,001,215-row completion and
  actual Generating cancel at 614,400 processed rows distinct; the final same-
  Worker recovery returns 25/300. Seven Files close with Runs retained; actual
  retained Results/Plan/Profile remain, then all 12 Runs/four generation tabs
  close and the same five Workers have source FD0. Host keeps one generated-
  parent DIR until normal Quit; all six recorded PIDs then disappear. The ninth
  complete pair is preserved. Bun adds 2,398 passes/0 failures on the same head.
- Open/LiveRead have no execution timeout; the real Tokio timeout/abandoned-output
  probe is framework mechanism evidence. Moved ordinary result/failure aliases
  need their own payment. New control/handle/backend requested-Layout remains
  unqualified for native P/W; producer stop/drain/final Required is still separate.
  Production stays None/metadata-only, all logical Required/complete Err remain,
  and no Some, physical rows or complete budget is admitted.
- [Source/result proof](research/local-unwind-payment-proof-20261025.md) keeps
  actual source inventories, scoped native compatibility and PR review separate.


### P4 prerequisite — original Delta constructor inputs

- On merged #728 main f7b8ca81, six test-support/test paths prepare canonical
  file-URL geometry and official borrowed Protocol/Metadata/Add inputs from the
  same immutable covered replay. Complete log<=32,768 and schemaString<=8,192
  remain independent prior domains; all ASCII controls refuse before C.
- Exact tags preserve missing/null=>None, {}=>Some(empty), real values/nulls via
  a shallow original-byte presence check after original C, without full Action/
  CommitInfo trees. The first fixture-null RED and the later tags-fidelity defect
  and repair remain recorded; leaf-02 green is not final fidelity evidence.
- At that prerequisite's tested source, a Unicode/space Host root failed source-
  extension admission. Its five-root diagnostic recorded the ASCII-token limit
  and restored its temporary test exactly. Literal-percent/#/? ASCII root and exact
  schema8,192 pass real submitted-Open/central constructor; pure space/Unicode URL
  units grant no native path authority. Host source-authority/token validation
  and Required source fences stay unchanged; private fixture guards narrow inputs.
- Independent review requires two more genuine leaf controls: missing field
  metadata reaches the constructor guard and refuses; legal other-name control
  passes while region/Region and region/REGION refuse. Missing nullable is already
  leaf-rejected. These add tests without changing producer/validator behavior.
- Earlier54ec leaf34/Host2+child1/parent38+child1/strict and workspace/strict
  passes retain that source. Its Worker matrix was deliberately SIGINT-stopped
  to add the controls, not a disk stop/test failure or complete standard pass.
  New912e leaf-04 passes36/0/0, constructor-03 passes2/0/0+fresh child1/0/0,
  parent-02 passes38/0/0+child1/0/0 and selected strict passes. Workspace1578/0/24
  existing ignored and strict pass, but its446.660 s Worker matrix is stopped by
  the8 GiB disk guard; completed test summaries have no assertion failure, not a
  full matrix pass. Only45 idle Worker incremental directories are then removed,
  preserving26 test executables and223 named/7 RED/9 pairs/source/locks/flags.
  The same-source remaining-eight retry passes completely (matrix156.934 s).
  Standard-02's initial two plus standard-03's final eight bind all ten passing
  commands to912e; prior attempts retain their non-pass status. No fresh native
  acceptance is claimed; the pull-request record owns final exact-head review/
  publication.
- Accepted ADR-0209 fixed-cache policy applies: accessible SCAN_ROW_SCHEMA and
  PROTOCOL cold64 requests/8,542 bytes,warm0 observe only those forces. Private
  ARROW_HANDLER is not fake-forced. Full constructor C/error/Layout proof remains
  open;96 MiB is trusted fixture funding. Keep None/metadata-only, logical
  Required/complete Err and global Layout refusal; no Some/Rows/whole budget.
  [Input proof](research/delta-constructor-inputs-proof-20261025.md).


### P4 prerequisite — opaque native sandbox-token encoding

- [PR #730](https://github.com/prisena/prisena/pull/730), on merged #729 parent
  4e9245ab, source d3582574 fixes the private token's
  accidental ASCII-graphic grammar. The issued opaque UTF-8 String remains
  unchanged, nonempty, at most 2,048 bytes and NUL-free. Native authentication,
  READ_ONLY/READ_WRITE classes, descriptor pre/post binding and source/output
  scope remain. Valid shape alone grants no authority; forged-token OS refusals
  remain separate from malformed-shape rejection.
- Earlier focused/component/frontend results retain source f4b65b14. The only
  f4→8e9 projection is three cfg(test) core literals; production bytes are equal
  across that repair. Final workspace/strict plus all ten application gates bind
  8e9dbfc3/d3582574; the complete 26-selection Worker matrix/strict passes in
  215.227 s. Preserve the old-negative RED and three matrix interruptions
  (proactive headroom stop, continuation after failed cleanup preflight, disk
  guard) as non-passes. The first native build also stops at its 8-GiB guard
  after 241.459 s; the same-source ordinary retry passes in 59.374 s.
- The new exact pair passes confined 7/1/2 and separate in-process conformance 1.
  Native combined space/Unicode/literal `%2F#?` roots open Delta V9/checkpoint8
  and explicit Iceberg 00003/Snapshot9007199254740993, with original sampled
  Bytes/Raw and refusal/recovery. Avro/ORC/Parquet results, ORC mutation/Open
  Latest and held Query cancel/recovery remain real. The special-name Generate
  parent publishes nation, whose query returns 25/300 and Profile 256 on six
  operators; lineitem actually reaches Generating at 573,440 rows, then cancels
  without published/hidden output. The next nation query recovers 25/300.
- Seven Files close individually; retained original Run1/2/8 reopen Results,
  Plan and Profile (214/214/255 observations on six operators). After every
  Run/Generate tab closes, the same five live Workers have source FD0. Host
  retains one selected Generate-parent DIR, with source REG0, until normal Quit
  removes all six original PIDs. Both sets of 17 inputs, 223 named proofs,
  eight REDs and nine earlier pairs remain; the tenth complete pair is preserved.
  This is scoped native compatibility. Production NativePipeline stays None,
  Delta/Iceberg stay metadata-only, and complete constructor C, P/W, Some/Rows
  and migration closeout remain unfinished.


### P4 prerequisite — direct Delta constructor C candidate

- On merged [#730](https://github.com/prisena/prisena/pull/730) main4b01f4ba,
  the explicit test-support entry derives a direct-constructor candidate from
  the same original covered replay/root. The legacy V0/one-Add/empty-config,
  flat-schema and diagnostics-OFF guards precede construction. Original P
  reserves exact q before payment/control/URL/typed/provider work; separately
  paid SDK source headroom is not C. Warm q−1 refuses with zero observed
  allocations; positive genuine provider and paid first-error/panic lanes pass.
- Source review found a separately collected constants Vec and MapBuilder finish
  owners missing from the named coverage. Seven explicit families now cover
  cap4/cap8 Scalars, six field references, two five-child ArrayRef vectors and
  both maps' Field/name/slice/vector work, preserving the old seven terms. The original kernel47-byte String/Box
  and paid SDK cause retain their original owners through alias/Job escrow.
- Source151915ab passes constructor6 main+4 fresh-child summaries,31.253 s;
  leaf38/0/0,13.114 s; selected strict13.118 s. Independent core default43/checked89,
  both strict/source/cohort/format gates pass at6fac4dcb; subsequent1519 changes
  only three application test/fixture paths, with the entire core byte-equal.
  These results retain those earlier sources. A later independent finding adds
  two distinct five-child ArrayRef Vecs (160 bytes), without borrowing the old
  offsets-reset allowance. At af1b34a4, constructor-04 passes6 main+4 fresh-child
  summaries (89.664 s), with both live seed-owner addresses matched to their
  actual80-byte requests; selected strict passes34.246 s. Fresh core-02 passes
  all9 gates, including default43/checked89 and both strict modes. At7f8f349e,
  workspace1,583/0/24 existing ignored and strict pass; the unchanged full
  26-selection Worker gate passes720.279 s. Only25 already-completed, unused,
  unprotected Worker EXEs are reclaimed between selections (10.915 GB), without
  changing flags/targets/profiles or named proofs. Its8-GiB guard never fires.
  The other seven application gates also pass; all ten source-bound commands
  are complete. [PR #732](https://github.com/prisena/prisena/pull/732) owns final
  fixed-head review/publication, separate from complete-C and row admission.
- The same allocator now records up to512 Layout families with overflow refusal.
  Actual whole-entry observations include SDK and source-free cold access; they
  are not source-attributed C totals and are not compared to q or reduced by
  subtracting SDK. Real extreme filesystem mtimes were OS-clamped;12 boundary
  and7 Generic22-byte error cases instead exercise the same private checked
  helper, preserving multiply-first semantics. No actual filesystem/Job
  overflow-positive is claimed.
- Full constructor capacity/backend/family attribution and cold/private-first-
  access qualification remain open. All production None, metadata-only behavior,
  nine logical Required/complete Err and global Scalar-layout refusal remain;
  no Some/Rows/whole P/W or migration completion. No new native GUI acceptance
  is asserted; [Iceberg dependency PR #731](https://github.com/prisena/prisena/pull/731)
  progresses independently. [Source/result limits](research/delta-direct-constructor-c-candidate-proof-20261025.md).

### P4 prerequisite — held Add range-reader bridge

- Starting from verified #730 main `4b01f4ba`, the explicit test-support bridge
  joins a strict original `CoveredSession<DeltaSession>`/`BoundAdd` with the
  actual local Job/task and original Query P. Only the real funded-table factory
  supplies W, and SDK execution binding checks its exact original P. Private
  source/control types prevent substituting another generic physical control.
- The existing checked helper labels framing/footer as planning Metadata/P and
  column chunks as execution Data/W. SDK Bytes are returned without a second
  body copy. The opaque physical result preserves `first_physical_row` and its
  original `RangeBatchLease`; any cloned Arrow alias still requires that owner.
- A finite two-Row-Group fixture exercises actual submitted Jobs, callback
  geometry/64-KiB/storage boundaries, unknown Add refusal, active-production
  cancellation/source change, consumer Drop and separate last-lease/pool/account/FD
  cleanup. At `40d080dc`, 40 native-crate units and three Host cases pass; the
  first complete positive refuses `joint-working-bytes` because the test retains
  all output batches/leases. At `345c8cc8`, the bounded stream-consumption repair
  passes all four actual Host cases (4/0/0, 10.087 s) and selected all-target
  strict Clippy (18.145 s), without increasing helper or P/W limits. The first
  real RED and executable remain preserved. At `421c69ff`, workspace tests pass
  1,585/0/24 existing ignored; workspace strict passes after an idle-cache cleanup
  and same-source rerun of a disk-guard stop. Format, registration and import
  checks pass; independent Standards/Spec reviews have zero findings. The PR
  records final status-only checks and merge. These mechanism checks claim no
  new native GUI acceptance.
- Bridge/setup allowances remain explicit trusted fixture payments. Decoder
  limits are unchanged, new bridge/control/artifact Layout remains unqualified,
  and this is not the official provider physical handoff or a whole P/W bound.
  Production stays None/metadata-only; no Some/Rows or migration closeout.
  [Source and verification record](research/delta-held-range-reader-proof-20261025.md).

### Iceberg I1/I2 dependency selection — owner policy accepted, verification in progress

- On 2026-10-25 the owner accepted [ADR-0212](decisions/0212-adopt-inventoried-iceberg-core-and-provider.md)
  and parallel implementation. Exact core 0.10.1/property-macro and provider
  0.12.0 inventories are now selected by root immutable Git declarations/path
  patches; original manifests, source inventories, licenses and checked patches
  remain. Dependency work is independent of the Delta constructor slice.
- The actual reviewed root lock is 810 records, SHA604bf152…: all 718 old
  external identities/checksums remain, with 56 registry and three inventorypath
  additions. DF55.1/Arrow-Parquet59.3/object_store0.13.2, Rust1.95 minimum/tested
  1.98.1, allocator0.2.2/0.3.0 and prior source pins are unchanged. I1 and I2 TMP
  metadata pass separately; I2 adds only the provider plus core's empty default
  marker. Unfiltered offline I1's missing-Wasm-cache failure remains a non-pass.
- Application compiled artifacts/Complete/backend/Layout/P-C/W, complete checks
  and fresh paired native compatibility are still required. At dependency
  selection alone the factory remains JSON-only/None: no manifest/list capture,
  active data/deletes, Preview/SQL,
  remote/catalog/Generate or default-product promotion. Full P5/P6/P7/P8 and
  remaining Delta work are not completed by selecting dependencies.
  [Exact graph, feature and verification record](research/iceberg-application-dependency-selection-20261025.md).


### Iceberg I1 capture implementation — historical unwired checkpoint

- The native owning crate now has a direct, bounded selected-JSON → official
  TableMetadata → Complete manifest-list → actual Manifest-occurrence pipeline.
  It binds actual Job root/explicit-member authority, frozen bytes, parent
  length/spec/content and the SDK final source fence. Repeated physical members
  retain distinct actual parent normalization; no FileIO/cache/source fallback
  or data/delete-file read exists. Local references use bounded lexical mapping
  before descriptor-relative SDK capture. Legacy v1 manifests-array remains an
  explicit refusal in this intermediate official-reader path and still needs
  final feature reconciliation.
- Official writer/Header-metadata construction and EOF normalization request
  separate prior payments from the same caller. Normalization quotes can inspect
  the actual already-funded Value forest; compressed file length is not used as
  its expansion bound. Official nested StructType indexes are eagerly initialized
  while original metadata-construction payments remain alive, including the
  root's independently stored default partition type. Later clones/new types
  remain their own Job's funding obligation.
- At `e873fce3`, real Darwin native all-target `cargo check` passed in4.121s
  (477 artifacts, fixed source/lock), and shell-free leaf tests passed28/0 before
  that commit. Staged-payment/cache/V2 fixture code at `265fcc14` also passed
  the same real477-artifact all-target check in2.091s, with fixed source/lock.
  Real native-crate runtime tests at `47d9fe98` passed25/0/0 in390.143s (460
  artifacts, minimumfree9.838GB), including V2 list/manifest actual-parent
  behavior, EOF/current refusals, small blocks, nested-cache repeat lookup and
  explicit official-entry owner last-Drop. These remain finite trusted-fixture
  tests; their payments/System observations are not production bounds.
- The subsequent checked-source helpers read29 compiled private Layouts and
  independently audit immutable official capacities, including private maps,
  Vecs/accessors/caches. Their exact core patch now covers19 source files;
  original456 archive entries, manifests, licenses and modes remain. Archive
  and locked cohort scripts pass. New cold/warmed/alias zero-allocation and
  actual live requested-Layout retention tests are implemented but not yet
  successfully compiled/executed;47d9 results do not verify this changed source.
  The actual81bb runtime attempt exited101 during compilation:43 result-type/
  qualification diagnostics, no test execution. Isolated repairs use the
  intended inline Refusal result directly, without upstream Error conversion,
  and add the required field docs. At `3edf75a7`, real native-crate runtime
  tests passed27/0/0 in31.281s (460artifacts, minimumfree9.485GB), including
  pure-helper cold/warmed/alias refusals and retained-capacity coverage. That
  result predates the additional map-entry/SnapshotV2 Layouts and source-q modules. The source guide records required direct-
  serde/no-removal history and external compiler/allocator/cohort proof; target
  cfg is insufficient.
- The following input-owned source quotes and concrete original-runtime Control
  passed39 native-crate tests at `66262269` in5.055s (460artifacts): actual Writer Header, the
  unpartitioned flat primitive ManifestMetadata family (at most16 fields), and
  actual already-funded V2 list Values. Each requests its returned source q
  before its real constructor; Header/metadata tests now actually reserve that
  q, and q−1 tests exercise the same concrete Control. Cold state and Notify
  mutex initialization are observed separately from input payments. Earlier
  arithmetic/64-byte failures remain recorded; later style-only fixes and
  owner-transfer changes need fresh execution. No16MiB fixture fallback exists
  in this Control. TableMetadata now has an unexecuted borrowed positive V2
  quote covering actual snapshots/history/refs/logs, up to16 flat schemas of16
  primitive fields each, valid identifier fields and unpartitioned/unsorted
  default insertion. Its actual private SnapshotV2 element is the29th reflected
  Layout. Manifest's unexecuted positive quote covers V1/V2 actual parents,
  all six bounded metric maps, primitive Datum conversion, RawLiteral/drop
  projection, output Arcs and optional data-file fields. Their new real
  constructor/q−1 tests reuse the single existing allocator observer. Wider
  V1 lists/metadata, partitions/nesting/evolved bounds, full compatibility,
  constructor/error proof and complete capture remain required. The two existing
  fixed Apache validator regexes have a separate process/bootstrap review;
  forcing an empty match proves neither maximum cache capacity nor concurrency
  payment. No first Job may silently pay a permanent static as input storage.
- The concrete capture entrance now takes its source runtime only from the
  original Control, and creates private raw-body owners only after the SDK's
  actual committed metadata capture. A new covered publication path prepays its
  opaque pre-seal failure carrier and real retained facts Box, independently
  combines SDK/JSON/official capacities, retains old work through preparation
  and the source fence, then drains it before seal. The final facts contain no
  Open runtime, Job or deadline. On a post-seal refusal the entire uncallable
  publication drops before returning an independent error and original account
  owner; no late failure Box or extracted SDK payload is used. This changed
  source is not compiled/executed yet; early/mid/post-seal owning-failure,
  admission/alias lifetime and actual Host capture gates remain required.
- An explicit test-support adapter now submits the same complete capture and
  covered-publication code through actual Host-delivered root/metadata Jobs.
  Its fresh temporary fixture uses the existing official Apache writers, two
  distinct parent occurrences of one physical Manifest, and no data-file reads.
  Six new Host tests cover actual source/parent preservation and entry aliases,
  exact original carrier q−1, retained prepay cancellation, changed source after
  covered prepare, work-drained seal refusal and post-seal cancellation.
  Caller-owned observers stay outside facts; no Document or row evidence is
  fabricated. These tests are source only, not compiled/run or native GUI
  acceptance; at this source ordinary factory/declaration wiring was unchanged.
- At that checkpoint the factory and Document stayed selected-JSON only. Later
  normal Complete metadata wiring below changes ordinary Open behavior in source;
  its capabilities remain metadata-only. Complete source-derived official
  constructor/error/cold-bootstrap
  qualification, independent actual retained-capacity audit and original covered
  Session transition, real Host capture and native acceptance remain required.
  P5–P8, Rows/Preview/SQL and full local read-only migration are unfinished.

### P6 execution and held-row sources — unqualified implementation

- The additive SDK Fn4 entrance receives the actual execution TaskContext Arc
  alongside the same original W, retaining it only through real queued/running
  producer cleanup. Pure declaration/execution getters use the actual typed
  layouts and create no credit. Focused exact/one-less/real-Arc/queue tests are
  implemented; current source and both Tokio artifact profiles are unverified.
- A separate `capture_row_snapshot` now prepays at most4,096 live reference
  records on the original Open account, binds only live data/position-delete/
  equality-delete declarations through SDK Required descriptor observations,
  and checks real extents and role conflicts. Deleted paths are not opened.
  Final facts distinguish an absent row closure from a present empty closure;
  neither becomes an invented row count. The reference Vec joins the same
  independent retained audit and covered transfer. The metadata-only capture
  entrance and ordinary generated factory still read metadata only.
- A new explicit Host probe writes genuine Parquet data files, holds two live
  data members and leaves a deleted path absent. Its source-only test checks
  actual IDs/extents/FD lifetime and that only JSON/list/Manifest body bytes were
  captured. It has not compiled/run; observing a data descriptor admits no
  physical decoder. Position/equality-delete execution tests remain required.
- Official `FileRead` now has explicit call-site Metadata/Data propagation with
  a legacy-compatible default; real Parquet metadata fetching uses a separate
  metadata adapter and column/coalesced reads use Data. Boxed and counting
  wrappers forward the purpose. Independent real-writer routing/error/default
  tests are source only. Source/cohort scripts pass on the22-path exact patch;
  compiled API/source/allocator/independent gates remain outstanding.
- This does not admit the stock async Parquet materializer. The native actual-
  task metadata factory, complete original P/W bills, checked physical handoff,
  metadata/data lease closure, official delete/field-ID/partition semantics,
  register-before-scheduling task guards, actual stop/drain and final Required
  fence remain required. V1-list/metadata, nested/partitioned/evolved-bound
  compatibility and P7/P8/native acceptance are unchanged obligations. No
  production factory, Some/Rows, Preview or SQL capability is activated.

- P6 now has an opt-in stream constructor on the original official
  DataSourceExec, with a distinct original-P-prepaid stream/metrics owner per
  source build, passing the actual Task and same plan metrics; the default
  source route is unchanged and failure has no stock fallback. The native
  exact-member range adapter binds the actual local Query context/account and
  covered source, takes only callback-supplied original W, and uses the shared
  checked Parquet helper with metadata on P and column chunks on W. Its typed
  owner quote covers only its shell. Physical row ordinals and RangeBatchLease
  accompany batches. This source has not compiled/run and is not connected to
  the complete official projection/delete pipeline or production factory.
  New source tests cover real never-entered queue cleanup, counting/pending
  metadata role propagation, both delete descriptor roles, conflicting held
  roles/extents, final data Required mutation and row retained-transfer refusal.
  These do not complete full C/P/W, official metadata/error/task ownership,
  physical/delete semantics, stop/drain, P7/P8 or native acceptance.

- Shared typed-error conversion retains the original already-paid cause.
  The subsequent uncompiled inline route removes the experimental extra-core-
  task API and restores the official runtime. It reuses the existing SDK Fn4
  producer and the official manifest/entry predicates, delete-index/task
  construction, delete parsers/equality predicates, field-ID projection and
  transformation. The private captured binding has one inline claim; another
  binding must acquire another original-P payment. Checked errors retain their
  original cause without a late default error constructor.
  Native scan-local metadata binding now prepays original captured-product
  clones and concrete ReadyRead future/error containers on the same P before
  construction. Its exact one-scan callback-count lemma and q/q−1/alias/error
  qualification remain required. The execution retains that metadata owner in
  all checked range leases. None of this changed source has compiled/run, and
  it does not activate Rows/Preview/SQL or complete C/P/W/P6.

- New trusted-fixture source tests compare V1/V2 plans and execute delete/filter/
  projection pipelines over single-row physical batches, an empty FileIO
  inventory and an undriven runtime. They pre-decode trusted writer bytes outside
  execution and grant no native source/decoder authority. This source has not
  compiled/run. Final planning/delete/transformation P/W, empty-file schema-only
  preparation and every raw Schema/buffer alias, actual Fn4 factory, producer
  stop/drain/final Required, P7/P8 and native acceptance remain required. The
  existing SDK producer runtime/transport ownership remains its documented
  engine boundary. Rows/Preview/SQL remain disabled in the ordinary factory.

- Fixed `e0076de8` retained all810 resolved identities/checksums while adding only
  the already-present Arrow-buffer direct edge (no pool feature); default helper
  28 and physical helper120 tests passed. After the actual Arrow59 boolean-mask
  and published Runtime-import repairs, fixed `2a460a27` native all-target check
  and fixed `01a32854` two independent inline-reader tests passed. These results
  bind those sources and do not qualify later planning/cache changes.
- A subsequent uncompiled positive planning family prices real captured
  occurrences/data/deletes, private layouts, collection growth and A×D DTO copies
  on the original P. Move-only PaidScan and independent build/plan claims retain
  the same debit through private metadata/error/physical-output aliases. It only
  admits V1/V2, no official predicate, at-most16 flat primitive/direct columns,
  true-empty partitions and no name mapping; other families remain Required.
  It checks the actual schema Arc and zero-capacity FileIO config before using
  explicit known parallelism, keeping the stock OS-probe route intact.
- Disabled metadata cache now has no Moka object/bootstrap; enabled cache behavior
  stays on its original route. New source tests cover actual constructor counts,
  cache hits/reloads and one-shot planning/source prefixes. Whole Table/provider/
  expected-schema P, official deletion/transformation W, actual Fn4/filter/limit
  semantics, final schema/buffer/error aliases, native acceptance and P7/P8 remain
  required. Ordinary factory Rows/Preview/SQL remain disabled.

- The next source-only slice prepays immutable Table/provider/expected-schema
  construction on original P for five flat scalar types. A concrete payment
  keeps the actual constructed metadata/schema and is mandatory in the inline
  scan owner; the paid scan itself binds its exact captured metadata reader.
  The official snapshot conversion has an additive synchronous entry, and an
  explicit Unsupported filter policy leaves SQL WHERE ahead of LIMIT. New
  quote/debit and original-plan semantic tests are written, not run. This is
  a constructor subtotal, not complete scan P, official working payment or
  actual Fn4 qualification. Ordinary Rows/Preview/SQL remain disabled.

- The next source-only P6 checkpoint connects a concrete NativeReader to the
  original planned ExecutionSource and mandatory prior-W processing callbacks.
  The official serial task/process stream runs within the existing funded Fn4
  producer, with no extra runtime, scheduler task or physical plan. Its first
  positive family is identical five-scalar full projection; a sealed registered
  zero-column branch decodes real physical input and preserves its actual row
  count. Empty-schema P is registered before use in a result-only schema escrow
  and transported through the separately verified Query result-owner marker.
  Expected-schema construction alone grants no read or alias authority.
  Each reader/startup/stream/task/batch/forwarding/error shell obtains its own
  original payment before construction. Unexpected Pending is a prepaid typed
  refusal and drops the real stream. New source and seven W tests are not yet
  compiled or executed; two core position tests also need explicit selection.
  General projection/evolution/defaults/casts, position/EQ delete qualification,
  scan-constructor P, full source/artifact/cohort/Required/drain/native gates and
  ordinary factory activation remain unfinished. This finite implemented family
  does not narrow the complete local read-only inspection/Preview/SQL goal.


### P4 prerequisite — finite direct constructor C qualification

- On #733 source `421c69ff`, the original held-input C caller receives a complete
  finite source ledger and separate terms for both partition-reference sets,
  physical/default visitor scratch, canonical StructData field vectors, validation
  MapType owners and the independent percent-encoded Scalar String request history. Typed Metadata/Add
  text and explicit recipe URL storage have separate source dimensions.
- Existing genuine maximum q/q-minus-one Jobs now directly observe constructor C,
  SDK original P and the real fixed Arrow-handler first access. The source-free
  region ends before user-dependent create_many; no total<=q or SDK subtraction
  supplies the source proof. The combined real data filename checks raw Delta
  log encoding, leaf/typed Add decoding and genuine seed re-encoding. Actual
  Required-prefix probes preserve the original typed error/C through last alias
  Drop and real Job cleanup, with no source gate or retry bypass.
- At `f83a3bd8`, the eight direct-constructor cases and four fresh children
  pass with default stacks, as do 1,585 workspace tests (24 existing ignored)
  and selected strict. `7bd072fd` passes full workspace strict after rustdoc
  and test-module placement fixes. Independent fixed-source reviews find no
  mechanism defect; results retain their actual heads.
- The independent checked harness first exposes nondeterministic metadata-site
  coverage, then a genuine selected-file conversion that erased the original
  paid error. A real selected-file path preserves every old typed/P/last-alias
  assertion and all three consumer sites. At `91547333`, the existing owning
  carrier fixes that conversion with no new Layout/limit; default43/checked89,
  both strict modes and both format gates pass. Original RED logs/executables
  remain preserved. Full application/combined-cohort gates are separate.
- Full Query P/W, nine logical Required families, global Scalar refusal,
  production None/metadata-only and Rows remain separate.
  [Call tree, capacities and first-error ledger](research/delta-direct-constructor-c-source-ledger-20261025.md).

### P4 implementation checkpoint — original-P/C/W checked whole-file source

- The test-support source composes the same strict Delta Session/held Add,
  submitted Job/Task, constructor C and original P-backed SDK reads with an
  official DeltaReadContext/custom FileSource/SDK Fn4 producer. Framing/footer
  and column reads retain original P/Metadata and W/Data roles. Individual
  Arrow buffers and synthetic file-id keep the original physical lease; COUNT
  still reads a real row carrier.
- New source tests cover ordinary Preview/SQL with original Task, producer
  join/final Required, alias last Drop, account-zero and FD lifetime. These
  tests have not run at this checkpoint. Input-bound source/control parts
  replace the old 128-MiB constructor-side allowance in this join; separate
  finite planning/execution fixture grants remain explicitly unqualified.
- The [composition record](research/delta-row-source-composition-20261025.md)
  owns the call tree, fixture grants and remaining complete P/W/correctness
  matrix. This does not close the nine logical Required gates, enable a
  production profile/Rows, or shrink approved DV/mapping/checkpoint/partition/
  evolution scope.

- Follow-on source prepays the official Delta batch projection from its real
  source token's original W and attaches the same receipt to generated buffers,
  including partition-only outputs. Four string/NULL/empty/literal-null cases
  are added as unexecuted test source. The first two admitted-Host attempts
  remain 1/3 RED before callback (compiled-manifest filtering, then an invalid
  underscore Function ID); the record preserves both and the narrow repairs.
  No production EngineExecution/Rows or complete-budget claim follows.


The next additive test-support source uses current concrete NoSubscriber plus
tracing/log OFF for the same original constructor, preserving the legacy ever-
flag refusal. It adds fail-closed foreign/reentrant controls and two actual
Delta Jobs on one Host/File Session, and corrects derived String payload growth
to use the original partition UTF-8 extent. These are unexecuted follow-on
sources, not inherited constructor/native qualification. Controlled resolution
of the existing tracing-core direct test-support edge and the applicable actual
checks remain required. Production profiles/capabilities and complete P/W/Rows
status are unchanged.


### P4 source preparation — one normal-factory checked binder

The native Delta implementation now places the original held-input constructor,
source/P-W accounting, checked file reader, projection ownership and Query guard
in a private `checked_rows` module. The generated adapter's existing table hook
calls that one binder only after its current source policy requests strict rows.
The normal policy remains metadata-only, with no declared Engine/DataPreview,
LiveRead profile, Some or Rows. The test-only ordinary Query contribution now
uses the same generated wrapper rather than a second binder/root selector.
Legacy fixture names remain test-support aliases; inboxes, trusted C/range
allowances, observers and negative constructors are absent from normal builds.

A private local policy fixes P48MiB, native-preparation8MiB, per-sourceW96MiB and
classified read ceilings4MiB/8MiB/12MiB. These are caps, not margin replacing a
source proof: each real request still prepays its typed subtotal on the original
ledger and refuses when it cannot fit. Native preparation checks its full prefix
before allocation. The original covered input/current Job/Task/source matching,
producer stop/join, final Required and source-free result/alias owners remain.
Open retains and audits its original source/query revisions in all builds; the
adapter forces only the two ADR0209 accessible fixed caches, never user schemas
or private ARROW_HANDLER. Existing kernel/url/tracing-core edges become ordinary,
with direct bytes and explicit helper physical selection; locked resolution and
per-mode compilation still need Root's actual verification.

This preparation has passed generator-only lightweight checks, not Rust or
native acceptance. Previous fixed-source results are not relabelled for the new
normal/test-support layouts. The composition record owns exact scope and the
remaining multi-file/recipe/DV/mapping/partition/evolution/adoption checks.


The first normal-factory preparation2088 source had an independently identified
P2: final validation boxed its actual async state after execution without a
separate original-P debit. The versioned repair prepares that same real Future
before SQL, reflects the complete instantiated Future/lease wrapper with
size_of_val, reserves it on the query's original P, then boxes it. It captures
only the existing Scope Arc; Scope has no Guard/slot back-reference. A private
one-use Mutex slot is separately prepaid for its cold64B native request and
warmed before Guard publication, in addition to the actual larger Guard Arc.
Final validation only takes the existing future. A repeated internal take is an
invariant failure, with no source reopening, new allocation or fake result.
Future/source captures drop before their Box lease refunds; result ownership
still retains only schema/source-free payment. The original stop/join/Required
and error-category walk are shared without rebuilding a source or Task.

One new native unit is written for exactq/q-minus-one requests, zero-allocation
refusal/take, actual Box/cold-mutex Layout requests, repeated-take containment,
Ready-versus-Drop lifetime, future-before-payment destruction and pool0. It has
not run, nor have the actual revised Host16/16/fresh normal-mode/native gates.
Old2088 and its review remain preserved; no previous result is relabelled and
production metadata-only/None/Rows status is unchanged.

### P6 source checkpoint — actual position-parser failure lifetimes

One additional ordinary Host test family uses real nullable position-delete
Parquet bodies to reach the official NULL-path, NULL-position and negative-position
errors. It retains the same typed error and original reader/schema payment
through actual producer drain and the final alias, then checks source FD,
account and Session-admission cleanup. A fourth Job on the same Host reads an
unrelated legal position path and recovers the actual514 rows/SUM65792.
Borrow-only test observations add no source authority or ownership.

Independent review found no concrete source defect. This checkpoint has not
been compiled or executed; existing results retain their original source
identities. Rows/Preview/SQL remain disabled and full P6 acceptance is required.

### P5 source checkpoint — fixed validator process ownership

The two fixed Apache Avro validators now have a source-derived31,510-byte
permanent process bill and a constructor-only gate. Admission checks
allocation-free same-thread reentry before owner initialization or mutex wait,
and rechecks the original input control after waiting. Input allowances do not
pay for these process statics. Seven fresh-child modes cover first/repeated,
cross-thread/concurrent, insufficient input allowance, nested entry and poison;
fixtures are generated by the parent before each fresh child.

Independent source review closed the original reentry deadlock and found no
remaining concrete source defect. Private ABI bounds, the exact closed Worker
consumer set, actual child execution and full constructor/native qualification
are still required. This source checkpoint is uncompiled and installs no
Complete factory or Rows authority.

### Normal Complete metadata wiring — source implementation, acceptance pending

A source-only normal-factory slice now consumes the same once-captured selected
JSON for both compatibility classification and Complete metadata. The closed
`table_metadata::quote` source profile selects Complete for its supported V2
flat/unpartitioned family; V1 and other V2 declarations retain the existing
explicit JSON-only document and its warning. This preliminary source profile is
not the final approved local read-only scope. No source/constructor/codec failure
after Complete selection returns a JSON success or discovers a different file.
The current selected Snapshot is the only recipe. A subsequent source-only
packet explicitly selects `NativeZlibRsDeflateV1`, admitting Null and strict
raw Deflate from the same captured Header. Other compiled codecs still refuse
without JSON fallback. Broader metadata families/codecs remain required work.
This is a real ordinary-Open policy change, not a dormant feature or permission
inferred from compilation; adoption requires this round's accepting
source/artifact/backend/C and native gates.

The generated normal `IcebergAdapter` shares one SessionAdmission across its
JSON and Complete stores. The normal source inventory is prepared for at most
130 metadata members/133 descriptors and8MiB aggregate source bytes, while the
selected JSON still has its original per-file limit; retained/working ceilings
remain16/32MiB. This adds finite inventory bookkeeping even for a JSON-only
Session and remains subject to its frozen user retention policy. Complete
metadata captures no row descriptors or
bodies (`rows=None`); the ordinary LiveRead/provider hooks and Preview/SQL remain
unsupported. Its actual original Open account pays capture, overview, model and
encoding. The actual Open response receiver takes ownership of the already paid
encoded allocation before original working credit drains and unchanged covered
publication performs its final source fence/audit/seal. The published native
Session contains no old Open Job/control/deadline.

Complete deferred requests and legacy JSON/raw requests share the closed typed
router. All Complete-Session pages use the actual source-free current projection
account through encoded/result/framing last Drop. Legacy32-row declarations keep
their existing full JSON serialization and renderer bounds. A borrowed source
quote explicitly includes iterator storage, keys cloned before `skip`, full
selected declaration serialization temporaries, model/validation and bounded
encoding; Raw retains its original8KiB/continuous-hex windows. This does not read
a source again, clone a retained semantic tree or reuse the sealed Open account.

New source tests cover borrowed zero-allocation quotes, original q-minus-one
refusal, typed cancellation/source error mapping and original model/encoding
last Drop. New Host tests call the actual compiled generated factory, walk
Complete and legacy deferred links after removing selected/list/manifest files,
and require failed Opens for missing/corrupt references without a fallback
Session. These tests are prepared but have not been compiled or executed.
Bootstrap/compiler/artifact/feature/source-family C qualification, fresh confined
Worker/native acceptance, normal retained-response/cleanup regression and the
required full repository gates remain pending. No native acceptance or complete
Delta/Iceberg read-only migration is claimed by this source implementation.


The global SDK metadata-member ceiling is1MiB so it can contain referenced OCF
members. The one selected-JSON capture separately requests its original64KiB
limit; its admitted seed is moved without reopening the file. A source-review
repair removed an unintended64KiB global clamp. Additional actual generated-
factory Host cases prepare legal list and Manifest OCF files above64KiB and
below1MiB with the original Apache writer, reject each above1MiB with the SDK
length-limit code before Complete parsing, and retain selected JSON's64KiB
refusal. These new boundary cases remain uncompiled/unrun; they are not a new
constructor allowance or a codec/profile widening.


### P4 source checkpoint — one original V0 with multiple held Adds

At this earlier checkpoint, the checked native recipe admits0..16 active Adds from the same original
Version0 log, retaining the flat five scalar types, at most16 fields and one
nullable String partition, NoDV,32KiB log and8KiB schema limits. This is bounded
multi-file source preparation, not the remaining checkpoint/DV/mapping/evolution
or production row adoption. The normal metadata-only declaration and profiles
remain unchanged.

The original log's shallow tags presence is matched by its decoded held path,
not log/leaf order; missing/null remains None and an empty object remains
Some(empty). The official replay-selected file list is lent to the existing
FileSource constructor. A prepaid inline immutable map binds each actual
compact ID to the held Add's path and size; rebuilt FSCs/openers validate that
map, and the helper uses its original held index. A live per-batch dictionary
buffer/owner still authenticates every transform input. No file ID or Stats
string supplies source authority or cardinality. Current filters remain
Unsupported/core NoPredicate: SQL WHERE runs as an engine residual and proves
no replay-subset/compact-ID-renumbering coverage. EmptyExec admission remains
restricted to the genuine zero-Add seed.

[Source details](research/delta-multi-add-source-binding-20261026.md) separate
per-Add C requests, one Arrow seed-builder batch, per-file native/DF prefix and
first-error ownership from the fixed policy ceilings. Two new real ordinary
Host families exercise three Parquet files with different Row Groups/data,
default Query settings, repeated/engine-residual partition filtering/COUNT0 and one-file mutation/
restoration/new-Open recovery. All new Rust tests and exact-source qualification
remain unexecuted at this checkpoint; historical results keep their old source
identities. The pull-request record owns actual checks and final review.

### Normal raw-Deflate policy — source implementation, acceptance pending

The normal generated factory source reuses existing Complete Null/raw-Deflate
admission and one original Open control. It does not add codecs, dependencies,
pins, allowlists, source authority, rows or a new capture. The unchanged codec
prepass reserves66,688 requested bytes (49,280 native state,16,384 scratch and
1,024 bridges) before creating the raw decoder. Its guard is distinct from the
checked reader's prior old/new decoded buffers,32KiB staging and native state.
Stored compressed size never prices official Schema/Value normalization.
Original owning failures and retained/result/framing aliases keep their existing
payments; no source or sealed Open control is retained by projections.

The existing bounds still apply:1MiB OCF source/member,256KiB Header,256 Blocks,
4,096 records,64-row batches,64KiB single values,256 expanded schema nodes,
1MiB decoded/block,4MiB decoded total and8,192/32,768 decoder calls per Block/
file. SDK selected JSON64KiB, aggregate metadata8MiB and native retained/working
16/32MiB ceilings are unchanged. Exact raw StreamEnd and stored-input exhaustion
remain mandatory. Existing neutral leaf bomb/trailing/truncated/boundary gates
remain required; no decoder implementation or limit is changed here.

New prepared tests generate actual Apache Null/Deflate list/Manifest bytes in
the parent, update every parent length to the compressed Manifest's stored
length, and launch fresh children that perform only metadata inventory before
the first generated-factory Open. All four codec pairs walk Complete and legacy
retained pages after source removal; legal stored members above64KiB and
below1MiB keep that same path. Valid Snappy negatives prove compiled availability
is not permission. Missing/corrupt references, highly compressed decoded-limit
input and stored1MiB refusal return no fallback Session. Raw trailing/truncated/
reserved-Block-type negatives retain valid OCF framing, update actual parent
lengths and require Invalid metadata from cold normal Open. Separate observer
cases use the same normal body for actual Host cancel and selected/list/Manifest
source-change refusal, verifying actual FD/admission drain. A real one-Session
process cap refuses a second normal Open under both codecs while the first
Session retains its descriptors and retained projections until File release.
This is a Session-count bound; aggregate response-byte/retained-byte gates still
require their existing actual ledger and original-account tests. Original-control
tests cover Null/Deflate Schema/Value/normalization and cancellation failure
last Drop; fixture/oracle/observer setup is caller-owned, not total-C proof.

All new Rust tests are uncompiled/unrun at this source checkpoint. Static
manifest inspection distinguishes Iceberg-only ordinary features from Worker
tests, whose unconditional Avro dev dependency unifies additional codecs.
Accepting actual Iceberg-only and all-five normal/test source/fingerprint/
backend cohorts, requested-Layout/C/cold tests, full repository checks and fresh
confined/native acceptance remain mandatory. Historical partial e44 artifacts
and historical independent consumer tests grant no acceptance to this packet.

### P4 source checkpoint — actual contiguous JSON Versions and original Add origins

The private checked constructor now source-implements1..64 continuous original
JSON logs0..selected Version (Version0..63), retaining32KiB aggregate raw logs,
8KiB schemaString and0..16 final active Adds.64 is the existing ordinary leaf
commit cap; generic128-member source calculators and all leaf limits remain
unchanged. Same Protocol/schemaString/table-ID/partition-list metadata updates
may retain current names/descriptions/time; schema evolution, checkpoints, DV,
mapping, Txn/CDC/domain and wider partition families remain unadmitted. The
normal factory remains metadata-only with None live row profiles.

Every original selected log is compared to its held bytes and witness. Native
constructs the actual N-member LogSegment, with its true latest member and
current Version, before the official reparse/contiguity check. Final active
files/current metadata come from real leaf Add/Remove replay, never a final-log
approximation. Each active Add's Json{version,physical line}, including blank
lines, locates its own raw path/tags declaration. Remove/re-add of the same path
preserves the new Add's None/null/Some(empty)/actual-value tags state. Original
Task/P/C/W, per-file compact-ID/source association, NoPredicate/residual and
genuine empty-seed authentication remain unchanged.

Native-only C explicitly prices N original URL parser histories,2 N-element
ParsedLogPath Vecs,2N+3 member URL clones,3N+3 filename/extension sets,2N+1
suffix-parser Vecs and independent selected Add-line scratch/Cow paths. Public
legacy components/global Scalar<=8 refusal stay unchanged. First typed errors
retain original payment; P/W/read caps do not increase or substitute for bills.
All required logs and final active members remain Required fenced; removed data
files acquire no source role. Repeated current-source checks keep their actual
SDK payment and can refuse under unchanged operational quotas.

Six prepared native conversion/arithmetic functions use genuine leaf replay
and original official Action oracles for current Metadata/Version, physical-line
and re-add tags fidelity, older Add origins in final-no-Add logs, real empty
Version>0,64 logs and exact32KiB/one-more limits, source/recipe/schema/protocol
negative controls and explicit N/A invoice terms. Three ordinary Host families
use actual Parquet row/Row Group oracles for V0→V1 Add→V2 Remove, old Snapshot
stability after newer discovery, repeated COUNT/window/engine residual SQL,
absent removed data, independent changes to every3 required logs and2 final
active files, stale old Session after restoration/new Open recovery, and missing
middle-log refusal without older-Version fallback. Actual account/Weak/FD
cleanup is required while Host stays alive.

All9 new Rust tests are UNCOMPILED/UNRUN. Existing V0 reports retain their sources
and scope. The [new source ledger](research/delta-json-tail-source-binding-20261026.md)
records actual requests and separate acceptance gates. Source/inventory/cohort,
locked independent modes/strict, actual C/P/W/error/alias and full repository/
selection/regression plus fresh confined/native acceptance remain required.
This finite64-log source slice does not complete everyday checkpoint-dependent
histories, full P4 or the overall read-only migration.


### P6 source checkpoint — finite official equality-delete execution

The source candidate extends the same original-task NativeReader/official
pipeline to pure V2 Parquet equality deletes: at most16 flat Boolean/Int/Long/
String key fields,16 selected delete files per data task and16 actual decoded
rows per delete file. Optional keys and NULL-only-NULL equality are included.
Float/double equality keys refuse before literal/predicate construction, as the
V2 identifier restrictions require; Float64 remains a legitimate data column.
Mixed position/EQ, nested keys, type/default evolution and other key types remain
explicitly outside this candidate, not a completed P6 or migration scope change.

The official planner selects each delete by its original sequence/partition
rules. A task-local paid compilation retains actual original parsed predicates,
physical-schema P and helper aliases, without cross-task cached programs. Before
constructors, separate original-W invoices cover buffering, official evolution/
parser, combined clone/bind/Arrow predicates, per-data-batch kernels and all
aliases/errors; stream wrappers remain on original P. Physical field IDs are
validated against the held selected schema. The checked mask validates output
IDs UNION equality IDs; official filtering precedes the unchanged output
projection, including COUNT with no selected key.

Two source-only native tests and two real Host families are written, UNRUN.
They use actual multi-Row-Group data/delete Parquet files and V2 manifests, an
independent tuple/set oracle (NULL, duplicate keys, data4/5 and7 versus delete5
and7), repeated key-free SQL/COUNT, illegal floating-key refusal, actual wrong
physical-ID errors, schema/error/raw-buffer last-alias lifetimes, original
account retirement, source fences, FD release and same-Host recovery. The old
position-only path/caps remain. Exact source/cohort, compiler/requested-Layout,
full native/Host and native application gates remain required. No ordinary
factory, declaration, policy, Rows/Some, new dependency or vendor allowlist path
is enabled; the explicit32MiB P/64MiB W mechanism subdivisions are unchanged.


### P6 source checkpoint — compose finite position and equality deletes

The next uncompiled source composes both existing V2 Parquet delete families
in one actual Task, with one task-local state and the original official
position parser/index and EQ parser/binder/Arrow filter. An EQ-bearing Task
retains16 total selected delete files and16 actual rows/batches per EQ file;
other finite key/schema limits stay unchanged. Official sequence selection is
unchanged (EQ strictly greater, position greater-or-equal); original physical
position filtering precedes EQ and projection/COUNT. Position-only and stock
unselected-control behavior retain their existing routes.

The [source composition ledger](research/iceberg-mixed-delete-source-binding-20261026.md)
records the separate original P/W receipts, raw-geometry dominance, first-cause
and alias DAG, plus one native bound test, one trusted public-reader Task-order
differential and two real cold-child Host families. All new Rust is UNRUN. The
Host fixtures cover both manifest orders, applicability/old-Task isolation,
empty/duplicate/NULL deletes, independent row oracles, key-free COUNT, residual
filters/windows, actual bad position/EQ causes, same-Host recovery and original
last-alias/account/FD drains. The official planner always emits EQ before
position; manually reversed Task tests are explicitly interface fixtures.

This later checkpoint supersedes only the preceding source candidate's mixed
rejection. Partitions, defaults/type evolution, other key families, full P6,
complete P/W/C/artifact qualification and normal Rows/Preview/SQL/native
activation remain unfinished. Declarations, policies, dependencies, source
allowlists, executor/source authority and ordinary Rows None are unchanged.

### First normal V1 Complete family — source preparation, not acceptance

The V1 source candidate rebased onto88552b extends normal metadata classification
to a
flat/unpartitioned V1 family: original singular SchemaV1 with absent IDs/defaults,
or paired plural/current schemas, up to16 schemas/16 primitive fields each,
current Snapshot manifest-list references and explicit absent/null/-1 current
states. Null/raw Deflate use the unchanged explicit Complete policy. The same
once-captured selected JSON, current-only recipe, original C/W, publication,
retained projection context and response/framing owners remain in place.

Missing UUID/schema/spec/sort IDs and snapshot summary remain missing source
declarations. The original official constructor may derive nil UUID, schema0,
unsorted/spec0, main ref, sequence0 or Append internally; no normalized metadata
is serialized back as original JSON. Snapshot/Refs/Schema/Properties projections
still borrow the original inspection; parent sequence/content are explicitly
labelled normalized. A missing historical manifest-list stays display evidence
and is not read. Legacy V1 direct-manifest arrays remain labelled JSON before
referenced I/O, matching the official core's refusal rather than creating a fake
list or parent occurrence. Noncanonical V1 list writers remain Unsupported;
the resolver family is still required work, not silently enabled.

The original canonical V1 getter has an independent permanent process bill,
published under the existing constructor-only gate/EntryMark before force.
Its fixed17 NestedField/Type graph, original12-slot Vec plus separate builder12
Vec and4-child Vec, Schema indexes/path strings, actual public Either visitor
and RecordField Vecs,11 unions, lookup/attribute BTree maps and pair-Vec/sort
work, Array Box,4 Name captures/converter String and default Eq comparator Box
have named source terms. No dummy schema, measured peak, per-Open ceiling or
native mirror of a private visitor enum defines this bill. Empty defined_names
and unnamed union indexes allocate no guessed heap. Original regex ownership
is still the separate existing31,510-byte bill; canonical Names use that same
gate, preserving its single-cache concurrency premise. Partial initialization,
panic or poison never refunds either permanent owner. The pure guard invokes
upstream's default structural comparison directly without global warming; the
actual checked normalizer still performs its real first Schema Eq/OnceLock
under the gate. No new input/source/Job callback is stored in process state.

TableMetadataV1 source quotes include both failed untagged-version attempts,
actual SchemaV1 clone vectors and SnapshotV1 DTO/temp tuples. The existing V2
snapshot temporary tuple Vec is now explicit too. Pure Layout additions stay
inside the current inventoried allowlist and existing dependencies/pins/locks.

All new source, pure-q and real ordinary cold-Host tests are UNCOMPILED/UNRUN.
Source/inventory/cohort, actual ABI/requested Layout, cold/first-error/lastalias,
whole C/closed Worker, full repository and fresh confined/native gates remain
mandatory on the final combined source. This does not complete P5, enable Rows,
qualify Preview/Query, add remote/catalog/latest discovery, or finish the full
local read-only migration. Wider V1 resolver/metadata, partition/nested/evolution
families remain tracked required work.

The same source checkpoint explicitly accounts for untagged V3/V2 failed
Snapshot DTO prefixes even when `snapshots` precedes `format-version`. Separate
terms cover actual V3/V2 Vec layouts, manifest-list Strings, Summary additional
HashMaps/String pairs, and their InvalidVersion/missing-sequence/missing-summary
errors; input key order is never constrained. V2's failed V3 attempt uses the
same terms. V3-only `next-row-id`/`encryption-keys` retain original JSON
compatibility in this first V2 Complete family rather than constructing an
unpriced failed-V3 key payload. Their wider Complete family remains unadmitted.
After waiting for the V1 constructor gate, the importer rechecks both original
control and alive sources before taking Values. Source-only tests hold the
actual mutex across original runtime cancellation or independent alive refusal,
then verify original typed cause, unconsumed Values and fee last-Drop. These new
prefix/wait tests remain UNCOMPILED/UNRUN with this whole packet.


### P4 source candidate: original checkpoint base plus contiguous tail (UNRUN)

The [checkpoint continuation ledger](research/delta-checkpoint-held-rows-source-20261026.md)
now prepares genuine V1 single/multipart and V2 inline/sidecar checkpoint state
for the same held original NoDV/NoMapping/NoEvolution rows, including zero-Add
and multi-file input. Original Add tags retain absent/null versus declared-empty
semantics at capture, and an explicitly named base metadata subset precedes the
real tail. Root/part/sidecar/tail/data Required members, original Task/P/C/W and
last-alias/drain/final-fence contracts remain. Direct C and kernel/DF metadata
quotes have separately bounded checkpoint counterparts; JSON1..64 stays intact.
Actual default-settings ordinary Host, exact C q/q−1, missing/mutated member and
same-Host new-Open recovery tests are written but UNCOMPILED/UNRUN. No new native
acceptance or complete C/P/W qualification is recorded. Normal declarations and
policy remain metadata-only/Rows None; DV, mapping, evolution and complete P4
and the approved remaining read-only scope are still required.

### P6 source checkpoint — missing nullable fields and lossless Int32 promotion

The next uncompiled source extends the same ID-based official flat transformer
to an additive nullable field absent from an old physical file and legal
Int32-to-Int64 promotion. Old Manifest schema0 and real physical field IDs/types
remain original facts; selected raw JSON explicitly names current/snapshot
schema1. Native preflight binds by canonical field ID, descriptor/type/name and
nullability instead of assuming selected and physical ordinal/cardinality match.
The existing official mask selects real physical row carriers when every
requested field is new; the original transformer alone supplies optional NULL
or performs the legal cast. No decoder, converter, plan or FileIO fallback is
introduced. Existing expected-schema/Query result P and original source fences
remain in use. Evolution combined with deletes, partitions, explicit literal
defaults and other type promotions still require their own completed family;
old unchanged-schema position/EQ/mixed behavior remains.

Before each actual batch's official kernel, the same original W separately
pays new all-NULL scalar Array/Buffer controls and exact zeroed value/offset/
validity requests, or new Int64 and validity buffers from default-safe numeric
cast. The cast validity buffer is a real request even though Int32-to-Int64 is
lossless. Its builders round capacity to64; all-NULL from_len_zeroed requests
exact lengths with alignment64. The existing same-source NO-pool Bytes upper
and post-transform forwarding attach original receipt/W to ALL new payloads.
This is a new stage subtotal, not a larger ceiling or whole-W qualification.
The [source ledger](research/iceberg-flat-evolution-source-binding-20261026.md)
records these paths and the actual5-scalar family.

Three native source tests and three ordinary Host functions are written, all
UNCOMPILED/UNRUN. Two real files have257 rows and2 Row Groups(256+1) each. An
independent value-set oracle preserves signed extremes, NULL and empty strings,
current column names/types, retained500 versus total514, real COUNT/SUM/nonNULL,
residual WHERE, failed Run evidence and same-Host recovery. A native newly added
NULL validity Buffer remains the final raw alias after actual source quiescence
inside the original Job, then releases ReaderOwner/W before terminal. Required
missing fields, reverse promotion and foreign physical IDs refuse. Exact C/P/W,
requested-Layout/artifact/cohort, unit/Host/full/native gates remain mandatory;
normal factory Rows/Preview/SQL is not activated and full P6 is not complete.

### 2026-10-26: finite Identity partition source implementation (uncompiled)

The Iceberg source adds one spec0 with up to16 sequential partition field IDs and stable flat Boolean/Int/Long/Double/String Identity source IDs/types, without delete/spec/type-evolution cross-products. Real Manifest slots reach actual FileScanTask and the unchanged official transformer. A present physical ID, including NULL, wins; an absent required source needs a real typed nonNULL Identity constant. Paths never supply partition facts. Wider transforms, spec evolution and partition×delete/evolution remain required; this first family does not finish P6. Normal Rows/Preview/SQL remains unavailable.

Original C prices actual spec/builder/default-clone/derived-type/cache and raw-to-typed partition stores. Original P prices each task's partition clone and validation's temporary partition type. Original W prices both constant maps, literal clones, real metadata-query errors, and each row-count-specific repeated array before its original constructor. The existing prior-paid receipt stores inline invoice dimensions and its output aliases keep original W/schema P. A pure Layout getter in already-allowlisted checked.rs reflects the private constant-map entry. Six new native functions, one extended Header constructor test and four real ordinary Host functions are written but UNRUN. See [the source invoice](research/iceberg-identity-partition-source-20261026.md); no C/ABI/backend/cohort/P/W/native qualification is claimed.


### Delta original-execution DV source continuation (uncompiled)

The [new source ledger](research/delta-original-execution-dv-source-20261026.md)
records a finite inline/UUID-relative, explicit-offset DV route over the genuine
held typed seed and official kernel decoder. Planning retains original descriptor
identity; external Data and masks are created only under original Fn4 W. Real
physical counters, sparse-mask live tails, complete EOF contradictions and
Required source changes retain their original boundaries. C/P/decoder/filter/
alias requests have separate prior debits; policy ceilings are not source sums.
Written real Host and mechanism tests are UNCOMPILED/UNRUN. None-offset/p,
broader DV shapes, mapping/evolution and full P4 remain unfinished. No normal
Engine/Rows/Some, source scope, dependency or native acceptance is enabled.

### 2026-10-26: finite evolution/delete and Identity/delete source composition (uncompiled)

The source composes the existing missing-optional/Int32→Long data evolution with position, EQ and mixed deletion, and stable same-spec Identity with original scoped delete selection. Actual physical ordinals still drive position before EQ before the unchanged final transformer. Missing optional EQ data keys use the original visitor's NULL semantics; physical same-ID values/NULL remain authoritative. Real per-entry partition-key clones and both private index maps have separate original P terms. Delete-side promotion and each original data-side Long→Int32 scalar comparison cast are prepaid on original W.

This first composition explicitly refuses out-of-range physical Int32 literals (until original binder physical-domain normalization is integrated) and missing nonNULL Identity EQ keys (until the original constant-aware compiler route is integrated). These are tracked required follow-ups, not final P6 limits. Source tests include NULL/empty/Unicode tuple sets, duplicate/wide positions, per-task partition and strict EQ/>=position sequence rules, real old/new schemas and physical IDs, default8192, RG256+1, original COUNT, transformed values/NULL last-alias, and sameHost recovery. All new Rust runtime tests are UNRUN; normal Rows remains None and full C/P/W/application/native qualification remains required.

### 2026-10-26: physical-domain equality binding source (not runtime qualified)

After the first flat evolution/delete composition packet, the checked compiler can construct a temporary paid schema with the original logical names/IDs and actual physical Int32 types for selected Long equality keys. It invokes the original Predicate::bind, Datum::to and AboveMax/BelowMin NotEq folding before the original Arrow visitor; position→EQ→final transform remains unchanged. Original before_compile W pays changed fields/types/names/docs, Schema/field Vec, identifier/index/accessor/name-path and lowercase growth before construction, and the original Compiled owner survives bound-reference/error aliases. StructType's independent lazy lookup caches are not touched by this builder/binder route.

Source tests add real ordinary Int64 min/max and both Int32 one-over boundaries against genuine old Int32 files, NULL/optional keys, COUNT/SUM/residual oracles, plus original-W builder q/q−1/zero-allocation denial. All new Rust remains uncompiled/unrun. The prior out-of-range Required boundary is removed only for this exact physical/logical family. Missing nonNULL Identity EQ keys, broader types/specs/defaults/nesting and complete P6/native qualification remain outstanding; normal Rows is still None.


### P4 flat Name/Id and current-schema evolution — implemented source, UNCOMPILED/UNRUN

The next source candidate connects genuine current Metadata and Add origins to original TableConfiguration/MakePhysical, real checked-footer ID/name evidence, original read-plan/mask/fixup and existing logical transform. It covers the finite flat mapped NoDV/nullable-add/stable-ID rename family and keeps normal Rows None. [The source record](research/delta-flat-mapping-evolution-source-20261026.md) records exact bounds, P/C/W and metadata-only helper ownership, generated actual Host tests and outstanding runtime/artifact/native gates. Nested mapping, DV intersections, broader types/defaults/partition evolution and full P4 remain unfinished; this does not close P7/P8 or replace prior acceptance.


The flat mapping v2 source repair retains the one nullable String partition
family, including projections containing only that generated column. Actual
logical output metadata selects original-W evaluator/schema fees even when
no input CM column exists; COUNT still uses real decoded cardinality. Physical
mapping names are now ASCII case-insensitively unique in the finite pre-C
profile, matching the original later StructType validation refusal. Raw,
ordinary Host and final-fence/String-offset-alias regressions are written but
UNCOMPILED/UNRUN; see the [same source record](research/delta-flat-mapping-evolution-source-20261026.md).

### 2026-10-26: typed Identity equality constants source (not runtime qualified)

The checked compiler now has an original-account route for real physically absent/nonNULL Identity EQ keys. After before_compile installs the original W payment, it derives a temporary binding schema from the actual Task spec, uses the original Identity Transform::project and bind for each applicable leaf, and calls the original expression visitor on the Task's held typed Struct. Physically present columns—including NULL—never use partition constants. Absent optional NULL keys preserve the prior original NULL visitor semantics; missing required targets require a real typed nonNULL Identity value. Position→EQ→final transformer remains the executed ordering, with no fake DataFile, path-derived partition fact, new decoder/plan/runtime or source authority.

The source change adds one official path, expr/visitors/expression_evaluator.rs, for crate-only eval_partition(&Struct); stock eval delegates to exactly the same original visitor. Original archives/manifests/licenses stay pinned. Full inventory/exact patch/verifier now describe36 core paths, and the provider remains5. This is new source requiring fresh actual artifact/ABI/closed-Worker/C/P/W/native gates, not reuse of previous35-path qualification.

Additional original W separately prepays both partition-type/builder field Vecs, real new fields/types/names, Schema/maps/accessors/name histories, new fold tree Boxes, actual logical/projected reference and literal clones, and each actual typed partition String clone. Native/source tests include q/q−1/zero-allocation denial and real registered nonNULL/empty/NULL-equal-sequence/required combinations plus raw Buffer last-alias release after final Required inside the Job. All new Rust/tests remain uncompiled/unrun. This closes only the finite missing Identity EQ-key branch in source; spec/source-type evolution, wider transforms/types/defaults/nesting and complete P6/native adoption remain unfinished. Normal Rows is still None.

### Ordinary Delta factory continuation (source only)

The declaration and normal source policy now connect finite eligible held sources to `delta.query` and `delta.preview.v1`, with genuine Document Rows and logical completion columns. Unsupported families retain inspectable metadata with explicit refusal; once selected, missing/changed/canceled sources never fall back. The Preview uses actual central Task/plan, original Direct C/P/W, independent source-funded encoding and pure result ownership; Open transfers its paid encoded Vec into the actual receiver before seal. Five parent-generated fresh-child ordinary Host test functions plus focused profile/model/source units are written, not compiled/run. Exact bounds and mandatory gates are in the [source record](research/delta-ordinary-row-factory-source-20261026.md). This does not close nested/DV×mapping/broader schema/partition evolution, CDF/child detail reconciliation, P4/P7/P8 or the complete migration.

### Iceberg I1/I2 dependency selection — owner policy accepted, verification in progress

- On 2026-10-25 the owner accepted [ADR-0212](decisions/0212-adopt-inventoried-iceberg-core-and-provider.md)
  and parallel implementation. Exact core 0.10.1/property-macro and provider
  0.12.0 inventories are now selected by root immutable Git declarations/path
  patches; original manifests, source inventories, licenses and checked patches
  remain. Dependency work is independent of the Delta constructor slice.
- The actual reviewed root lock is 810 records, SHA604bf152…: all 718 old
  external identities/checksums remain, with 56 registry and three inventorypath
  additions. DF55.1/Arrow-Parquet59.3/object_store0.13.2, Rust1.95 minimum/tested
  1.98.1, allocator0.2.2/0.3.0 and prior source pins are unchanged. I1 and I2 TMP
  metadata pass separately; I2 adds only the provider plus core's empty default
  marker. Unfiltered offline I1's missing-Wasm-cache failure remains a non-pass.
- Frozen `e44b5a73` now passes workspace1623/strict, selected Worker/wire/Host,
  all15 frontend selections, the full4018.479s Worker matrix, confined/semantic
  cases, current release73 Complete/backend artifacts, independent Null40/
  Deflate41 plus54/60 artifact modes, and Delta default43/checked89/strict.
  Original guard-stopped results stay incomplete. The current ordinary app
  Host `27877ff8…` / Worker `d59e25dd…` is byte-bound to the qualified cohort by
  the separate `native-postcleanup-current-05-tail` proof, with all14 guards true.
  Fresh scoped GUI/Query/cancel/revision/appearance/400×270 compatibility now
  passes on this pair (`native-current-02-qualified/ACCEPTANCE-FACTS.json`).
  File/Run closure releases data FDs; Workspace closure reaches source-FD zero,
  and normal Quit ends the Host plus all five Workers. The old `931b9e14…`
  native results retain their independent source/artifact identity.
- Format constructor/source/P-C/W and final review gates remain separate.
  Production stays JSON-only/None: no manifest/list capture, active data/deletes,
  Preview/SQL, remote/catalog/Generate or default-product promotion. Full
  P5/P6/P7/P8 and remaining Delta work are not completed by selecting dependencies.
  [Exact graph, feature and verification record](research/iceberg-application-dependency-selection-20261025.md).


### Iceberg dependency synchronization — verified source8d

The dependency-only main synchronization at `8d80a574` now passes its own
frontend2403, workspace1726/strict, selected Worker165, wire/Host, all84 Worker
matrix commands,17 frontend selections and new73-artifact/backend qualification.
Closed unchanged harness modes retain explicit e44 input/graph/compiler/byte
identity equivalence; they are not relabelled new runs. The new full app bundle
passes11 real confined tests and fresh five-format native compatibility, held
cancel/recovery, source-revision refusal/new-Open recovery, System/light/dark,
measured400×270, retained Run evidence, source-FD zero after reference/Workspace
closure and normal Quit. Parquet Preview has a separately recorded second
startup of the same bundle. Original stopped rounds remain non-passes.
[The exact record](research/iceberg-application-dependency-selection-20261025.md#post-synchronization-verification--2026-10-26)
keeps both parent identities, new lock37c8d213, artifact/Worker chain and native
process cohorts distinct. This completes the dependency slice, not P4–P8 or
production Delta/Iceberg rows; those remain separate work in#738.


### 2026-10-27: borrowed physical footer evidence source

The neutral helper now exposes a borrowed `RangePreparedParquet::footer_evidence`
view over its same checked metadata and geometry. Schema names/IDs/annotations,
Row Group and Column Chunk declarations remain distinct from observed reads and
table-logical rows; skipped statistics say `NotCaptured`. Views add no allocation,
owner, read, account or source authority. Independent source review found no
confirmed P0–P2 issue; four new real-writer/control/alias unit sources are
**UNCOMPILED_UNRUN**. Both helper feature-mode and affected caller gates remain
required. This prerequisite alone supplies no native member Function, Page/Bytes
or physical Preview, and does not complete P7-B. See the
[helper contract](../crates/prisena-parquet-admission/README.md).
 ## P7-A Delta actions/CDF inspection — implemented source, unverified

Rebased source candidate a36ce112 (code27a) adds Actions and Change data feed
navigation through the normal generated Delta adapter. Its already implemented
ordinary Rows/Query source, current Host repairs and resource interfaces remain
intact; this addition is not their native qualification. Original JSON
Version/zero-based action ordinal/kind/one-based physical line/raw span are
retained at the existing admitted action handoff. Add/Remove dataChange/DV flags
are historical values; overwrites never derive them from current active files.
Original CDC typed declarations move into each commit, preserving repeated
paths, sizes, partition values and JSON origin. New typed history/vector
requests and configuration comparison are prepaid by the original leaf Meter and
audited. Null configuration capture continues to refuse; unknown non-null
strings remain labelled unrecognized.

Actions/member pages are100-row windows. An action detail shows8KiB original
source (UTF-8 JSON window or labelled continuous hex up to16KiB) without a new
JSON decoder or I/O. Checkpoint-only history is empty; checkpoint state never
manufactures old commits or original Add Versions. CDC rows link to the exact
captured action, not to a physical child that has not been admitted.

CDF state includes the original current declaration, captured enabling metadata
Version, actual JSON coverage and a precise refusal diagnostic for disabled or
unrecognized configuration, missing enabling history/gaps, mapped tables or
historical changed-file DVs. Even declarations passing that historical shape
have **no readable CDF range**: historical Add/Remove/CDC payload sources and
the original-paid official checked CDF plan have not been migrated. No CDF SQL
Function/default table or substitution for current `data` is introduced.

The archived leaf really read V0..V2 CDF as Mario insert@1, Mario
update_preimage@2 and Mino update_postimage@2 while current `data` had one Mino
row. The old Worker had no CDF SQL Function. An optional restoration of that
local leaf API would require a bounded historical execution recipe captured
before reduction, all required historical member descriptors/revisions before
Session seal, and a reviewed checked core CDF seam: pinned `scan_cdf` currently
uses stock readers and has no current DeltaReadContext. The existing compact-ID
snapshot source is not a proof for CDF's change/version/timestamp partition
roles. This exact local source/row-authority difference has been prepared for
integration review; it is not hidden in remote/catalog/Generate/default-product
deferral. The proposal is unadopted and a new CDF row Function is not required
by this slice. Historical CDF rows remain an explicit local unsupported
boundary. Physical CDF/data child reconciliation and actual inspection/native
tests remain open, so the source packet alone does not complete P7/P8.

The new callbacks use actual retained-projection memory for per-request native
models, validation scratch and exact encoded Vec/Arc ownership; only the encoded
result permit survives framing aliases. Open navigation uses its unsealed
original account; the a36-based normal Open retains its adopted complete
encoding working payment and receiver, with P7 navigation installed before their
existing construction. It never returns the earlier standalone Vec path. All
new12 leaf,7 native model and3 generated-factory Host tests are
**UNCOMPILED_UNRUN**. Format/plugin generation and static checks do not
establish C/P/W, closed-Worker or native acceptance. Those gates must use the
final integrated source and app before publication.


### 2026-10-27: first combined typecheck and checked-file repair

The actual five-format Worker all-target typecheck at `f26f3a45` exited101 after
321.564s with four Iceberg-library borrow/Send errors. Original logs/results stay
non-passes. The two-file source repair lends the original DeleteFilter and
CheckedParquetFile exclusively; its exact patch/inventory update changes no
manifest, archive identity, decoder profile, owner/payment or source policy.
Independent source review, format and exact archive/cohort checks pass; fresh
compilation and all existing runtime/Layout/closed-Worker/native gates remain.


### 2026-10-27: canonical early Query value ownership source

The combined source now uses the single canonical RetainedValueOwner and
QueryTableGuard::retained_value_owner from the shared #772 source dependency.
Worker acquisition precedes SQL/planning; RowRetainer installs the same hold
before schema measurement. Delta SchemaResultOwner, Iceberg SchemaEscrow and
forwarding guards preserve their original Some owners. The late duplicate hook
and transport holder are removed. Generic IPC encoding returns the same writer;
the current LiveRead fixed sink is reborrowed without another frame/IPC copy.
Original actual Task/account/P/W, source/final fences and pure result ownership
remain. Independent reviews identified and closed two source compile errors
before adoption; original packets/reports stay preserved. This source integration
is uncompiled/unrun and neither accepts a native profile nor reuses any #731 or
#772 component result as combined runtime/native proof.


The following actual `1f1d4d6a` hot typecheck reached the native Iceberg crate
after the four core errors were repaired. It exited101 after46.351s on one
incorrect nested `?` in equality-source quote arithmetic (two diagnostics),
with two unused imports. The source fix passes the checked addition Result
straight through the existing math/refusal mapping and removes only those
unused imports. No invoice amount, limit, owner, read or error policy changes.
This stopped run remains a non-pass; the next compiled check is still required.


The next actual `9b7d35ac` check exited101 after5.038s, reaching the Delta
native crate. Two Preview functions were private to the checked_rows module;
the Code block language was incorrectly wrapped in Some, and the retained
action-count sum lacked its usize type. The minimal two-file source repair
exposes only crate-internal functions and keeps the same paid String, count
bounds, invoices and policies. Independent source review and exact application/
format checks pass; the repaired source still needs actual compilation and
runtime/native qualification. The original failed source/logs remain unchanged.


The actual `35082dc8` Worker all-target check exited101 after12.096s on two
inherited Paimon adapter Vec-to-AdapterPayload assignments, after checking the
Delta native library. Those two sites and the equivalent inherited Hudi Open
site now move the same Vec through the existing allocation-free From<Vec>
carrier conversion, matching other legacy plugins. No compiled-local receiver,
source permission, capability or new credit is provided; the runtime's strict
current-issuer LiveRead return rule is unchanged. The failed run remains a
non-pass and the next actual check is still required.


The actual `a59c5469` hot Worker check reached the Worker libtest target and
exited101 after14.109s. Four test-only errors remained: two writer-option
imports, one missed canonical guard observation and one second guard consume.
The source repair uses the published arrow_writer module and the same unique
guard for observation, validation and return. Original source/Task/P/W/raw-alias/
first-error/final-fence/FD assertions remain; no production source or invoice
changes. Independent source review and format/exact-apply checks pass. This
repair is not a compiled or runtime result; the failed record remains unchanged.


At exact `e30a7b8c`, the combined five-format Worker all-target typecheck
passes in14.116s. This includes Worker test compilation, not runtime execution.
The broader seven-package/all-feature native and leaf unit-target typecheck
then exits101 in128.985s on one Iceberg fixture type mismatch: the actual
FileScanTaskDeleteFile API owns optional boxed metadata bytes, while the fixture
passed a Vec. Its single-line repair converts the same nonempty fixture before
the measured operation. The metadata refusal and zero-allocation assertions
remain exact. Root independently checked the API, patch and placement; format
checks pass. The failed run remains preserved, and the repaired source still
requires a fresh actual check and runtime/native qualification.


### P7-B held Delta Parquet footer consumer — source candidate, UNRUN

A proposed `delta.physical` local LiveRead resolves only an already captured
`RowSources::Bound` active-Add ordinal. Its Document action is added only for
that admitted held closure; other files/CDF are not reopened or acquired.
The runtime's actual callback mints one private footer-P token directly from
its exact Task, original Job/context and same covered input. A bare/fresh P or
same-resources foreign Task cannot be substituted. SDK controls/Required,
checked range metadata, request decoding and the finite8-record model have
separate prior original-P source invoices; final fixed-writer bytes use only
the actual source-free LiveRead result receiver. No provider/Delta constructor,
rows/SQL/physical Preview/Page/Bytes, independent account, new FD, standalone
lease or source capture timing is introduced.

The borrowed helper footer supplies physical source names/IDs/annotations,
Row Groups and Column Chunk declarations. Schema annotations/encoding sets
retain the published checked representation; statistics are explicitly
NotCaptured even for real files carrying statistics. Declared physical rows,
I/O counters and table-logical rows remain distinct; oversize source values
report an explicit representation shortfall. Member/role/section/group/window
page IDs and finite navigation prevent one window replacing another.
Prepared metadata/model/error owners drain before final Required and actual
local account retirement; durable encoded payload aliases carry no source/P.
New native q/q−1/Task identity/model tests and real2RG Host/refusal/cancel/final
mutation/recovery/FD/encoded-alias tests are written but UNCOMPILED_UNRUN.
The same-P token/closed caller, concrete invoices, generator output, both helper
modes and affected Worker/native gates still require independent review and
actual execution. This finite footer slice does not complete P7-B or native
acceptance; Iceberg consumers, Page/Bytes/physical Preview, unheld CDF and
ORC/Avro member handling remain unfinished.


The first actual held-footer source check at `912cacee` stops after4.030s
on a separate Iceberg test literal: Literal::long accepts generic Into<i64>,
so the unsuffixed9_000_000_007 defaulted to i32 and overflowed. The fixture now
uses the identical value with explicit i64 suffix; all assertions are unchanged.
Root independently checked the actual API and single-line repair. The original
failed run is retained; fresh compilation and runtime checks remain required.


The actual `580f613d` native/leaf all-target check reaches Delta libtest and
exits101 after9.048s with four test errors. The two-file repair imports the
actual public writer-options module, moves the original metadata once from a
caller-initialized fixture lock, and rebuilds negative metadata through real
schemaString/NDJSON replay. The frozen JSON wrapper remains immutable; original
W/q−1/last-alias/account assertions remain, with an explicit single invocation.
Independent source review has no confirmed findings; fresh compilation/runtime
is pending. At580 the frontend build and all2406 Bun tests (0 failures,37668
assertions) pass, along with registration/imports/marks and both source/cohort
checks. The combined wrapper retains a false whole-result flag because the
existing mark reproducibility test rewrites four byte-identical generated files
and changes their mtimes. The separate content projection verifies every source
path, byte and mode, all other guards and original records unchanged; no timestamp
restoration or native/runtime qualification is inferred.


At `ac0155d6`, actual native/leaf compilation passes the repaired Iceberg and
Delta test targets, then stops after6.058s on one helper assertion comparing
observed usize rows to a declared u64 bound (two diagnostics). An independent
Worker check stops after16.129s on the new footer test's obsolete failure-field
name. Two assertion-only repairs use checked usize conversion and the actual
protobuf optional failure/code fields. Original values, SourceChanged cause,
no-result/recovery/FD/account and declaration-versus-observation assertions
remain. Root independently checked both source APIs and exact diffs; format
checks pass. Both failed records remain preserved; no runtime/native pass is
inferred, and fresh combined compilation is required.


### 2026-10-27: first complete combined native/Worker typecheck

Exact source `75fe97af` and unchanged lock6153d2ce pass the seven-package
all-target/all-feature typecheck in3.023s and the selected five-format Worker
all-target typecheck in13.090s. Native plugins, leaf/helper/SDK/Query test targets
and Worker Host tests are compiled. No tests execute in cargo check; no strict,
compiled runtime Layout/cohort, source-account or native acceptance is claimed.
The original stopped rounds remain non-passes. Current dependency7c default
Delta harness separately passes43 actual tests; its strict check is still
running at this entry. Other independent modes and artifact/native gates remain.


A later source audit identified a P2 omitted from the earlier footer review:
two existing Delta Host tests still expected the preview-only LiveRead catalog.
The generated catalog now also declares delta.physical, so those exact expected
arrays are corrected to physical followed by preview. Root independently checked
the real catalog filter, generated declaration and two-line diff; all per-fixture
metadata/no-read/unavailable-row assertions remain unchanged. The original review
and supplemental finding remain preserved. This closes the source discrepancy;
actual Worker runtime execution is still required. Iceberg's corresponding
ignored spawned-Worker expectation is tracked in its footer candidate.


### P7-B Iceberg held Parquet footer consumer — source candidate

`iceberg.physical` now has an ordinary metadata LiveRead source candidate for
existing row-eligible held data/position/EQ Parquet occurrences. The member
Document links to eight-record Schema/RowGroup/Column footer pages with exact
occurrence/entry/role/group/window IDs. Native private funding binds the actual
Task/P/Session/Job, reads Metadata only, final-verifies the same Required closure
and drops source P before the pure fixed result receiver mints. Statistics are
NotCaptured and no logical rows, Page boundaries, deletes or physical Preview
are inferred. The [source ledger](../plugins/formats/iceberg/native/FOOTER_INSPECTION.md)
records precise limits, request families, real Host test sources and remaining
whole-P q/q−1/artifact/closed-Worker/native gates. All new Rust is
UNCOMPILED_UNRUN. This does not complete P7-B/P7/P8 or admit new captures,
non-Parquet children, history, remote sources, Page/Bytes or row decoding.


### Final finite local detail limits — source implementation, runtime pending

ADR-0188 and the P1/P7 inventory allow each historical local feature to be
carried forward with tests or given an exact tested restriction. The local
read-only scope keeps logical table Preview and read-only SQL mandatory for its
admitted finite families. The following are final limits of this profile,
not additional reader implementations promised by P7:

| Surface | Local contract |
| --- | --- |
| Delta historical CDF rows | Unavailable. `delta.cdf` inspects captured declarations/configuration/range diagnostics; it grants no historical payload reads and is not a CDF SQL table. Current table `data` remains separate. |
| Table-member Page detail, stored Bytes and physical Preview | Unavailable for both table plugins. The finite held-Parquet footer view states schema/Row Group/Column Chunk declarations only, without Page or row claims. Iceberg's separate footer candidate requires its own adoption and qualification. |
| Table-member ORC/Avro details | Unavailable. No V1 child routes or standalone-file lease are borrowed to read table members. Independent ORC/Avro plugins and an independently authorized file Open keep their own contracts. Whole-table ORC/Avro SQL is not added. |
| Existing captured metadata bytes | Preserved: Delta log/checkpoint byte windows and retained raw JSON/value windows remain distinct from unavailable data-member Bytes. |

This closes the scope choice, not implementation acceptance. Current user
coverage and catalog/refusal/recovery tests must agree with these limits. The
new tests and text changes are UNRUN; current-source compiler, source-invoice,
combined runtime, native Document/Run/theme/minimum-window and resource gates
remain required. Unsupported cannot become empty rows, fabricated counts,
source changes or a broad source grant. No remote/catalog/Generate/default
promotion boundary changes.


### 2026-10-27: source for actual confined ordinary rows/footer regression

Two explicit ignored tests now use the existing supervised selected Worker,
Seatbelt, generated factories and original601-row Delta/two257-row Iceberg
fixtures. They check bounded Preview, actual read-only SQL/Results/four-phase
same-instance Plan/Profile, footer Metadata>0/Data0, held-source change refusal
and new-Open recovery, named-child sourceFD0 and clean lane Shutdown Ack/reap.
They require a current qualified Worker path and independently bound binary SHA.
Resource readings are refreshed by the existing same-revision/same-policy RPC,
not the registry's cached registration zero. LocalLiveRead has no cross-process
numeric account field; its mandatory pre-terminal seal and separate in-process
number/last-alias tests remain distinct. Shutdown Ack/reap does not establish
startup Stopped or exit-code0; final normal native Quit remains separate.
Independent review closed two P2 source defects before adoption. Format and
exact append checks pass; these tests remain UNCOMPILED_UNRUN. All current Iceberg
footer/canonical/conformance changes are preserved.


The complete c3f5293a footer/finite-limit source passes native/leaf all-target/
all-feature typecheck in7.070s and the five-format Worker all-target typecheck
in17.134s, without executing tests. Four actual dead-code warnings are then
removed for the forthcoming strict gate: one unused DV constant, a JSON fixture
helper restricted to tests, and two uncalled test-only compatibility shims.
Actual64KiB DV read quantum,32KiB payload,16384-row bounds, production scans/
invoices and all original test assertions remain. Independent narrow source
review and format checks pass; no lint suppression or runtime pass is claimed.


### Runtime follow-up — Iceberg pre-source local reference selection

The first ordinary Rows/metadata Worker unit run at bf9d36dc exposed that a
supported official JSON constructor shape alone selected Complete even for the
tracked selected-JSON fixture's display-only S3 manifest-list declaration. A
fresh exact test reproduced `icebergUnsupported`; the legacy final-source hook
test timed out because this earlier refusal never reached its hook. The source
repair adds the existing bounded borrowed local-reference profile check before
Complete selection. Remote/outside-root declarations remain labelled JSON;
contained missing local references still select Complete and retain the original
source failure without fallback. No descriptor, path allocation, source grant,
read allowance or remote I/O is added. The new pure mode regression checks zero
requested allocations and preserves all existing actual Host source-authority
and no-fallback assertions. The repair is source-reviewed/static only until its
new compiled/native cohort is executed; prior failures remain recorded.


### Runtime follow-up — typed Iceberg entry-detail columns

Three normal generated-metadata walks (including independent cold Null/Deflate
and V1 children) failed after successful Open in the first bf9 Worker unit run.
Fresh single-test processes reproduced the failure. Debugging the original
binary stopped at the actual `documentTableShape` / `table cell kind` validator:
later EntryDetails windows placed retained links in a Text column. The reported
`icebergBudgetExceeded` was a generic encoding-error mapping, not evidence that
the actual budget was exhausted; no budget constant or error mapping is changed.

The source repair separates Fact/Text, Evidence/Text and Retained detail/Link
columns. It preserves original rows, eight-row windows, Page IDs, totals,
previous/next requests and every retained collection/path/key link. The same
borrowed visitor shapes both quote and model, so its existing source-derived
invoice counts the actual third Value/column and placeholder strings. A new
all-offset real-object regression checks zero-allocation quotes, actual
constructor/validator/encoding requests against q, prior q-minus-one refusal,
last-drop refund, strict model validation and exact link/paging identities.
These changes remain source-only/UNCOMPILED_UNRUN until a new actual cohort runs.
This visible Document change also requires fresh native, light/dark and minimum
400×270 acceptance; old native evidence does not qualify the new column.


### Runtime follow-up — same-width Iceberg field-ID transformation

At frozen df6 the ordinary all-field read verified every added nullable field
as null, but the later aggregate projection counted384 values for added_s.
A fresh single-test process reproduced that result. Source diagnosis found
that the checked decoder deliberately reads the full physical batch and the
upstream transformer compared only names/types/nullability for its fast paths:
physical[id1,region2] could be relabelled to projected[id1,added_s3]. The source
repair additionally requires positional field-ID equality before either fast
path; it preserves the original ID-based nullable-fill program and its existing
payment/source/mask/decoder policies. Existing native SQL/null oracles remain
unchanged. Two upstream batch regressions retain the same-ID rename fast path
and reject both same/different-name unrelated IDs without fabricating values.
This source-only/UNCOMPILED_UNRUN repair expands the inventoried exact checked
surface to37 paths, with original archives/manifests/licenses/modes retained.
Fresh source/cohort/locked tests/strict, actual Worker SQL and native acceptance
remain required; old native evidence does not qualify the corrected semantics.

The excluded locked checks workspace now also exercises the public
TableScan::read_planned_checked_inline route using existing TrustedPhysical
callbacks and real writer metadata. Its same-width different-name and same-name
ID2/ID3 cases require field3 nulls, and same-ID rename retains the original
ArrayRef. This test belongs to the existing independent checks --lib graph with
no manifest, lock or public API changes. The two private upstream core units do
not run under Root or excluded-checks commands; both remain source-only until
the upstream core dev-test graph is separately qualified. All new tests remain
UNCOMPILED_UNRUN; the public fixture is semantics only, not native source/P/W or
physical-decoder qualification.

### Actual native-Iceberg units — fixed validator byte-count correction

The63f full native-Iceberg libtest actually executed152 passing,4 failing and2
ignored tests. All four new local-mode/entry-detail regressions passed. Three
failures were invalid old JSON fixture declarations; the cold fixed-validator
child actually returned24 field-pattern bytes against an old expected22. The
production gate already compares the complete correct24-byte original Apache
literal and capture count; it is not a22-byte rejection predicate. The pure
process invoice did incorrectly charge22 for each of the two real pattern
String requests. It now derives the count from the same FIELD_PATTERN literal,
adding exactly4 bytes to field construction and total31,514. Source parser/NFA/
cache families, process/constructor/poison ownership, per-input q and unknown-
profile refusal remain unchanged. Existing pure-quote and cold first/repeat/
cross-thread/concurrent/q-minus-one/poison assertions are retained with the
correct independent24-byte facts and31,514 total. New code is UNCOMPILED_UNRUN;
prior actual failures and all qualification limits remain. This narrow source
price repair does not prove why separate CaptureProbe or cold Open Jobs failed.


### Actual ordinary Rows follow-up — exact-source Header payment

The712 combined command actually ran Worker291pass/8fail/26ignored and native
Iceberg156pass/0fail/2ignored. Original COUNT-null, four mode/typed-entry-detail
regressions, footer Job identity and DV cancel/multifile cases passed. Six
Iceberg Open failures remained: five capture probes and the final70KiB padded
Manifest/RawDeflate normal-factory case. The real mixed failure Display reported
AccountedHighWaterBytes attempted54,249,730 against50,331,648. Production Open
and CaptureProbe both retained the original16MiB retained+32MiB working ceiling;
Query/local-live-read resource policies do not fund this Open.

Complete's Header invoice had used fixed256KiB despite owning a much smaller
exact immutable OCF Arc. Private Header payment now takes the minimum of that
source length and the unchanged policy Header cap. Only independent byte-buffer/
key/error extents narrow; fixed indexes and an independent768-byte fixed-error
minimum remain. Actual read/parser/codec/source limits and all native48MiB
policy fields, other constructor families, source fences and last-Drop owners
are unchanged. The real mixed refusal point has a source-proven6,469,825-byte
Header reduction, and the saved padded Manifest has4,686,675 bytes reduction.
No cap increase or borrowed quote-family credit is introduced.

Four new OCF regressions exercise real capture inputs and original receipts,
short/empty/Unicode/extent/cap boundaries plus numeric q/q-minus-one. The first17 OCF checks pass at033e6d66 and the remaining eight checks pass at
700a1d32 after a test-only Clippy correction. The actual combined Worker suite
then passes296 tests with three evolution/delete-combination CaptureProbe
failures remaining; native Iceberg passes156 tests. Three of the original six
Open failures, including the padded raw-Deflate case, now pass. These are
split-source results, not complete final-source qualification.
Every neutral OCF feature/strict mode, existing Avro source/Worker and both
Complete backend/artifact qualifications must be rerun; old native/app evidence
stays at its own source and is not reused as this acceptance.


### P6 follow-up: retire completed metadata Schema scratch (source only)

At f5be, v25 actually retained three Open failures at AccountedHighWaterBytes
50,864,135/50,864,231/50,864,236 against unchanged50,331,648. One exact bound EXE
LLDB trace located the refusal at Complete metadata's reader-constructor
`costs.total` reservation, after capture and neutral semantic validation. Its
variable information was unavailable; the exact source stack is separate from
runtime acceptance and the debuggee is gone.

The narrow source repair releases the existing original Schema temporary
permit only after both capture and second semantic Value trees have dropped,
before caller Header/checked-reader construction. Graph residency, Header and
all later constructor/Arrow/error payments remain separate and unchanged.
Validation failures retain the original whole owning error. No budget ceiling
or invoice amount changes, and the earlier Header/key-slot alternative is not
implemented. New checkpoint/alias and numeric q/q-minus-one tests remain
UNCOMPILED_UNRUN; the actual three Opens and full qualification must rerun.


#### Delta error-control layout source repair (2026-10-27)

The candidate source narrows pure quote/EOF-refusal error domains and moves only
the two large official owning causes into source-free paid error Boxes. Mapping
projection, read-plan and fixup each prepay the actual kernel-error Box Layout;
DV reserves its actual kernel-error Box Layout within the original decoder quote
before the official decoder. Cause-Box-before-receipt field order preserves the
original W through both error payload destruction and Box deallocation, and
through all aliases. No source policy,
scalar/profile limit, C/P/W capacity, dependency or row permission changes.

New tests cover allocation-free quote refusal, preserved typed quote causes,
q−1 refusal before each error Box request, exact allocator-request size, original
cause identity in the error chain, cause-before-W drop, actual Box deallocation before refund and last-alias account
zero, plus independent plan/batch error-owner terms and small native error
controls. At source preparation these tests are **UNCOMPILED_UNRUN**. Existing
actual f32 selected Worker/Iceberg successes and its failed strict output remain
historical; they are not relabelled as qualification of these layouts. Fresh
compiled tests/strict and applicable source/artifact/native gates remain due.


### Iceberg dependency main2e synchronization — verified source7c

Exact `7c7d7f02`, lock5d9093f8, now passes the new combined-source qualification:
frontend2405/workspace1883, strict/selected Worker166/wire/Host, full Worker
selection matrix, all frontend selections, four newly executed independent
Delta43/89 and Iceberg40/41 modes with54/60 artifacts, and a real ordinary
release73-artifact proof. The new Saved Host `3db6a112…` / Worker `59f47251…`
is bound through the actual Worker chain. Eleven fresh compatibility tests
(10 spawned plus one semantic companion) pass with all source/bundle guards.
Fresh scoped native SQL/Plan/Profile, Parquet Preview, Delta checkpoint Bytes,
Iceberg wide-ID Properties/Raw, cancel/read-only/revision recovery, three themes,
400×270, retained Runs, source-FD zero and normal Quit pass. A separate
same-bundle Avro First rows Document supplement verifies all three rows and15
columns, Unicode/Union values,400×270 and a second clean Quit. Minimum-window
Raw scrolling remains unobserved and excluded. [The exact7c record](research/iceberg-application-dependency-selection-20261025.md#main2e-synchronization-verification--2026-10-27)
preserves prior e44/8d and interrupted results; later mainca2114 is outside
this verified ancestry. This dependency slice adds no
Complete source/P-C/W or production table-row authority; P4–P8 remain separate.


### Iceberg dependency mainca synchronization — verified source23d9

Exact23d9eb6c merges fixed mainca2114, preserving the reviewed dependency
selection and815/774/3309 graph. New same-source execution completes all14
compiler obligations, including1904 workspace/175 selected Worker/2418 Bun
passes, the122-command matrix, four independent locked modes and strict gates.
Fresh release73-artifact/backend and byte-bound saved App/Worker checks pass;
11 new confined cases and scoped five-format native compatibility also pass.
The new native record includes ORC/Avro SQL and sample evidence, Parquet Preview/
SQL/cancel/recovery/sourceChanged/Open Latest, Delta checkpoint Bytes, Iceberg
explicit JSON/71 Properties/three Raw windows/hex, themes, measured400×270
scrolling, all-source FD0 and normal Quit. Generic ORC Open refusal and metadata
SQL revision refusal remain explicitly recorded. This qualifies dependencies
only; Complete and production table rows retain their separate gates.
[The exact23d9 record](research/iceberg-application-dependency-selection-20261025.md#mainca-synchronization-verification--2026-10-27)
preserves interrupted and historical results. Final independent review remains
pending for this documentation update.


### 2026-10-28: held Delta footer pages through the shared leaf (ADR-0233)

`delta.physical` pages now come from `prisena-parquet-footer-document`
([ADR-0233](decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)):
the data file, its physical schema, its Row Groups, each Row Group with a
window of its Column Chunks, and each Column Chunk, 32 records to a window.
- The private request gains `column` and the sections `file`, `schema`,
  `rowGroups`, `rowGroup` and `columnChunk`. The earlier names are refused.
- Each page request is paid from the same footer planning P before it is
  made. The P admission term is the leaf's `upper_bytes` over its request
  bound, replacing the eight-record model upper.
- The encoded length is counted exactly before the receiver's quote.
- Source authority, member resolution, read limits, Required verification
  and drain are unchanged.

Iceberg's footer keeps its own model until it switches. Checks are recorded in
the [alignment plan](TABLE_DOCUMENT_ALIGNMENT_PLAN.md#ledger) ledger.

### 2026-10-28: held Iceberg footer pages through the shared leaf (ADR-0233)

`iceberg.physical` pages now come from the same leaf as Delta's: the data
file, its physical schema, its Row Groups, each Row Group with its Column
Chunks, and each Column Chunk, 32 records to a window.
- The source Scope still pays every request first, each bracketed for
  observation. The leaf's checkpoint is the same zero-byte reserve.
- The request gains `column` and the new section names; the earlier names
  are refused.
- The model's numbers (1,058 requests, eight-field maps, table validation
  scratch) are in the plugin's
  [footer ledger](../plugins/formats/iceberg/native/FOOTER_INSPECTION.md).
- Source authority, member resolution, read limits, Required verification
  and drain are unchanged.

Checks are recorded in the
[alignment plan](TABLE_DOCUMENT_ALIGNMENT_PLAN.md#ledger) ledger.

## Plugin guide migration checkpoints

This checkpoint preserves the source and acceptance notes from the shared plugin guide. Dated records describe their named revisions and cohorts.

Delta/Iceberg normal factories opt Preview and physical callbacks into Some local
profiles; ordinary SQL uses the common current-Task/source-funded binding.
The [native workflow](research/delta-iceberg-local-read-only-native-verification-20261027.md) binds the finite supported flows to the
Saved f985 pair. The feature matrix passes by explicit source composition;
final review/publication remains pending. Dated source-only/None
checkpoints below retain their original source status. The approved goal remains full local
read-only inspection, Preview and SQL through the generic path.

Delta/Iceberg local detail has a finite contract: historical Delta CDF rows,
table-member Page detail, stored Bytes, physical Preview, ORC/Avro child detail
are unavailable. `delta.cdf` remains retained
configuration/declaration inspection; `delta.bytes` remains captured metadata
byte windows, not a data-member read. Held-Parquet footer declarations use only
an already held member and do not grant physical rows or Page/Bytes access.
Their pages come from the shared `prisena-parquet-footer-document` leaf
([ADR-0233](decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)):
the data file, its physical schema, its Row Groups, each Row Group and each
Column Chunk, in the Parquet page grammar, every request paid from the
plugin's own original P. Every held data file opens its footer from the
listing that names it and from its own page, and the footer's data file page
leads back through the navigator's `member_links`: Delta's to the Add's file
page, Paimon's to the file's rows and its manifest entry's page, Hudi's to a
COW slice's rows and page or a MOR member's associations window.
Logical table Preview/read-only SQL and independent standalone plugins retain
their separate contracts. These limits require catalog/refusal/recovery and
native qualification; no new acceptance is implied by the source change.

Local read-only Delta Lake and Iceberg development plugins are approved under
[ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md).
Delta has a bounded JSON/checkpoint metadata implementation; Iceberg has a
normal Complete metadata factory source with labelled JSON compatibility,
implemented but uncompiled/unverified. Historical native acceptance remains
selected-JSON only. Row execution and broader Iceberg
manifest/delete interpretation remain incomplete. The [migration plan](TABLE_FORMAT_PLUGIN_PLAN.md)
separates dependency/source-authority prerequisites, adapter delivery and
source-bound native acceptance.

The `delta` plugin accepts one native local table-root grant and recognizes
only a literal `_delta_log` directory. A complete bounded immediate listing
selects the fixed latest Version and a complete checkpoint instance at or
below it, followed by every contiguous JSON tail commit. Without a base,
every JSON commit from 0 through V is required. Classic Parquet V1/V2,
complete multipart V1 and UUID V2 JSON/Parquet roots are supported within
the checked physical subset. V2 uses complete inline file state or exact
sidecars, never a mixture. No missing, malformed or incomplete selected
recipe silently falls back to an older Version or another checkpoint.
`_last_checkpoint` remains bounded Discovery evidence, not source authority.

The pure `prisena-delta` leaf shares typed constructors and one reducer
between JSON and checked Parquet actions. It retains active Add/Remove/DV
identities, tombstones, signed application transactions and latest domain
actions. Checkpoint state does not invent prior commits or the original Add
Version. History contains only actual JSON tail commits. Protocol/features,
mapping, DV/CDF declarations and non-Parquet providers remain visible metadata
with explicit row-admission limitations; data-file, DV and CDF payloads are
not read. Unknown non-null actions are refused. Unprojected known checkpoint
fields remain explicitly named as unread rather than fabricated evidence.

Delta's shared JSON source parser additionally refuses the exact decoded object
keys `$serde_json::private::RawValue` and `$serde_json::private::Number` before
Value construction, even when escaped, nested or after another member. Both
names are legal JSON; this is a Delta admission restriction against downstream
serde representation changes, independent of the selected feature mode. String
values containing a name and keys with a suffix are unaffected. The neutral
preflight has no serde-specific rule; its optional borrowed rejection list is
work-metered and an empty list preserves the original API behavior. Refusal is
`KeyRejected`, separate from JSON syntax failure, with the original quote offset
and no source excerpt. Original interruption causes and memory ceilings remain.
The [leaf/source proof](research/delta-json-key-policy-proof-20261024.md) records
six actual serde test units, aligned checkpoint/OCF/helper regressions and actual
Complete cohorts. All13 standard gates and eight paired Worker tests pass at
2f33c38e. Its new native pair rejects both keys, retains prior checkpoint Bytes,
recovers after restoration and passes ORC/Avro/Parquet regression, retained Run
evidence, source-handle release and normal retirement. These results establish
neither an enabled native vulnerability nor complete native budget/row admission.

Its generic Document offers Overview, Schema, History, Files/file detail,
Metadata, checkpoint/member facts and captured Bytes, retained state and
bounded original JSON/decoded-string windows. Tables use 100-entry windows;
Schema retains ancestor context. Text windows are at most 16 KiB; original
binary members use the standard fixed 16 KiB Bytes grid under ADR-0193.
Declared sizes/statistics/timestamps remain declarations; absent commit
timestamps and original checkpoint Add versions stay absent. Raw Parquet is
never serialized into purported source JSON. Long map names/values and domain
configuration have full decoded-value windows. The common overview omits
file size/source modification time and retains its own publication time.
All projection functions read only retained bytes/evidence, including after
source changes. Worker-minted log identities in private raw/Bytes requests use
canonical decimal strings, preserving every admitted Version across WebView
JSON. Rust also accepts legacy safe numeric identities but refuses unsafe
numeric requests rather than resolving a potentially rounded log. Decoded or
escaped value Code is decoder-native evidence; original log/member text and
bytes keep source-artifact provenance. State catalogs and complete values
preserve null/string types, including a literal string named null. The plugin has no Data Preview, Query, Generate or frontend
module; `delta-development.json` also selects ordinary Parquet capabilities.

Open permits at most 1,024 immediate log entries (1,026 raw including dots),
64 actual JSON tail commits, 32 checkpoint parts, 32 sidecars and 128 captured
metadata members. Each commit/checkpoint member is at most 1 MiB; all captured
source bytes total 8 MiB. JSON actions are at most 64 KiB; the shared action
count is 16,384. JSON admission permits 262,144 nodes, depth 32, 8 MiB aggregate
source string bytes and 64 Mi work steps. Embedded schema is at most 32 KiB,
512 nodes/depth 16; stats JSON is at most 32 KiB; distinct references at most
256. Normal relative UTF-8 paths are at most 4,096 bytes/32 components, each
at most 255 bytes. URLs, traversal, aliases and foreign/absolute references
are refused before corresponding member I/O. Sidecar paths resolve only
below `_delta_log/_sidecars`; declared size is checked against the held input.
The [physical guide](../crates/prisena-parquet-admission/README.md) owns supported
codecs/types/encodings and complete footer/Page/Arrow admission limits.

Immutable admitted JSON preserves fresh-deserialization capacity bounds for
the engine-unified IndexMap graph; the default BTreeMap graph is also checked.
One leaf ledger joins retained source/semantic ownership and live physical/
lexical permits, with 64 MiB retained/working policy ceilings. Native input
scratch and Document encoding use separate lifetimes inside the existing
8 MiB transient allowance; there is one 64 MiB semantic working reservation.
These are conservative component accounts, not RSS measurements. Independent
SDK raw/final semantic/Session audits combine at one capture seal within the
tighter of 64 MiB and Job/Worker retention headroom.

The SDK freezes descriptor-backed inputs. The log listing and checkpoint hint
are discovery observations: all must still match at Open publication, but
future commits/hint changes do not move a published Version. Selected JSON/checkpoint/sidecar
members are required observations, retained by descriptor and exact bytes.
Source Revision hashes root label/log-directory identity, selected Version,
recipe topology/order/roles/part/encoding, member witnesses and bytes; it uses neither an acquisition ID nor a clock.
No permanent Open Job context/deadline is retained. Retained projections do
no I/O; later source operations must use their own Job runtime and verify the
frozen required members. These input facilities alone do not admit row scans.

The private checked Delta constructor has a source-only contiguous JSON path:
1..64 logs0..Version,32KiB aggregate original JSON,8KiB schema and0..16 final
active Adds, with the same flat schema/one nullable String partition/NoDV
profile. Each active Add's actual version and physical line select its own
original tags declaration; None/null and Some(empty) remain distinct. Every
held log contributes its real witness to the official recipe/current Version,
including Remove-only logs. Original Task/P/C/W, per-log URL/clone and per-Add
parser/error payments remain explicit. Required verification fences all recipe
logs and final active data; removed files acquire no row source role. Normal
metadata-only/None declarations, NoPredicate/core filter refusal and engine
residual behavior stay unchanged. New tests and C/artifact/native acceptance
are pending; the [source ledger](research/delta-json-tail-source-binding-20261026.md)
distinguishes this slice from full checkpoint/DV/mapping/evolution/read-only work.

The gated active-data source strategy implements proposed
[ADR-0205](decisions/0205-bind-gated-delta-active-data-source-closure-at-open.md).
The [scoped acceptance](research/delta-held-data-native-acceptance-20261024.md)
records strict in-process source tests separately from normal-factory native
metadata regression and completed File/Run release/normal Quit at `fa33a003`.
That earlier generated factory remained metadata-only. An explicit native
`test-support` factory exercised the same Open body in strict candidate mode
through submitted TableRoot Jobs; it is not a WebView option or row Function.
Known unsupported metadata declines before data binding. A candidate uses the
same joint128-member/133-descriptor inventory for hint, metadata and active
Adds; any failure after strict binding begins aborts that Open with its original
cause. Data payload bytes remain unread. Reserved log directory case aliases
and held device/inode aliases of selected metadata/hint are refused as data
roles. Shallow Add/recipe IDs are prepaid and audited in the original capture,
retained by the same covered Session; strict revisions have their own fixed
held-source domain. This gated source mechanism is separate from official
normalization, physical/partition admission, provider/Preview/SQL and actual
strict confined/native row acceptance. The
[migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md) records those distinct gates.

The inventoried excluded core also has a process-only typed reconciled-seed
route under [ADR-0207](decisions/0207-import-reconciled-delta-seed-through-official-core.md).
It imports genuine fixed-Version protocol/metadata and the complete active Add
inventory through official schema/configuration construction, with NoDV and
NoStats execution. Predicates retain full residuals before limits; actual
metadata queue activity and original owning errors retain the caller's scope.
The [source guide](../third_party/deltalake-core/README.prisena.md) and
[finite proof](research/delta-typed-seed-proof-20261024.md) distinguish historical
verification from the main-based99f539a5 gates (43/72, both strict modes and
source/cohort/format pass). This independent
source mechanism uses existing merged APIs; runtime/source-closure and actual-
context mechanisms remain separate and supply no native authority here. Production
constructor/physical P/W, application dependency adoption and native rows remain
required. The accepted application evidence covers metadata only; the later ordinary Delta row source remains unqualified.

The later [excluded execution-controls proof](research/delta-execution-controls-proof-20261024.md)
at f4724337 on actual main6fa21acf validates and lends the actual execution Arc
before child work, retains it through lazy opening/cleanup, and admits format
rebuilds before cloning or delegation. Existing contexts keep no-op defaults;
metadata failures preserve their original owning causes. Pure layout getters
reflect actual controls without constructing work. Fresh43/82 tests and nine
source gates pass, but the global Scalar/layout gate remains false. These
excluded-core mechanisms are not adopted plugin/SDK contracts, a complete native
P/W allowance, ADR-0209 approval or application row authority. No new app native
smoke is supplied or required by this excluded-only source change.

P3a local native acceptance and exact tested source/executable hashes are
recorded in the [migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md) and its
[native record](research/delta-json-native-acceptance-20261022.md). This is
metadata acceptance only; remaining table stages stay required.

The `iceberg` plugin uses the existing `tableWithMetadata` picker and generic
TableRoot grant. Recognition checks the literal `metadata` directory; Open
captures the exact explicitly selected regular JSON member. It performs no
listing, latest-file discovery or catalog lookup. The same once-captured JSON
and paid leaf tree choose the mode before referenced I/O: the supported V1/V2
source-quote profiles select current-Snapshot Complete metadata, while
unqualified V1/V2 families retain labelled JSON declarations. Once Complete is selected,
missing/corrupt/unsupported references and admission/publication errors fail
without JSON fallback. Only its local list/manifest references are followed, using explicit
`NativeZlibRsDeflateV1` permission for Null and strict raw Deflate from the
captured Header. Compiled Snappy/Zstandard/Bzip2/XZ features grant no admission;
unsupported codecs fail without fallback. The original Open control funds
codec prepass and independent checked-reader working state before construction,
then original Schema/Value/official/retained owners keep their payments. This
new policy still requires actual this-round source/artifact/backend/C gates.
The finite ordinary path now captures admitted data/delete descriptors for
logical Preview/SQL. Historical selection and out-of-profile rows remain
unavailable. This implemented ordinary-Open path has compiled components and
has the recorded component/App/closed-Worker bindings and scoped native verification at f985; the feature matrix passes by explicit source composition and final
review/publication remains open. Its shell-free
[leaf](../crates/prisena-iceberg/README.md) checks one bounded v1/v2 declaration
tree, with original covered Session admission and final source verification.
Complete Documents page eight retained evidence records with512-byte cells;
legacy JSON pages retain32 declarations and their original renderer rules. Captured raw windows keep at most
8 KiB of original source at UTF-8 boundaries, displayed as original JSON or
explicitly labelled continuous lowercase hex when legal DEL/C1 bytes cannot be
represented as Code text. The same original byte offsets apply; hex uses two
digits per byte and at most 16 KiB. This changes no capability, wire type,
source I/O, permission, Session or Open account. Admitted optional collections remain unknown when absent; explicit
empty collections count retained declarations only. An absent current snapshot
is unknown; explicit null and -1 preserve distinct no-current declarations.
None establishes an empty table, active files/deletes or rows. Recognized
IDs/counters follow the leaf's i32/i64 domains; opaque unknown JSON integers
retain their existing policy. Any declaration containing a parsed float is
unavailable as a parsed projection, with original raw bytes still accessible.
The leaf guide owns the 64 KiB source, syntax/semantic bounds and prior quotes.
The initial normal inventory has130 metadata members/133 descriptor slots,
8MiB aggregate source bytes and the same64KiB selected-JSON ceiling. Referenced
OCF members have their existing1MiB per-file bound. Native retained/working
ceilings remain16/32MiB under the frozen user policy. Inventory bookkeeping
also increases for JSON-only Sessions. There is no Data Preview, Query or
Generate capability. Historical private-parent real-Host and browser checks
remain distinct from completed public-main automated checks at267f430b and
main6fa21acf checks at984db983. Confined/functional native checks pass at paired
source305cd0f5; a separate third cohort at that same pair passes native400×270
presentation and normal cleanup, as recorded in the migration ledger. That JSON-only slice did not adopt the separate official core/provider.
[ADR-0212](decisions/0212-adopt-inventoried-iceberg-core-and-provider.md) now
authorizes their exact application dependency selection. Normal factory source
now invokes finite Complete metadata capture; source/C and native qualification
remain required, and ordinary row authority remains unadmitted.
Corrected automated raw verification passes all 23 listed commands with
workspace at 8dc8fbb6 and the equivalent test-only a9ec61e9 follow-up explicitly
separated. The completed 267f430b gates and f96ae523 documentation retain their
past source binding. The [scoped native record](research/iceberg-json-native-verification-20261024.md)
records real selected-member paging, all three hex themes, mutation/refusal/
restoration, Parquet regression and File/Run/FD/normal-Quit cleanup. A separate
third cohort at the same305cd0f5 pair completes the native400×270 check.
Properties remain temporarily unavailable at that size; this does not change
capabilities or complete Iceberg rows. A separate fresh37454827/main638 pair
passes confined Parquet7/Iceberg2 and scoped explicit-member/raw/Parquet/
retained-Run/same-cohort-FD/normal-Quit smoke; older full/minimum observations
retain their original305 identity.

The inventoried Iceberg core/provider source mechanism under
[ADR-0208](decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
contains a restricted checked Value normalizer and actual per-execution metadata
reader injection. This source proof adds no plugin declaration or native
capability. Its [source guide](../third_party/iceberg-rust/README.prisena.md) and
[source-bound record](research/iceberg-checked-normalization-proof-20261024.md)
separate historical compiled results from fresh main-based source 7f647ac4 on
merged #716: all 22 tests and strict/source/cohort/format/actual-artifact gates
pass with unchanged source. Normalization merged in
[#717](https://github.com/prisena/prisena/pull/717) as 752d24d5.
The separate [private Complete OCF bridge proof](research/iceberg-complete-ocf-bridge-proof-20261024.md)
retains writer representation through physical EOF and original finite-fixture
ownership. Main-based bridge source 62c497aa preserves all 13 final private
source paths. Fresh verification at 9205ed81 on this actual parent passes 40/41,
strict/source/cohort/format and actual 54/60-artifact gates with warm reuse
explicitly recorded. Independent Standards and Spec reviews at 0fb5c684 each
report 0 actionable findings; PR #718 publication remains pending.
Production constructor/cold-bootstrap admission,
original Query alias/error payment, actual source/task drain, physical/delete
admission and native P5/P6 remain required. This excluded proof adds no native
plugin, application SDK/dependency adoption or row authority.

## Architecture integration checkpoints

Native Delta now selects exact inventoried deltalake-core 1.1.2, defaults false,
explicit datafusion/rustls, through the root patch under ADR-0209/0211. Whole-app
and ten affected engine-dependent packages require Rust 1.95, tested 1.98.1;
[BUILD](BUILD.md) owns prerequisites, lock identity and verification sources.
The earlier accepted metadata adapter did not invoke the provider. The ordinary
Delta implementation invokes the checked binder and opts `delta.preview.v1` and
`delta.physical.v1` into actual LocalLiveRead accounts; Iceberg similarly opts
its Preview and physical callbacks. The finite local workflow has scoped
f985 native verification. The table plan owns the feature-matrix and
publication records. [Current integration status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
Hudi's candidate Some Preview path has [separate pending gates](../plugins/formats/hudi/README.md#architecture-integration-checkpoints).
The SDK adds a pure source-declaration quote and admits only its two known
Notify/Semaphore native-lock Layout branches; original P/W ownership and unknown-
shape refusal remain. [PLUGINS](PLUGINS.md) owns that contract. SDK control/
allocator, standard and selected Complete results have exact source/artifact
bindings in the [verification record](research/delta-provider-dependency-adoption-verification-20261024.md).
Fresh independent core checks and new paired/confined/scoped native existing-
caller/table-metadata regression pass at46d4f28a. Final review and publication
are tracked in [#724](https://github.com/prisena/prisena/pull/724). The release SDK unit has features `[remote]`; its compiled-feature proof
is distinct from the earlier test-unit allocator witnesses and grants no rows.
Registration, wire, default-product selection and source/network permissions stay unchanged.

## Current table implementation and evidence

The finite ordinary Delta/Iceberg local read-only source has scoped native
verification at f985, including actual Some Preview/physical callbacks.
Original Task/P/C/W, held-source/final fences and source-free encoded-result
ownership remain distinct. The [current table ledger](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
records the explicit cross-source compiler checks, original 661 component reuse,
new f985 App/Worker and confined tests, and the [native workflow](research/delta-iceberg-local-read-only-native-verification-20261027.md).
The table plan records the 4d6/0bf feature-matrix composition and the
published integration. Dated source checkpoints retain their original
scope. [Integration PR #738](https://github.com/prisena/prisena/pull/738)

## Same-Open ordinary factory product scope

Delta/Iceberg ordinary local factories implement finite same-Open row closure,
generic Document Rows, registered read-only SQL and actual central-Task
Preview. Original-account encoding W and source-free result ownership stay
separate from physical source W. Compiler/frontend components at661 are
complete with explicit source-equivalence bindings. Scoped finite local
read-only native verification completes at f985, and the full feature matrix
passes by explicit source composition; final PR review/publication remains pending. The [current table status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
owns exact supported profiles, unavailable detail and remaining acceptance.

## Product scope authorization and earlier checkpoints

On 2026-10-22 the owner approved local read-only Delta Lake and Iceberg
development plugins through the same generic path
([ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)).
Delta has accepted bounded metadata with JSON and checked checkpoint replay. Its [ordinary row source candidate](research/delta-ordinary-row-factory-source-20261026.md) now declares finite Preview/SQL and a genuine Rows Document through the existing checked source; its finite ordinary local workflow now has scoped native verification at f985; the feature matrix passes by explicit source composition; final review/publication remains pending. Earlier Iceberg native acceptance covers the intermediate selected-JSON slice.
Its normal factory source now selects current-Snapshot list/manifest metadata
for its supported V1/V2 profiles, with explicit Null/raw-Deflate admission and
labelled unqualified-V1/V2 JSON compatibility. Other compiled codecs still
refuse without fallback; exact component reuse and a new f985 App/Worker chain are recorded separately.
That ordinary-Open path has scoped f985 native verification with its recorded
component/App/closed-Worker bindings. The feature matrix passes by explicit source composition; final PR review/publication remains open. Historical JSON
automated checks on main6fa21acf passed at984db983 and confined/functional native
checks at paired source305cd0f5. A separate third cohort at that pair passes
native400×270 presentation and normal cleanup. Fresh37454827/main638 also
passes a new paired build, confined Parquet7/Iceberg2 and scoped selected-JSON/
Parquet native smoke. The earlier full/minimum observations keep their source
bindings. Captured raw
windows keep at most 8 KiB of original source as UTF-8 JSON or explicitly
labelled continuous hex of at most 16 KiB, preserving source offsets and UTF-8
boundaries. The [scoped native record](research/iceberg-json-native-verification-20261024.md)
records all three themes, source-change behavior, Parquet regression and normal
File/Run/FD/Quit cleanup and the separately completed native400×270 cohort.
Historical automated runs keep their original bindings. Manifest metadata
interpretation and delete/Preview/SQL paths are implemented on finite profiles;
the finite f985 native workflow is complete, with passing feature-matrix composition and final review/publication still open. Historical CDF rows, table-member
Page/Bytes/physical Preview, ORC/Avro child details and out-of-profile row
families remain explicitly unavailable. The
[checkpoint metadata native acceptance](research/delta-checkpoint-native-acceptance-20261022.md)
is source-bound. The [migration plan](TABLE_FORMAT_PLUGIN_PLAN.md) distinguishes
these historical checkpoints from the completed finite f985 ordinary local
workflow. The feature matrix passes by explicit source composition;
independent final review and publication remain pending. Remote stores, catalogs, Generate and default inclusion are deferred.

An earlier Delta checked-source checkpoint had a contiguous-
JSON slice for up to64 original commits,32KiB aggregate logs and16 final active
Adds with the same flat schema/nullable String partition/NoDV profile. It uses
real original Add version/physical-line provenance and the current metadata/
Version; that initial checkpoint enabled no declared rows or Some profile.
The current ordinary implementation and its Some callbacks are recorded above.
Checkpoint/DV/mapping/evolution and full P4 were still outstanding at that
historical checkpoint. Current finite support and remaining unsupported families
are recorded in the [migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md); the feature
matrix passes by explicit source composition, with final review/publication pending.

## Required reading before changing Delta or Iceberg

**Delta/Iceberg migration:** ADR-0188 authorizes local read-only development
plugins. Before changing their dependencies, directory recognition/source
authority, adapters or acceptance, read `docs/TABLE_FORMAT_PLUGIN_PLAN.md`.
Read this plan and the [plugin guide](PLUGINS.md) before changing activation,
funding or supported source and profile boundaries.
Archived V1 code remains reference material; the plan separates approved
scope, implementation and verified native behavior. The
[Delta leaf guide](../crates/prisena-delta/README.md) owns its optional checkpoint
API and feature-mode checks; native Delta enables it, while isolated leaf
tests must select checkpoints explicitly.
Before changing Iceberg JSON admission, projections or source selection, read
the [Iceberg leaf guide](../crates/prisena-iceberg/README.md). JSON-only metadata
does not admit manifest/data/delete reads or complete a read-only plugin;
native acceptance is recorded separately in the table plan. Raw windows retain
at most 8 KiB of original source as UTF-8 JSON or labelled continuous hex;
the hex Code representation is at most 16 KiB.
