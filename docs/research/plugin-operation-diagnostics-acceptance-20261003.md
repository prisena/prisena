# Operation diagnostics verification, 2026-10-03

Phase 2b of the [reliability plan](plugin-reliability-plan-20261002.md), based on
`d3b7201e` (PR #556) plus the diagnostics changes. The cross-process contract is
[ADR-0164](../decisions/0164-preserve-bounded-operation-diagnostics.md).

## Automated evidence

- Frontend suite: 1,418 passed; frontend build, import boundaries and the
  no-recordings check passed. Generated wire/plugin consistency, semantic marks,
  all selected frontend profiles, Host dependency graph and the complete Worker
  feature/selection matrix passed.
- Locked Rust workspace: 526 passed, 0 failed; rustfmt and strict workspace
  Clippy passed after the
  existing launch-retry test's asynchronous notification assertion was made
  deterministic. The initial failure checked notification count immediately
  after reading the updated state, before the listener necessarily ran; it was
  not a diagnostics failure and was not waived.
- Contract tests cover UTF-8 truncation, forbidden controls, diagnostic/omission
  coherence, malformed status details and whole-response encoded limits. Host
  tests reject invalid diagnostics in named and unnamed replies, fence the
  actual connection for malformed projection envelopes on initial and streaming
  error paths, and preserve transport/domain distinctions.
- Query tests expose only typed SQL parser/schema leaves, excluding arbitrary
  Plan, Execution, Internal, IO, External, Context text and backtraces. The real
  Parquet adapter over in-process gRPC produces a missing-column diagnostic;
  invalid projection fields preserve their domain identity and a following valid
  projection still succeeds.
- Client tests validate generated failure structures, UTF-8 byte limits,
  truncation/omission markers and refusal of malformed structured errors.

The first sandboxed frontend run could not use macOS actool services. The full
suite was rerun with native build access and passed. Targets were independent
for each checkout; no shared-worktree Cargo artifacts were used.

## Native and browser smoke

The debug Host and a freshly rebuilt `parquet-development.json` Worker were
copied into the existing isolated, ad-hoc-signed `Prisena Result Smoke.app`.
The identifier was `app.prisena.result-ownership-smoke-20261002`, using frontend
localhost port 1436. Both binaries include the changed protocol/build identity.
The canonical fixture remained unchanged (SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`).

| Case | Observed result |
| --- | --- |
| Native picker and Open | Real 6,000-row Parquet Document; one ready Worker |
| `SELECT missing_column FROM data` | `queryPlanningFailed (sql)` plus the missing field and actual valid fields |
| Invalid `SELECT ()` | Parser error, expected expression and line/column in the engine's message |
| Query after both failures | `SELECT COUNT(*) AS n FROM data` completed with 6,000; the same Worker remained ready |
| Retained Schema projection | Schema table including `vendor_id` rendered normally |
| Preview and paging | Native windows 0–49 and 50–99 of 6,000 |
| Quit | Isolated Host and Worker exited; no remaining test process |

CodeMirror inserted the matching closing parenthesis while typing `SELECT (`;
the native parser case therefore executed `SELECT ()`. The in-crate parser
test separately uses the literal incomplete `SELECT (`. Error text was visually
checked in the existing light/system presentation. Browser Mock was refreshed
separately; its Document rendered and the inspected console had no errors or
warnings. No layout, theme or window-size behavior changed.

## Limits

There is no new structured SQL span. Parser line/column text remains engine
evidence. Projection-domain refusal and malformed protocol paths are exercised
through real in-process lanes, not injected through the UI. Truncation and batch
omission are unit-tested, not forced in the native smoke.

The 64 KiB PollJobs check removes only optional diagnostic detail. If existing
base snapshots alone exceed that limit, the reply is refused with
ResourceExhausted; this change does not implement snapshot splitting or an
adaptive retry. Host batches of eight reduce diagnostic pressure but are not a
proof that every successful snapshot batch fits. No new RSS, remote, release or
distribution acceptance is claimed.
