# Result ownership verification, 2026-10-02 / 2026-10-03

Phase 2a of the [reliability plan](plugin-reliability-plan-20261002.md), based on
`d1c2a5b4` plus the result-ownership working-tree changes. The decision is
[ADR-0163](../decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md).
Native observations continued past midnight, Asia/Shanghai. No source fixture,
dependency pin, permission or Worker protocol changed.

## Automated evidence

- Full frontend suite: 1,411 passed, 0 failed; frontend build and no-recordings
  check passed. The final focused result-client suite passed 33 tests, including
  the correction that decoder refusal uses a different, unsettled Job.
- Locked Rust workspace: 517 passed, 0 failed, 0 ignored; rustfmt and workspace
  Clippy with warnings denied passed.
- Generated wire/plugin consistency, semantic marks, import boundaries, all
  five selected frontend profiles, Host graph and Worker feature/selection
  checks passed. The default workspace totals do not substitute for the real
  plugin feature matrix, which also passed.
- Core tests cover FIFO count/byte/age bounds, non-refreshing retries,
  concurrent Open settlement, opposite settlement, expiry/eviction, exact replay
  after retirement and Worker loss, and old Generate receipt replay leaving the
  newer output binding intact. The Tauri IPC test reissues the actual ack command
  after it has already retired the Job and confirms the same receipt.
- Client tests cover at most three settlement attempts, one fetch and one
  decode, exact native timeout classification, explicit refusals/schema failures
  not retried, unavailable receipts not delivering values, and decoder refusal
  preserved after discard reconciliation.

An initial shared Cargo target across parallel worktrees reused incompatible
project artifacts and caused a feature-gate compile failure. That attempt is
excluded. All worktrees were moved to independent targets; all fourteen project
packages were cleaned from each target, preserving external dependency caches.
The full root checks above were then rerun successfully. This was a build-cache
isolation problem, not a waived source failure.

## Deterministic result-retention baseline

The actual Parquet adapter ran over the in-process gRPC runtime and native Host
API, using the canonical fixture. The test performs 120 Preview Jobs and six
Queries, checks Preview offsets/values and COUNT = 6,000, and observes ownership
before fetch, after fetch, after claim and after retirement.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query \
  host_query_tests::parquet_preview_and_query_claims_transfer_all_host_payload_bytes \
  -- --exact --nocapture
```

Final isolated-target measurement:

| Reading | Observed |
| --- | ---: |
| Preview Jobs | 120 |
| Query Jobs | 6 |
| Maximum fetched raw result bytes held by the Host | 108,996 B |
| Fetched raw result bytes after every claim, including the last | 0 B |
| Jobs after retirement | 0 |
| Remaining exact settlement receipts, including Open | 127 |
| Accounted settlement metadata | 105,358 B |

Each fetch held exactly its real frame length until claim. The caller's saved
Query frame remained decodable after Session release and Worker connection loss.
This measures owned encoded/structured cache contents, not process RSS,
allocator release or WebView heap; it is not a spawned-process memory benchmark.
The previous owner-lived-copy behavior remains documented in the historical
[2026-09-26 measurements](parquet-plugin-sdk-acceptance-20260926.md).

## Native and browser smoke

Native debug Host and adjacent Worker were copied into an isolated, locally
ad-hoc-signed `Prisena Result Smoke.app`. The identifier was
`app.prisena.result-ownership-smoke-20261002`, frontend at localhost port 1436,
Worker selection `parquet-development.json`, macOS 27.0.1 arm64, pinned Rust
1.98.1 and Bun 1.4.2. The unchanged canonical fixture SHA-256 is
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.

| Case | Result |
| --- | --- |
| Native picker/Open | 6,000-row Document opened with a real ready Worker |
| Repeated Preview | Native windows 0–49, 50–99 and 100–149 of 6,000 remained correct after acknowledgement |
| Two Query Runs | COUNT returned 6,000; a second `SELECT 2 AS n` returned 2 |
| File closed while Runs remained | Run result remained available |
| Worker loss | Only the identified test Worker was terminated; the old 6,000-row count Run remained readable |
| Old Run closed | The later Run still displayed 2 |
| Detached Editor | The later Run moved into a new native Editor Window after Worker loss and still displayed 2; closing that Window returned it to the owner with its value intact |
| Explicit Retry | Started a ready Worker without refetching delivered Run payloads |
| Consecutive generation | First batch published nation (25 rows); second batch published region (5 rows) under the same disposable parent |
| Open latest generated output | Region opened natively and SQL COUNT returned 5 |
| Quit | The isolated Host and Worker processes exited |

Generated outputs stayed under one disposable temporary parent; no canonical
fixture or user output was overwritten. Browser Mock Overview/Quick Look and
seeded Run presentation were inspected separately with no error/warning entries
in the inspected browser console. No appearance or layout changed in this slice.

The native application-launch tool was slow and one file-open permission-review
attempt timed out; after inspecting the unchanged picker, the permitted retry
succeeded. These tool delays do not establish application latency or a source
failure.

## Limits

Lost acknowledgement replies, expiry and cache eviction are fault-injection or
controlled-clock test evidence, not induced native transport failures. No current
RSS comparison, remote/S3, release/distribution, native CSV or multi-Window
concurrency SLA is claimed. Generation cancellation and Window-close-during-write
were exercised in phase 1 and were not rerun in this payload-ownership slice;
no writer or cancellation implementation changed here.
