# P05 private Run acceptance, 2026-09-25

> **Later result, 2026-09-26:** P09's [native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> exercised the real plugin-owned Run and Result Tool. The waiver and
> unmeasured statement below describe this dated P05 checkpoint.

**Status:** [#479](https://github.com/prisena/prisena/issues/479) is accepted
on ordinary automated tests. The owner waived the focused native WKWebView
Run/Result Tool check on 2026-09-25 because macOS accessibility was
unavailable. That native check was **not measured**. It is not reported as
passed, and P09's final native matrix still covers it.

## What the implementation slices delivered

The P05 slices #480–#487 give each complete Query plugin one immutable
common Run envelope and one opaque decoded result. The envelope holds the Run
identity, SQL, duration, target binding, producer, and the frozen page keys
the plugin offered for that exact result. The Workbench keeps that snapshot
in the Run Tab and the Session's Latest Run. It never casts or copies the
private fields.

The producing plugin renders all of the following through its own
contribution: Run pages, Result Tool rail and rows, Evidence rows, and the
Outline detail. The default Parquet plugin still uses DataFusion's normalized
result as its *own* private model. The non-shipping verifier decodes a
different Summary/Rows model with no Plans or Arrow. The earlier checkpoints
record each step:

- [Run producer](parquet-plugin-p05-run-producer-20260925.md)
- [Tab snapshot](parquet-plugin-p05-tab-snapshot-20260925.md)
- [Private Run routes](parquet-plugin-p05-private-run-routes-20260925.md)
- [Offered pages](parquet-plugin-p05-offered-pages-20260925.md)
- [Private envelope](parquet-plugin-p05-private-envelope-20260925.md)

## Gaps closed by the acceptance change

A review of the P05 criteria against the merged tests found five
behavioural gaps. This change closes all five.

1. **The full Parquet decoder did not check the statement or Revision.** It
   compared only the Worker Job. It now rejects a payload whose restated SQL
   or `targetRevision` disagrees with the accepted Run binding. The verifier
   decoder already enforced this.
2. **The Workbench accepted mixed Runs.** A shared `QueryResult` for a
   complete-plugin producer produced a Run Tab that could not render. The
   pure admission `admitRunPublication` now distinguishes three cases, in
   this order:
   - A Session without a compiled complete plugin for its target kind keeps
     the legacy V1 path. That covers the development formats.
   - A Query-less complete producer offers no Run.
   - A complete Query producer publishes only its own snapshot, and only when
     the snapshot's page list equals the plugin's admitted offer for that
     exact result.

   Admission precedes every reducer mutation, so a refused Run replaces no
   Latest Run. `executeSessionQuery` turns a refused publication into an
   ordinary failed attempt instead of leaving the File Tab running.
3. **A lost Session made its Run Tab inert.** Retained Run content needs no
   live Worker, so a lost Session's Run Tab now remains interactive and may
   move between its own retained pages. File evidence stays inert, and every
   source-reading route still requires Reopen.
4. **Absent optional pages were not explained.** They are now stated
   explicitly. The full Parquet Summary says when a Run offers no Plans or
   Arrow page. The verifier Summary says its Run retains no Plan or Arrow
   evidence.
5. **Several criteria were covered only by tests of the old mixed shape.**
   Those tests now publish real private snapshots through a shared fixture,
   and new tests cross the plugin interface.

## Acceptance evidence

| Criterion | Automated evidence |
| --- | --- |
| Full and deliberately different private results | Full Parquet and verifier decoders, Run pages, Result Tool and Evidence rows (`plugin-run-admission`, `parquet-verifier`, `plugin-capabilities`, `native-inspector-api`, `provider-routing`) |
| Wrong producer | Foreign snapshot, shared-shape result and forged or empty page list publish nothing; a result cannot be re-admitted by another contribution; the verifier refuses a foreign producer |
| Wrong Run | Job mismatch in both decoders; envelope/result disagreement in page, Result Tool and Evidence rendering |
| Wrong Session | Success naming another Session or another Session's Tab is refused |
| Wrong Revision | Both decoders reject a different or missing restated `targetRevision` |
| Late completion | Stale attempt, success after cancellation, success after failure, and old-epoch success after Worker loss are refused (`plugin-run-admission`, `session-epoch-loss`) |
| Old Run readable after a newer Run | Reducer keeps the older Tab's snapshot, pages and route; rendering shows the older Run's own rows and Result Tool (`plugin-run-admission`, `inspector-workbench-shell`) |
| Old Run readable after a default switch | With the new-request default switched to a Query-less plugin, the existing Run Tab still renders its producer's Plans page and Result Tool |
| Old Run readable after Worker loss | Lost-Session Run Tab renders its page and Result Tool without the inert File wrapper, and admits only retained Run-page navigation |
| No fake Run for a Query-less plugin | Admission refuses a Run for a Query-less producer; its scoped capabilities project no Query and no Query contribution |
| Absent pages explained and not navigable | Summary explanations for full Parquet and verifier; undeclared or unoffered pages are refused by admission, navigation and rendering |

Local gates on the change candidate (base `main@f7f411f`):

- **Frontend tests:** `bun test tests` passed 2,039 tests across 178 files with
  0 failures. The baseline was 2,026.
- **Build and gates:** `bun run build` passed typecheck, the plugin import
  gate and the Vite production build.
- **Other gates:** `bun run frontend-selection:check` passed all 18
  selected-bundle profiles. `bun run format-plugins:check` and
  `bun run plugin-imports:test` also passed.

No Rust source changed. No GitHub Actions job is counted, because the
repository's Actions billing block is unchanged.

## Remaining named legacy seams

These are deliberate and belong to later work, not to P05:

- **Development formats** still publish a V1 `QueryResult` on the fixed Run
  pages.
- **Browser Mock correction.** This record originally said Browser Mock
  Parquet Sessions had no producer and so kept the V1 path. That was wrong:
  their seeded and opened Sessions carry the default plugin's routing
  identity. Its illustrative Query therefore failed admission. The follow-up
  change publishes Browser Mock Parquet results as the default plugin's
  private snapshot, and admission now also requires the plugin's own target
  kind. Browser Mock remains presentation evidence only.
- **The shared `query` field.** The development-format data projection keeps
  it; complete plugins project `null`.
- **Outline detail signature.** It still receives the shared Plan-inspector
  selection type. That keeps it a Plans-shaped optional hook rather than a
  fully generic one.
- **Native WKWebView checks** of Run pages, Result Tool, Outline and old-Run
  readability remain unmeasured under the owner's waiver.
