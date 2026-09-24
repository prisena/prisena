# P04 second-process local Open and native acceptance

The original macOS candidate was launched while another Prisena process held
the application settings lock. Connections correctly showed
`secondProcessLock`, but a local Open failed before the native picker with
`Connection registry is unavailable`. A focused native test reproduced both
prerequisites: default Parquet plugin selection and the frozen Job policy
required `ConnectionAuthority::Ready`. After those were repaired, real Open
reached the picker but the WebView blanked when Quick Access evaluated its
File routes against the mutable global default, which was unresolved in the
second process. The temporary `[DEBUG-p04-second]` React diagnostic identified
`FormatFrontendError: No frontend module for parquetFile` in that navigation
walk; the diagnostic was removed before the final build.

The second process now reads one supported committed primary settings mirror
through no-follow, size-bounded, read-only descriptors for **local execution
preferences only**. It rereads that mirror for a new operation and freezes its
exact document revision, chosen plugin, Query configuration and Job policy.
Connection/mount operations, settings mutation, credentials and recovery still
require the lifetime-lock owner. The reader never chmods or restores a mirror,
and rejects a missing-primary/backup-only, unsupported, damaged or symlinked
primary instead of guessing a plugin. Session bindings expose the frozen
producer even when an Open-only plugin has no data overview; Quick Access,
File, Outline and Breadcrumb projections use that producer rather than the
new-request default.

## Real native candidate

The default macOS arm64 development application built and passed
`prisena:verify` with receipt
`5e89e649cd1804a397c227b1932b095e6670b97ef906c48590473096797b424f`.
Another instance still held the settings lock throughout the following
checks. Native picker Open of `test-data/prisena-demo.parquet` delivered a
File Tab with 6,000 rows and 12 Row Groups. Schema and a 0–49/6,000 Preview
loaded. `SELECT COUNT(*) AS n FROM data` delivered one immutable Run with
`6000`. Moving that File Tab to a new Editor Window preserved its Session,
Evidence and Outline; a fresh detached Preview request delivered 50–99/6,000.

The same candidate opened the fixed 96,000-row × 128-column, 41,606,740-byte
wide fixture from the [P02 baseline](parquet-plugin-p02-native-baseline-20260924.md)
(SHA-256 `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`).
Schema, first 0–49/96,000 Preview, aggregate Query and detached Editor all
remained usable. The aggregate returned `COUNT(*) = 96000` and
`SUM(c000) = 142846512000`; after detaching the File Tab, a new Preview page
delivered 50–99/96,000 through the owner Window.
The one visible Preview evidence warning was the expected bounded-column
notice: the page includes the first 64 of 128 Parquet leaf columns.

## Same-fixture timing comparison

Both columns below use the Computer Use click-to-first-usable-AX endpoint,
which includes automation delivery and AX traversal. The current candidate
had tracing off and ran as a second application process; the P02 comparison
is the untraced run on the same machine and fixture. Every warm Open created
a new Session and closed that new File Tab after measuring. Every aggregate
Query created one Run and closed it before the next sample. Median and
nearest-rank p95 are milliseconds; at n=20, p95 is the second-largest value.
[The sanitized observations](parquet-plugin-p04-20260925/ui-samples.csv)
retain every click-to-AX sample without source paths or SQL text.

| Scenario | P02 untraced | This candidate | Scope |
| --- | ---: | ---: | --- |
| Cold picker Open | 4,097 (n=1) | 4,424 (n=1) | usable File |
| Warm Open Latest | median 3,313 / p95 3,347 (n=20) | median 3,335.5 / p95 3,368 (n=20) | usable File |
| Warm `COUNT(*)`, `SUM(c000)` Run | median 1,400 / p95 1,452 (n=20) | median 1,406 / p95 1,417 (n=20) | completed Run and correct row |

The first 50-row Preview took 2,134 ms (n=1). P02's one 2,315 ms Preview
sample had tracing enabled, so those two values do not measure an isolated
change. The Open and Query samples show no clear large regression at this
endpoint; their small differences cannot be attributed to rendering, plugin
state migration or diagnostics. This is not a release latency budget or an
associated WebContent/resource-peak measurement.

## Automated gates and limits

The full frontend suite passed 2,019 tests with no failures; all 15 selected
frontend profiles, production frontend build, plugin import/asset checks,
rustfmt, 44 core settings contract tests, 38 Tauri tests and warnings-denied
Clippy for the changed Rust packages passed. The pre-fix native regression
test failed in 7 seconds on the exact registry error and passed after the
read-only settings seam was added. The Quick Access navigation test likewise
failed on `No frontend module for parquetFile` before scoping and passed
afterward. The previous P04 package PR exercised the full default Worker
feature/test/Clippy matrix; this change does not modify Worker source.

This checkpoint does not verify signed distribution, release resource peaks
or dynamic plugin installation. Those remain separate gates and scope.
