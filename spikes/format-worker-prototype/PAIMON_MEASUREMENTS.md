# Paimon worker v4 measured evidence — 2026-09-14

This report separates build measurements from the functional Paimon run. The
control is protocol-v3 commit `ad344bc34f00db92c182cf268f8d05d6717c944f`.
The v4 implementation is commit
`5bebd80550aea063ea45f486473074e13584e259`. Both cold builds used independent
targets with no compiler artifacts, cached dependency sources, Rust 1.94.0,
`dev.debug=1`, and the same Apple M2 Max host with 12 logical CPUs and 96 GiB
memory. The control ran first. Every result is one serial sample.

## Build observations

Times and process resources come from `/usr/bin/time -lp`. Cargo units are
decoded from the matching timing report; units may overlap, and their durations
include linking where applicable. The recorder is
`scripts/measure-dev-build.mjs` from merged PR #257.

| Sample | Real | User | System | Maximum RSS | Cargo units |
| --- | ---: | ---: | ---: | ---: | ---: |
| v3 control cold | 113.30 s | 271.46 s | 16.25 s | 1,349,599,232 B | 328 |
| v3 control warm | 0.17 s | 0.09 s | 0.07 s | 91,815,936 B | 0 |
| Paimon v4 cold | 139.64 s | 424.69 s | 37.19 s | 1,850,785,792 B | 514 |
| Paimon v4 warm | 0.39 s | 0.16 s | 0.12 s | 140,115,968 B | 0 |
| Worker build-marker change | 1.94 s | 3.70 s | 1.16 s | 1,848,786,944 B | 1 |
| Paimon timestamp invalidation | 2.25 s | 3.83 s | 1.83 s | 1,847,918,592 B | 2 |
| Real Paimon implementation change | 4.30 s | 5.24 s | 1.73 s | 1,838,071,808 B | 2 |

The v4 cold build took 26.34 seconds more than the v3 control, an observed
23.2% increase. Cargo emitted 186 more units, an observed 56.7% increase. This
is the cost of the complete measured source graphs in their recorded order, not
a repeatable estimate of Paimon's isolated cost. The two commits also differ in
the protocol, host authority, worker composition, drivers, and the narrow
production source seams.

The locked dependency graphs grew as follows. “Normal + build” adds build-time
package identities to Cargo's normal dependency graph.

| Executable | v3 normal | v3 normal + build | v4 normal | v4 normal + build |
| --- | ---: | ---: | ---: | ---: |
| Host | 14 | 14 | 22 | 23 |
| Worker | 249 | 260 | 398 | 412 |

The v4 worker graph contains two real `orc-rust 0.8.0` identities: Paimon's
upstream crates.io dependency with checksum
`32b9867c4e7343218682ba11aceae1310c80735ec2beaf6124a0f8f848dad197`, and
Prisena's ORC leaf dependency at pinned Git revision
`72e0363b74e1cba85d0368163ff72827d0c0cf7b`. Runtime selection does not remove
either identity from the statically linked worker.

| Cold Cargo job | v3 control | Paimon v4 |
| --- | ---: | ---: |
| DataFusion | 35.09 s | 35.43 s |
| `aws-lc-sys` build-script run | — | 23.41 s |
| `paimon-datafusion` | — | 22.55 s |
| `paimon` | — | 13.31 s |
| Worker executable | 4.23 s | 5.66 s |
| `prisena-paimon` | — | 2.45 s |
| Host executable | 0.37 s | 1.73 s |
| Protocol library | 0.34 s | 0.76 s |

These are selected Cargo compiler or build-script jobs. They overlap and must
not be added to each other or to the wall result.

Changing only `PROTOTYPE_WORKER_BUILD` rebuilt one unit: the worker job took
1.68 seconds inside the 1.94-second wall sample. The v4 host stayed byte-for-byte
unchanged, with unchanged modification time. Touching
`crates/prisena-paimon/src/remote.rs` without changing its contents then rebuilt two
units: `prisena-paimon` took 0.52 seconds and the worker took 1.44 seconds inside
the 2.25-second wall sample. The Paimon touch is a dependency invalidation probe;
it is not a semantic source change or a contract-change measurement.

The final incremental sample applies the exact #262 implementation mutation to
`crates/prisena-paimon/src/quick_look.rs`: baseline
`a7094d4b479b7b96e12b30ca18ed0d9b14516e4a93157ab1f59113166363b37c`,
changed `bfda73ee83c61fee18f5e6dc48b7d70ad54adb3952d401442e626e054c530bcf`,
then restored to the baseline hash. It rebuilt only `prisena-paimon` at 1.65
seconds, including 0.61 seconds of reported codegen, and the worker at 2.28
seconds inside the 4.30-second wall sample. The host remained unchanged.

| Artifact checkpoint | Bytes | SHA-256 |
| --- | ---: | --- |
| v3 control host | 1,932,624 | `40ffa27de7754bcb67f8d3bce91febb339f82713e81558d7fde28fea7f317083` |
| v3 control worker | 241,594,344 | `834ff746091d7fd20971eb075ee1581841282399b1b668f6b9e59915106d0c8c` |
| v4 host, unchanged across all three incremental probes | 2,626,448 | `9464fab7ad7b8d540c6f1ae6624bd6ca13915eefa860b6c16d569928ebbb64ed` |
| v4 worker after build-marker change | 301,638,440 | `6762b74275ff3679054e1f675e80f94eeab26640cd7a6dfdd7b4335fad7fcb34` |
| v4 worker after Paimon touch | 301,638,440 | `212361c1e94b52dc3a53c6b7ccdfb0e700358398755a90fdc59efff11a7ba295` |
| v4 worker with real mutation | 301,614,296 | `45eabe2822ce2b6d98f5b531dbbe4d5fbd285439688fa41dfec5e43baa1c0cb7` |
| v4 worker after untimed source restoration | 301,638,440 | `99ff1f068c276b974af8a587644ccea6104c7ffcae06a804537c48c405b6fc5e` |

The v4 cold worker hash was not captured before the subsequent rebuilds and is
therefore omitted. Functional-smoke artifact hashes were produced by a separate
compatible target and are recorded separately in the JSON report. The restored
worker has the original size but a different hash from the pre-mutation worker;
separate incremental links are not claimed to be byte-for-byte reproducible.

## Layered comparison with the static experiment

The [#262 static comparison](https://github.com/prisena/prisena/pull/262)
changed real Paimon implementation code: it replaced
`BTreeSet` membership with `HashSet` membership while preserving the output Vec
and first-seen order. Its small direct host took 3.72 seconds; its paired
injected-adapter host took 3.11 seconds and kept the corresponding core and shell
units Fresh. Those two samples are directly paired, though one sample per route
does not establish a stable 0.61-second saving.

The actual application control for the same #262 source mutation took 9.25
seconds without the frontend hook. It rebuilt Paimon, the real core, the Tauri
library, and the final executable. That result anchors the current downstream
invalidation cost, but it is a different build graph from the small static
hosts. Unit durations overlap and cannot be added into an expected saving.

| Evidence | Trigger | Wall | Valid interpretation |
| --- | --- | ---: | --- |
| #263 v4 worker | Real membership implementation change | 4.30 s | Paimon leaf and worker were the only two rebuilt units |
| #262 static direct | Real membership implementation change | 3.72 s | Small direct host rebuilt downstream units |
| #262 static injected | The same real implementation change | 3.11 s | Small injected core and shell stayed Fresh |
| #262 full application | The same real implementation change | 9.25 s | Current full Rust application invalidation anchor; no frontend hook |

All four rows now use the same source mutation, and the 22-file
`partitioned_buckets` fixture is byte-identical across #262 and #263. Their wall
times still come from different build graphs and serial single samples. They do
not establish a stable winner. A route decision still needs repeated,
order-balanced samples and a production-shaped static extraction.

The paired #263 baseline/mutated worker run holds 12 fields stable: exact count
and selected rows, the order-sensitive and oracle-normalized row comparisons,
normalized Quick Look, Open and both Query source reads, final worker and broker
reads, closure, authority, opened counts, and projection-view sequence. The
normalized Quick Look hash is
`393d287a671af393c6f660b63b90c334c8cbacdca74d4d2ada5aa5e46aabe89e`.
Open remains 34,569 bytes / 109 calls; the two Queries remain 19,917 / 18 and
20,544 / 20; final worker and broker reads remain 76,806 / 150 and 62,284 / 58.
The closure digest remains
`sha256:a58f53626606e8f0cc75bf706d6b1db72bbaf68da1bf6d984fe1a76e8b16d5f9`,
and authority retains 16 binds, seven descriptor acquisitions, 237 filesystem
probes, one freeze validation, ten Query validations, and 58 complete ranges.

The `partitioned_buckets` manifest has 22 files and digest
`5593f7028e64ffe579e6efafa12ccbe84589ccead05547238608baab8a17e95e`
in both issues. The 41-file `showcase_pk_dv` manifest also matches at
`adf87c959a34afcf1c4f57533ec07989553c7313263f32abfd07c56e1413ce66`,
but that showcase is outside #263's admitted four-fixture oracle. Its retained
child projection failed in the diagnostic worker run, so it supports no paired
runtime claim here.

| Source behavior | #262 static route | #263 worker route |
| --- | --- | --- |
| Authority | Constructor-owned canonical `PathBuf` | Host-owned table dirfd with descriptor-relative no-follow opens |
| Execution | Open, Quick Look, and Query in process | Supervised first-party worker process |
| Child and metadata I/O | Direct in-process source use | Parquet child fd; metadata and Operator through typed broker operations |
| Transport counters | No worker or broker counters | Separate worker and host-broker counters |

The source-read boundaries differ, so numeric transport counters cannot be used
as an efficiency comparison between the two architectures.

## Functional and source-authority evidence

The v4 smoke executes `COUNT(*)` and a complete bounded `SELECT *` against four
checked-in Java-reference fixtures. It compares all returned rows, rejects three
write statements, checks retained projections perform no new reads, and reaps
the worker. The worker advertises `parquet`, `csv`, and `paimon`; those formats
are statically compiled into one executable.

| Fixture | Rows | Native child views | Open checkpoint | Worker final reads | Host broker reads | Wall |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| append-only Parquet | 5 | 4 | 18,225 B / 47 | 36,003 B / 68 | 32,944 B / 36 | 224,695 µs |
| partitioned/bucketed Parquet | 12 | 7 | 34,569 B / 109 | 76,806 B / 150 | 62,284 B / 58 | 213,756 µs |
| ORC append | 3 | 2 | 11,244 B / 25 | 23,169 B / 52 | 23,169 B / 52 | 226,584 µs |
| Avro append | 4 | 4 | 16,212 B / 79 | 32,722 B / 96 | 32,722 B / 96 | 230,689 µs |

The Open value is an earlier checkpoint in the worker ledger, not an additional
counter. Worker and broker values also overlap and must not be added. Parquet
children read transferred descriptors inside the worker, so their worker and
broker counters differ. ORC and Avro use bounded broker ranges and their
successful complete-delivery counters match. These are logical source-delivery
counters, not physical disk bytes, syscall counts, or a cross-format efficiency
benchmark. The fixture wall values are functional invocation observations, not
build times or a repeated runtime benchmark.

Each frozen table closure has one selection-only LATEST object and one negative
observation; every other positive is Query-required:

| Fixture | Bound bytes | Present | Query | Selection | Missing | Closure digest |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| append-only | 9,132 | 11 | 10 | 1 | 1 | `sha256:354d855d2eee21126ed800a1707203fa1943b400877e309769c734038eb25460` |
| partitioned/bucketed | 19,433 | 15 | 14 | 1 | 1 | `sha256:a58f53626606e8f0cc75bf706d6b1db72bbaf68da1bf6d984fe1a76e8b16d5f9` |
| ORC append | 5,630 | 8 | 7 | 1 | 1 | `sha256:8fdc904722dda110b00c49dd5a051e116405a197e9c02effa5f790d260ac3c3f` |
| Avro append | 8,291 | 11 | 10 | 1 | 1 | `sha256:2ac6d4ff9cdb7577bce1a4d396290db57b7dbb69ffcc8d87e3573957e13d83f4` |

The authority caps the closure at 2,048 objects, each range at 1 MiB, and
complete worker delivery at 1 GiB or 100,000 calls. Missing, malformed,
`i64::MAX`, and stale-with-N+1 LATEST cases all exit unsuccessfully, publish no
Session, and report the joined, runtime-dropped, zero-active Open terminal. The
wire reports contain no canonical table path. This deliberately narrow version
does not implement Paimon's listing fallback.

The held-read cancellation gate issues Cancel with one active read and one active
work guard at 18,815 bytes / 48 calls. The terminal preserves those counters,
sets both active counts and the held count to zero, records both guards canceled,
drops the Runtime, and joins the thread in 59,481 µs. It proves admission closure
and drain for the deterministic held completion. It does not prove an arbitrary
disk syscall can be interrupted or establish a cancellation-latency benchmark.
A subsequent count Query still returns five rows.

The spike lock contains 494 external package identities, and all 494 match the
root lock by name, version, source or immutable revision, and checksum. This
identity subset check does not make the worker dependency graph small; it includes
the real duplicated crates.io and pinned-git `orc-rust 0.8.0` identities.

## Final validation

The final source passes 59 spike workspace tests: 21 host, 9 protocol, and 29
worker tests. It also passes 63 `prisena-paimon` tests and the focused Parquet
File optional-pool test. Native Parquet, CSV, and Paimon v4 smokes pass, including
mixed v3/v4 rejection. The spike workspace and the changed root crates pass
all-target Clippy with warnings denied; root and spike formatting pass. JSON
parsing, raw and implementation hash recomputation, machine-path scanning, and
diff checks also pass. The identical real-mutation build and paired
`partitioned_buckets` runtime comparison pass as well. This statement does not
claim a final code-review result.

## Evidence boundary

The JSON companion records all 27 implementation-file hashes at the v4 commit,
57 raw build/runtime file hashes, portable reproduction commands, exact resources,
and machine-neutral target roles. Raw HTML, Cargo-unit arrays, fixture reports,
and logs stay ignored under `results/paimon-v4/`; they are not copied into the
tracked report. A sandbox-denied `/usr/bin/time` preflight is retained as a raw
failure record and is not counted as a measurement.

This remains a trusted, unsandboxed, first-party process experiment on macOS. It
opens one source or table per worker invocation, statically links all three top-
level formats and Paimon's native children, and provides no production loader,
multi-Session scheduler, remote credential path, stable SDK, native GUI acceptance,
packaging, signing, or distribution evidence. The 256 MiB DataFusion pool is an
accounted engine pool rather than a whole-process or build RSS bound. Valid LATEST
is required; listing, catalogs, mutation, and historical selection remain outside
this slice.
