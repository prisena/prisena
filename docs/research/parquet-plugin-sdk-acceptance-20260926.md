# Complete Parquet SDK execution and local acceptance, 2026-09-26

The working-tree implementation completes S00–S05 and S07 of the
[execution plan](../PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md). S06 is explicitly
deferred on the evidence below. No commit, push or external issue was created.
This is local macOS acceptance, not signing, notarization, remote-release or
other-format acceptance.

## Delivered behavior

- All four complete Parquet plugins use the typed same-build authoring entry.
  Basic and verifier have source-only File views without fabricated metadata,
  unavailable actions or empty asynchronous loaders. Generated manifests own
  identity and capability rosters. The heterogeneous mounting adapter is internal;
  plugins retain associated Session/File/Run types at authoring time.
- `parquet-auditor` independently implements all five capabilities, with its own
  native adapter, schema model, Preview state, decoder and private Summary/Rows
  pages. It is a local-file development contribution, excluded from the default.
- `frontend.parquet.v2` fingerprints reachable public declarations and explicit
  semantics. Per-plugin canonical wire declarations produce versioned `.schema2`
  private profiles. Exact source/package/application receipts remain separate.
  The compiler-only generator does not execute plugin code; stale or mixed
  bindings still fail normal checks and admission.
- Plugin-owned conformance drivers supply executable private-result oracles and
  independent DuckDB readback. A missing oracle, foreign result, incorrect value
  or undeclared request field fails. Shared lifecycle tests do not interpret a
  particular plugin's private DTO.
- Opt-in `retained*` diagnostics count Workbench ownership and original encoded
  bytes without traversing/copying private payloads. The existing bounded log
  remains disabled by default. The [authoring guide](../FORMAT_PLUGIN_SDK.md)
  covers the public entry, examples, identity updates and failure recovery.

Named development-format, table-child and producer-less mock/test adapters
remain as documented in P09. No runtime installer, result eviction, new Tool,
global scheduler or independent-version compatibility promise was introduced.

## Exact candidates and environment

Starting source was `main@a9ff8a6adfb8672712cc40714abff4484066e526` plus the two
planning documents. Implementation remains uncommitted. All four ordinary
release builds completed `prisena:build` and `prisena:verify`; every archived
application artifact was subsequently rehashed and mode/size checked against
its receipt. Full receipts, source-manifest hashes and verified file lists are
in [receipts.json](parquet-plugin-sdk-20260926/receipts.json).

| Configuration | Application receipt | Prepared receipt |
| --- | --- | --- |
| Default A | `1903338a2639ddb3c1d9173d37fc1234fbef38c51cde9a5606a8d309527d9959` | `dc63f44e6c4bc62bc25dccb7bfb4133c0c7338dc03d9f1830fe99d7981274d1e` |
| A + basic | `a02e957a1e80175bca700ea228f4211e4fbfb40c5a588a76e28564d0e5e43f45` | `5365fef07cde925d497b8536f048ff794578d4e99e9c9dd0505a3482d0151b88` |
| A + verifier | `440f6cf22dc67cbeaa23eed0def3c8ac4f7dc6f18f7458bc7c5b68eadd0f4567` | `0a713d22ec19fa963397f4594a5053cedac70e952a21dd505b4e549fc3f17a26` |
| A + auditor | `e9aaaac3467755f77c740969a5a8cf9653d93c76162ae9533c8e1f571d729ddb` | `eaaf14ce52579ea37c401dc58f503e5266cbe24e9d7167bf6ff7ab782a1d0d9a` |

Machine: Apple M4 Pro, 12 logical CPUs, 24 GiB RAM, macOS 27.0 arm64;
Bun 1.4.0, Rust 1.94.0, DuckDB CLI 1.5.0. Builds used the selected Xcode
MacOSX26.4 SDK. The ambient Command Line Tools SDK27.0 was incompatible with
that compiler (`arm64e.x1` linker failure); a minimal C link reproduced the
failure and passed with the selected matching SDK. The build subprocess removed
forbidden ambient compiler overrides and set `SDKROOT` from `xcrun`; no global
compiler/environment setting changed.

The preserved P09 A+verifier baseline receipt is
`37b3272131b6f80ffa8832ae736f258a5e5f5528f09ff09f90cefd50b0614d23`.
Its archive was verified before use. Fixture hashes remain those in
[S00](parquet-plugin-sdk-s00-20260926.md): the 6,000-row demo, five-row REGION and
96,000 × 128 wide file. Candidate performance compares A+verifier with this
same composition, not a single-plugin build with a dual-plugin build.

## Automated gates

| Gate | Result |
| --- | --- |
| TypeScript, including positive/negative SDK fixtures | Passed |
| Frontend suite | 2,066 passed; 13,740 assertions; 182 files |
| Locked Rust workspace, serialized | 820 passed; 3 ignored in the ordinary suite |
| Real prepared-package conformance | A+basic, A+verifier, A+auditor and Preview-without-Query passed; explicit native lanes invoke the package scenarios rather than counting ignored tests |
| Workspace and Parquet/auditor feature-graph Clippy | Passed, warnings denied |
| rustfmt, import boundaries and generated drift | Passed; all 8 import-boundary adversarial tests passed |
| Public-contract mutation gate | Passed: reachable type changes affect identity; renderer/comment/derived artifact changes do not |
| Selected frontend exclusion | All 20 profiles passed |
| Engine-free Host dependency graph | Both macOS targets passed |
| Insertion/removal against this dirty tree | Passed, including native preparation and exact restoration; no caller commit or checkout mutation |
| Ordinary application build/verify | All four receipt-bound configurations passed |

The [insertion report](parquet-plugin-sdk-20260926/insertion-removal.json)
records `workingTreeIncluded: true`, native preparation, and starting source hash
`10f75a44cfdd595c419be47b41dbec6a52e1b2d371eddb07269d81fabba244d7`.
[Validation provenance](parquet-plugin-sdk-20260926/validation.json) records
commands, log hashes and counts. Full local logs remain under `/private/tmp`.

Two issues were found and resolved during execution. Side-effect-free frontend
and Query constructors needed `@__PURE__` annotations: the narrow Open-only
bundle first retained 10,617 bytes of the unselected default module, then passed
after the annotation; the full 20-profile matrix passed afterwards. A stale
Rust test expected three public semantic inputs where the V2 closure has two.
An earlier native EOF occurred while different-feature Cargo invocations shared
one named executable; the exact handshake and full workspace passed serially
without a runtime workaround. These earlier failures are not accepted runs.

## Native functional matrix

All UI actions below used the actual release-profile WKWebView applications.
Package/RPC and pure frontend tests are identified separately where they supply
the deterministic fault coverage.

| Area | Observed result |
| --- | --- |
| Default A | Native picker; REGION metadata; Preview rows; Row Group/Page; explicit Introspect; five physical entries; seven-byte stored payload; Query; four deferred Plan artifacts; bounded Arrow view |
| Open-only basic | Own minimum source and proof page; absent Preview/Query/Generate visibly explained; changing default to A did not retarget B's Open Latest; a new independent Open used A |
| Verifier | Own Query decoder and Summary/Rows rendering; COUNT returned 5; no offered Plan/Arrow pages; canceled held B Query produced no new Run while A remained usable |
| Auditor | Five rows, three fields and actual schema names; Preview contained AFRICA/AMERICA; private verification route explained unavailable Preview; COUNT returned 5 through its own Run model |
| Frozen work/defaults | Accepted A Generate continued after default changed to B; a later independent B Generate used B. Real-package/default tests also cover waiting Open/Generate and producer binding |
| Two owners | Independent Generator drafts; both owners reused each plugin's application-wide process; closing the second owner preserved the first owner's Sessions/Runs |
| Concurrency | Held B Query overlapped successful A Query; A Query completed while B Generate remained GENERATING; A/B SF1 Generate batches had 32 paired CPU-active observations over 5.728 seconds |
| Failure isolation | Terminated only identified test Worker PIDs. B loss preserved B's old Run and A Query; after explicit B Retry/Reopen, A loss preserved A's old Run and B Query. Retry opened no File automatically |
| Editor Window | Default near-8-MiB Run retained Arrow/625 output/500 captured rows across detach/return. Verifier private Rows page completed three further detach/return cycles with the same Run ID and value 5 |
| Presentation | Representative light/dark, System restoration, native 768×846 narrow window, keyboard Tab navigation and restored window size. Reduce motion was enabled for an auditor held-Query/Cancel surface check and restored to its original off setting |
| Wide file | Native Open showed 96,000 rows, 96 Row Groups and 128 leaf columns with bounded folded presentation |
| Teardown | Final Quit reaped all task Host and Worker processes; no other application was terminated |

The generate-overlap sampler uses `ps` recent CPU, not exact Job start/end
timestamps; the two accepted UI batches and complete independent outputs also
support concurrency. Earlier attempts without overlapping B activity are
explicitly excluded in the [overlap record](parquet-plugin-sdk-20260926/generation-overlap-summary.json).
Fault controls remain non-shipping. Local deferred-display failure/retry and
publication/collision races pass deterministic frontend/package gates; no
release-bundle asset corruption was used to claim a WKWebView display-fault pass.

DuckDB independently read every generated output. Default and auditor SF0.01
counts were `5, 25, 100, 1500, 2000, 8000, 15000, 60175` in REGION, NATION,
SUPPLIER, CUSTOMER, PART, PARTSUPP, ORDERS, LINEITEM order. Both overlapping SF1
batches contained `5, 25, 10000, 150000, 200000, 800000, 1500000, 6001215`.
Both LINEITEM outputs had order-key range `1..6000000` and quantity sum
`153078795.00`. [Readback](parquet-plugin-sdk-20260926/verifier-generation-readback.json)
and the default/auditor readback files retain the exact values. Outputs were
created only in the task-owned native temporary root and were preserved.

## Latency observations and local regression rule

Each composition has five independent app/Worker/Session first-Query samples,
20 consecutive warm Queries, and 11 additional Queries in three lifecycle
batches: 72 accepted Query samples altogether. “Cold” does not mean a cold OS
page cache. Compilation had finished before accepted measurements. Earlier
pilots with builds active were excluded. All accepted results drained 625 rows
and retained 500 from this fixed query:

```sql
SELECT repeat('a',3930) AS a, repeat('b',3930) AS b,
       repeat('c',3930) AS c, repeat('d',3930) AS d
FROM data a CROSS JOIN data b CROSS JOIN data c CROSS JOIN data d
```

Encoded private results were near the default 8 MiB bound; exact per-Job sizes
vary slightly with identifiers/timings. The original wire bytes are recorded,
not a second serialization. Tracing was enabled in both compositions. A sample
required its receipt, unique Job, provider, epoch, attempt and all eleven
stage readings; zero measured Queries were rejected or truncated. Five cold
Open stage sets per composition are also in the raw log; no warm Open/Preview/
Generate latency comparison is claimed by this focused SDK experiment.

After baseline measurement and before candidate measurement,
[regression-policy.json](parquet-plugin-sdk-20260926/regression-policy.json)
fixed an investigation threshold: warm first-frame p95 at most 477 ms (baseline
324 ms plus its full observed 153 ms range), cold p95 at most 500 ms, with a
local 500 ms interactive-result ceiling. This is an engineering triage rule,
not a release SLA or a statistically established optimization target.

| Stage, milliseconds | Baseline cold p50/p95 (5) | Candidate cold p50/p95 (5) | Baseline warm p50/p95 (20) | Candidate warm p50/p95 (20) |
| --- | ---: | ---: | ---: | ---: |
| Worker execution | 12.72 / 26.35 | 14.65 / 29.59 | 11.11 / 12.35 | 12.28 / 15.15 |
| Terminal observed | 166 / 167 | 165 / 168 | 164 / 166 | 164.5 / 166 |
| Result bridge | 69 / 72 | 69 / 70 | 63 / 69 | 62.5 / 65 |
| JSON decode | 3 / 7 | 2 / 3 | 3 / 3 | 2 / 3 |
| Plugin decode | 2 / 3 | 3 / 3 | 1 / 1 | 1 / 1 |
| React commit | 256 / 264 | 255 / 258 | 243 / 254 | 245 / 251 |
| First frame opportunity | 333 / 347 | 331 / 342 | 308.5 / 324 | 312.5 / 323 |

The candidate did not trigger the recorded latency investigation thresholds.
This is not evidence of an engine speedup. Quantiles use nearest rank; five
cold samples make p95 the maximum. Raw [samples](parquet-plugin-sdk-20260926/query-samples.csv),
[stage records](parquet-plugin-sdk-20260926/performance-stages.jsonl) and
[summary](parquet-plugin-sdk-20260926/latency-summary.json) preserve all values.
Stage clocks stay within their original realm/process; durations are not added
into a fabricated cross-process timeline. CUA action/capture wall time is not
reported as application latency. The existing frame-gap probe stops at terminal
observation and proves no post-terminal stall or Long Task bound.

## Retention, resource observations and S06 decision

Native candidate readings at 1/5/10/20/21 Runs matched unique Run, Run-object,
payload-object and Tab counts, with one additional Latest reference to the same
last object. The 21-Run encoded equivalent was 176,010,547 bytes. Closing an old
Run removed its final Workbench reference; closing all Run Tabs left exactly one
Latest payload. Replacing Latest retired that old reference. Closing File while
Run remained left the Run readable. Closing the last reference produced three
separate all-zero Session/File/Run/payload/byte/lease snapshots across the three
lifecycle batches. No unknown sizes or partial scans were accepted.

The existing collector flushes queued readings at instrumented operation/frame
boundaries. The next Open flushed the preceding final-close reading; the final
wide-file Open made the third zero snapshot observable. The recorder itself
does not add a timer or native-call loop. [Raw ownership readings](parquet-plugin-sdk-20260926/retention-samples.json)
retain their owner-realm sequence. Fifty deterministic lifecycle cycles also
verify idempotent retirement, Worker loss and preservation of a sibling scope.

Physical footprint was captured for the Host, its Worker child and the uniquely
new associated WebContent process in one `footprint` invocation per checkpoint.
Eighteen samples had no tool errors/warnings. These are concurrent current
footprints; per-process lifetime peaks are never summed.

| Checkpoint | Baseline current total MiB | Candidate current total MiB |
| --- | ---: | ---: |
| 1 Run | 287.0 | 281.7 |
| 5 Runs | 438.0 | 432.5 |
| 10 Runs | 631.4 | 631.8 |
| 20 Runs | 1070.2 | 1257.2 |
| 21 Runs | 1120.5 | 1275.2 |
| Latest only | 1106.6 | 865.5 |
| Closed batch 1 | 1140.2 | 874.6 |
| Closed batch 2 | 1532.0 | 825.9 |
| Closed batch 3 | 1839.6 | 843.0 |

The higher candidate 21-Run sample is mostly WebContent (740.6 versus 566.8 MiB).
After closure its WebContent naturally fell to 197.5 MiB by batch 3; the baseline
had not collected at the same checkpoints. No forced GC or heap-size estimate
was used. This non-interleaved, small resource experiment establishes neither
a peak-memory improvement nor an exact return-to-start guarantee.
[Per-role samples](parquet-plugin-sdk-20260926/footprint-samples.json) include
times, durations, RSS, current/peak footprint and PID attribution.

Host footprint rose in both versions across closed batches: baseline
417.7 → 498.5 → 579.3 MiB, candidate 415.6 → 496.5 → 577.0 MiB.
Source inspection explains a material retained owner: `delivered_results` and
delivered Query snapshots intentionally outlive the last Session reference.
The existing native lifecycle test requires repeatable Fetch and a delivered
Run envelope even after that reference closes and the Worker exits. Owner
teardown clears those native snapshots. Workbench zero counts therefore do
**not** mean zero native result bytes or constant memory for a long-lived owner.

S06 is deferred: no new SDK-specific orphan lease or Workbench retention was
demonstrated, and changing this native delivered-result policy would introduce
the eviction/reconciliation decision explicitly outside ADR-0154. No generic
disposer is added without a demonstrated resource need. Long-lived-owner native
snapshot growth remains an explicit limitation, not a solved leak or a passed
footprint SLA. Final Quit reaped the task processes.

The bounded probe's [reproducible Bun microbenchmark](parquet-plugin-sdk-20260926/retention-probe-overhead.ts)
and [raw timings](parquet-plugin-sdk-20260926/retention-probe-overhead.json)
cover 21 retained Runs, disabled/enabled recording and 100 × 100 calls after
warm-up. This checks mechanism cost only; it does not isolate WKWebView tracing
overhead. Redaction, clearability, scan limits and truncation remain tested hard
gates; no zero-overhead claim is made.

## Acceptance limits and retained artifacts

All implementation and automated gates above passed. Native functional checks
and the focused latency rule passed; memory remains a labelled observation.
Signing, notarization, remote Silo/release, x86_64 native UI, a complete repeated
theme/alignment matrix, independently versioned plugins, unknown-format extension
proof and release latency/footprint budgets were not accepted by this work.
No external CI run is inferred from local results. Deterministic display-fault
and publication-race tests are not described as physical UI fault injections.

The [artifact manifest](parquet-plugin-sdk-20260926/sha256-manifest.json) hashes
receipts and sanitized measurements. Native bundle archives remain in
`.scratch/sdk-candidates/`; task outputs/logs remain in the temporary root named
in [measurement-runs.json](parquet-plugin-sdk-20260926/measurement-runs.json).
For repository publication, workstation-specific prefixes in derived path fields
use `<repository>` and `<native-fixture-root>`; the local mapping is retained in
`.scratch/sdk-native-session.json`. Original local records were preserved before
normalization. The CSV export also uses repository LF line endings. Measurement
values, process identities and exact build receipts were not changed; the
artifact manifest hashes the portable published copies.
System appearance, reduced-motion setting and the default whole Parquet plugin
were restored. No credentials, existing user outputs or unrelated processes
were modified.
