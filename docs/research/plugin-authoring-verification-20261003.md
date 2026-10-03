# Plugin authoring verification, 2026-10-03

Phases 3a and 3b of the [reliability plan](plugin-reliability-plan-20261002.md).
This record distinguishes automated coverage from native acceptance.

## Bounded Document helpers

Based on `f0ef1fc4` (PR #557). Parquet and development CSV now share only UTF-8
truncation and the ordered-prefix JSON row collector. Format-specific cleaning,
tree depth, parent identities, coverage and warnings remain in the adapters.
The row allowance counts encoded rows and one separator per row; it is not the
whole page/response allowance.

Five helper regressions cover Unicode boundaries and tiny bounds, escaped JSON
byte accounting, exact count/byte limits, prefix preservation after a shortfall,
and serialization refusal. `bun run default-worker:check` passed the complete
feature surface, dependency graph, selected-plugin checks/tests and strict
Clippy. `cargo fmt --all -- --check` and `git diff --check` passed. Independent
review found no blocking behavior or tree-structure regression. No declaration,
wire type, dependency, permission or canonical fixture changed.

Native follow-up is complete: the fresh isolated debug app passed Open, Schema
and Preview paging against `728dbb01`. The completed run is recorded below;
earlier phase 2b checks are not substituted for this helper verification.

## Operation conformance

Built on the bounded-helper slice. The fixture table must exactly cover each
compiled callable operation key and class; Control recognition is checked
separately. Valid requests assert semantic content from Open, Schema/structure
projections, Preview, Page detail and Query. Generate writes the real SF 0.001
region table into a temporary destination and reads back five rows including
AFRICA. Requests use actual adapters, gRPC runtime and Host ownership; fetch and
decode happen before acknowledgement. There is no post-claim payload fetch.

The Host test module now also compiles without Query. Query-only cases remain
feature-gated; retained projection failure coverage still runs without Query.
This adds no production handler, registration authority, wire change, recording,
integration-test target or CI workflow. `bun run default-worker:check` passed every supported selection, including
no Query, individual plugins, Generate and test controls; rustfmt and strict
Clippy passed. The full development selection passed 72 tests with the existing
recording test ignored. These are in-process tests, not spawned-process
or WKWebView acceptance; the native helper smoke is recorded separately below.

## Native follow-up attempt before unlock, 2026-10-03

Retried against clean source `728dbb01bc995e686ccc17a276485e6c3bf96f8c`
on macOS 27.0.1 (`26A434`), aarch64. Cargo freshly rebuilt both debug binaries
with the locked graph. The Worker selected
`build-configs/parquet-development.json` (`parquet`, Query, Generate and Query
test controls). The Host retained the isolated identifier
`app.prisena.result-ownership-smoke-20261002` and development URL
`http://127.0.0.1:1436`.

Both binaries were copied into
`/private/tmp/prisena-result-ownership-wan85gd3/Prisena Result Smoke.app`
and ad-hoc signed. SHA-256 after signing:

- Host: `fe1e7ad4f0ce7aeb74e8f442d2d796b59dadf7cf4464635f7d91d793edf7fb14`
- Worker: `91d96faa35283e08b9604a41dde8e8491710b3fd34e70e4318882796fb6ba244`
- Unchanged canonical fixture: `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`

| Case | Result |
| --- | --- |
| Worker description and native Host startup | Passed: `prisena-worker-protocol-v2`, build `6de8e3fe046f5f34`, admitted plugin `[parquet]` |
| Native picker/Open, Schema and Preview paging | Blocked: macOS reported `CGSSessionScreenIsLocked=1`; the final check at 10:12:52 +0800 still reported it locked |
| Test process cleanup | Passed: the verified isolated Host and Vite processes were stopped; no test Worker had been started |

Build and startup logs are retained under
`/private/tmp/prisena-authoring-followup-{host-build,worker-build,vite,native}.log`,
with the Worker description in
`/private/tmp/prisena-authoring-followup-worker-description.json`.
The Worker link emitted the previously recorded large `__eh_frame` warning;
the build completed successfully. This earlier attempt established startup
only; Schema/Preview acceptance remained pending at that checkpoint. The
completed run below closes that gate. No source code, tracked fixture,
credentials or user appearance preferences changed.

## Completed native follow-up, 2026-10-03

After unlocking, the same freshly built and signed Host/Worker pair passed the
focused native follow-up against `728dbb01bc995e686ccc17a276485e6c3bf96f8c`,
with only the verification notes dirty. OS, architecture, selection, bundle
identifier, build identity and binary/fixture hashes are the same as recorded
above. The real picker opened the canonical fixture at 10:27:59 +0800;
the run completed at 10:37:49 +0800. This used the real WKWebView, native Host
and spawned Parquet Worker, with accessibility actions and cropped screenshots.
It did not use Browser Mock recordings.

| Case | Observed result |
| --- | --- |
| Native picker/Open | Passed: 6,000 rows, 12 Row Groups, 15 physical leaf columns; source Revision `rev·55ee1a253d08b978` |
| Schema summary and ordered tree | Passed: 13 top-level fields, 15 leaf columns, 19 nodes, four nested groups and maximum depth three; all 19 field names matched the canonical generator |
| Schema structure | Passed: `payment` and `pickup_location` children and `route_segments → list → element` remained coherent; representative field IDs, column mappings and definition/repetition levels matched |
| Preview first window | Passed: `0–49 of 6,000`; first row `trip_id=10,000,000`, `vendor_id=1`, pickup `2025-01-01T00:00:00Z`, distance `0.4`, fare `5.16` and expected null/nested values |
| Preview next window | Passed: `50–99 of 6,000`; first row `trip_id=10,000,050`, `vendor_id=3`, pickup `2025-01-01T00:50:00Z`, distance `5.4`, fare `15.91`, wallet payment and Brooklyn pickup |
| Preview return and Schema revisit | Passed: Previous restored the first window and its values; Schema still rendered the expected tree and the same Worker remained ready |
| Native quit and cleanup | Passed: native termination request exited the Host with code zero and reaped its Worker; the test Vite and temporary power assertion were stopped |

Every first-row field in both Preview windows was checked against
`crates/prisena-parquet/examples/generate_demo_parquet.rs`, including nulls,
timestamps, decimal values, structs and the list. This is independent fixture
expectation checking, not a comparison with Browser Mock data. The window labels
and first rows were verified; all 50 rows in each window were not enumerated.

The screen locked again at 10:29:21 +0800 after Schema had passed. Preview
observations were collected only after the next unlock, at 10:34–10:36 +0800.
A temporary `caffeinate -d -i -u -t 900` assertion prevented another idle sleep
and was stopped at completion; no persistent power or appearance setting was
changed. The earlier blocked attempt remains historical evidence above.

[Sanitized observations and artifact hashes](plugin-authoring-native-acceptance-20261003.json)
retain the Schema fields, Preview first rows, source/build identities, timestamps
and shutdown results. Cropped screenshots and accessibility captures remain in
`/private/tmp/prisena-authoring-native-*`; the native log is
`/private/tmp/prisena-authoring-followup-unlocked-native.log`. No native runtime
error or UI failure was observed during the completed cases. This focused pass
adds no developer-console instrumentation and does not rerun Query/Generate,
Worker loss, native CSV, the full layout/theme matrix, remote or distribution
acceptance. It closes the outstanding native helper Schema/Preview gate only.

### Publication

The reviewed implementation/test slices landed in order through
[#558](https://github.com/prisena/prisena/pull/558) (`fac03f37`),
[#559](https://github.com/prisena/prisena/pull/559) (`7b9059b2`) and
[#560](https://github.com/prisena/prisena/pull/560) (`4f45a561`). Before adding
these verification notes, `main` at `4f45a561` and the tested `728dbb01` had the
identical tracked file tree `0ba84c0d77c7edb70ac95c70cd0c9e8887c323c1`.
Rebase/retarget and squash merge changed ancestry only. This publication
equivalence preserves the tested source identity above; it is not another
native acceptance run.
