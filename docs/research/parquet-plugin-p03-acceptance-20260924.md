# P03 Parquet frontend scope acceptance, 2026-09-24

**Status:** The Parquet-first scoped runtime and lifetime gate in
[#444](https://github.com/prisena/prisena/issues/444) is locally accepted.
Implementation slices were merged as PRs #445–#452 and #454; the focused
detached-Editor acceptance is PR #453. The final source content was merged as
`main@88af7760efe44db22a1474f0d7c9c0949cfb0dc9`. Its default native
development candidate has application receipt
`d4fd96bedc1fedd7360f8f759e9cc5dcb5ede79dd7a73d2740fbc4eea4002922`.
This accepts P03's operating seam, not the final plugin extension interface
or a release performance target.

## What the plugin can do through the new seam

The owner Workbench mints producer/epoch-bound frontend Session and Tab leases.
Accepted owner transitions revoke invalid scopes; React StrictMode cleanup
aborts old work and a new setup can mint fresh work. A Tab move preserves its
Session, closing one File Tab leaves a peer Run Tab, and Worker loss drops late
Preview, metadata and Page Detail publication. Frontend lease revocation does
not claim native Job cancellation or drain; native Host admission and complete
publication remain authoritative.

The complete Parquet structural contribution receives a frozen scoped port
without a global Workspace getter, global dispatcher or raw format-operation
transport. The Host returns only its live producer-matched Session evidence
and matching File Tab, admits a fixed Parquet structural/Detail action set,
and starts Row Group, Column Chunk, Page and Page Detail native reads only for
the producing Session; Detail additionally checks the File Tab. Data Preview
uses a single-use bound native read. Another Session, Tab, producer or epoch
cannot use these ports to read or update its peer. A File and immutable Run
sharing one Session keep separate routes and Tab-local interaction state.

The frontend import gate now has no direct Workspace-state or raw native API
allowance for the complete Parquet module or its structure adapter. Its
remaining public `types.ts` Workspace type allowance exists for the seven
development formats' legacy `FormatSessionIORuntime`; the final private
File/Session model and removal of those public legacy edges are tracked by
[P04 #455](https://github.com/prisena/prisena/issues/455). The current
transition adapter still carries Session IDs in some method signatures, but
the Host rejects any ID outside the bound Session before a read or update.
P05 owns the plugin-private Run result/page model. Table-owned Parquet
children retain their table producer and existing adapter; no application-wide
permit, dynamic installation, automatic replay or new Tool placement was
introduced.

## Acceptance evidence

| Gate | Result |
| --- | --- |
| Frontend lifecycle and scope | 1,996 frontend tests, zero failures, 12,930 assertions across 178 files. Added cases cover two Tabs on one Session, two Sessions on one producer, owner cleanup/StrictMode, stale Worker epoch, producer drift, wrong Session/Tab reads and updates, late Preview/Row Group/Page Detail results, and fast Row Groups navigation. Existing Editor and Workspace reducer tests cover placement, focus, close and explicit retry. |
| Source and native contracts | Typecheck, production frontend build, plugin import tests/check, source-manifest check, native `prisena:build` and staged `prisena:verify` passed. Locked Rust contract/Host tests passed 81 tests with one existing ignored test; rustfmt and the engine-free Host graph check passed on both macOS targets. |
| Real default WKWebView | On the final type-boundary candidate, native picker Open and Worker readiness passed; the 96,000-row × 128-column fixture showed Row Groups 0–49/96. The preceding runtime-equivalent #452 candidate (receipt `81f94e7c71a59ffc8878a005b505a5bf3aed5da1ed53c2d0d012b2752b87bd8e`) passed detached Editor File/Tool/Run: Preview 0–49/96,000, `COUNT(*) = 96000`, File move back with old Run retained, and child close returning Run to the owner. Both exited normally. [Detailed native record](parquet-plugin-p03-editor-acceptance-20260924.md). |
| Baseline and limits | The same fixture and definitions as [P02](parquet-plugin-p02-acceptance-20260924.md) were used; AX click-to-state time is not interpreted as pure render time. No P03 speedup or release-tail claim follows. The dated [#410 native report](parquet-plugin-native-acceptance-20260923.md) retains Generate readback evidence; current P03 changes did not alter Generator execution. |

GitHub Actions could not start because of the repository billing/spending
limit; they are not counted as passing CI. The optional full development
`default-worker:check` was attempted but stopped when its first-time
DataFusion/Arrow compilation filled the Mac's disk (`No space left on
device`). The generated Cargo cache in this temporary worktree was removed,
restoring working space; source and the accepted native application package
were preserved. That check is **unverified**, not a code failure or a passing
gate. The selected default Parquet Worker was built and verified by the
application build plan. P04/P09 should rerun the full development graph with
adequate free disk space.

Quantitative release performance, a genuinely different second Parquet
implementation, full private File/Run state and routes, two simultaneous owner
Workspaces, and distribution/signing acceptance remain under P04–P09 of the
[plan](../PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md).
