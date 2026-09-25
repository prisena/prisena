# P06 independent Parquet plugin acceptance, 2026-09-25

> **Later result, 2026-09-26:** P09's [native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> exercised the verifier's File, Query, Result and Generate paths. The waiver
> below describes this dated P06 checkpoint.

**Status:** [#488](https://github.com/prisena/prisena/issues/488) is accepted
on ordinary automated tests and the real staged-package conformance lane. The
owner waived the focused native WKWebView File/Run/Result Tool/Generate check
on 2026-09-25 because macOS accessibility was unavailable. That check was
**not measured**. It is not reported as passed, and P09's final native matrix
still covers it.

The plan names the independent contribution `parquet-conformance`. It is
implemented as the non-shipping `parquet-verifier`. The Open-only
`parquet-basic` contribution is the second, capability-minimal independent
plugin.

## Delivered independence

| Seam | parquet-verifier | parquet-basic |
| --- | --- | --- |
| Frontend module and state | `parquetVerifier.tsx`: own Session/File state, private `verification` File route, navigation, Outline, Breadcrumbs | `parquetBasic.ts`: own minimum-Open model, private `open-proof` File route; rejects a full structural Overview |
| Capabilities and decoders | Own Open decoder (`verifierModel`), private Summary/Rows Query result, generation schema | Own seven-field Open decoder |
| Components | Inline, no default Parquet component | `src/components/parquet-basic/` |
| Native adapter | `parquet_verifier_adapter.rs`: own local-file Session, request/result DTOs, Summary/Rows result and create-only writer with readback | `parquet_basic_adapter.rs`: local Open through the public leaf reader; retains only published identity and Revision |
| Native package | Distinct package and process; compiles only its own adapter module | Distinct package and process; compiles only its own adapter module |

The default plugin's Session model, DTOs, projections and result encodings stay
private to `parquet_adapter.rs`.

`parquet_plugin_support.rs` is plugin-neutral Worker glue shared by the three
adapters:

- the Job-bound capture control for the leaf reader;
- frozen Open-budget validation;
- bounded payload encoding;
- source-failure mapping;
- generation progress;
- catalog builders.

Every plugin still declares two kinds of host-owned identity. The first is the
managed `frontend.parquet.v1` contract. The second is the per-Function request
schemas, because the plugin-agnostic Host builds those requests. The plugin's
own result and editor profiles, adapter identity and Query target binding are
distinct.

The #494 frontend slice removed every temporary alias allowance from the
plugin import gate. It is now a failure for any complete plugin to import
another plugin's frontend module or component. For every bundle that does not
select the default plugin, the selected-bundle audit forbids the default
Parquet frontend.

## Deterministic controls

Only the non-shipping verifier interprets two leading Query directives:

- `/* prisena-verifier:hold */` reports the `verifierHold` phase, then waits
  for cancellation. It ends as `verifierHoldExpired` after 120 seconds.
- `/* prisena-verifier:fail */` fails with `verifierInjectedFailure`.

Neither directive reads the source or publishes a Run. The default plugin
executes the same text as an ordinary SQL comment, and a Worker test asserts
that. No Host dispatch or shipping plugin changed.

## Evidence

**Frontend contract**

- The Bun suite covers the default plugin's 16 Open-plus-optional
  declarations and every declaration the verifier's own contributions can
  make. Declaring either Preview without an implementation is refused.
- It checks the Open-only module's member independence, the verifier's
  private File route admission and refusals, and the P05 private Run tests.

**Worker integration (`parquet_worker`)**

- The target passed 11 tests, with 2 pre-existing tests ignored.
- The new deterministic test holds a verifier Query and observes it running.
  While it is held, the default plugin's separate Worker completes a Query and
  a Generate. The test then cancels the held Job, which is fenced and ends
  `Canceled` with no result.
- An injected failure ends `Failed` with its stable code, and the Session
  still returns the real five-row count.
- The Open-only test confirms the seven-field minimum payload.

**Unit tests**

- The Worker library passed 18 unit tests.
- They cover the Open-only contribution's local-only authority and private
  result profile, the directive parser, and bounded payload encoding.

**Package builds**

Each plugin-selected package configuration checks with no warnings:

- `parquet-basic`;
- `parquet-verifier`, with and without Query/Generate;
- `parquet`, with and without Query/Generate.

**Real package conformance: `bun run plugin-conformance`**

The whole lane took 7 minutes 48 seconds on this Mac. Each prepared tree was
verified before its test-owned Workers started. The same capability-driven
test ran for both second plugins.

| Configuration | Prepared receipt | Result |
| --- | --- | --- |
| `parquet-plugins-development.json` (A + Open-only) | `29bd45da5b7134f4e1b743322a3687860ffd5df50af025ca4bd3c19043e0b45a` | Passed. Query-less B refuses Query. A crash/retry, then B crash/retry and explicit reopen, with process reaping |
| `parquet-verifier-development.json` (A + verifier) | `eec502da9636c7e433780e49c4dfd6a29e477d17f84884db8329472c2c02a01b` | Passed. See the checks below |
| `parquet-preview-no-query-development.json` | `0b93f85a1a1226610fef4e2deec176868edc6e787304ac8238c61272d85394d6` | Preview package keeps reads without Query/Generate; the unselected verifier package is removed |

The A + verifier run covered:

- a held B Query observed running while A completed a full Query;
- a fenced cancel of the held Job, and the injected failure;
- A and B Generate readback;
- B querying A's generated output;
- A crash/retry;
- B crash/retry, after which A's new epoch served and B's lost Session was
  refused.

**Insertion/removal gate: `check-parquet-plugin-insertion.mjs --prepare`**

The probe is now a renamed copy of the independent Open-only contribution,
covering both its frontend and its native adapter. The gate passed in
5 minutes 16 seconds against commit `8a15d44`, in a disposable clone.

- Inserting the probe changed only its own declared sources and the five
  generated composition files: plugin manifest, frontend module and
  capabilities, component directory, native adapter file and build config.
- The generated factory compiles the probe's own adapter file.
- The staged dev package `plugin-parquet-probe` built.
- Removing the probe restored a clean tree, an identical default emitted
  asset inventory and a staged tree without the probe package.

## Correction, 2026-09-25

The P09 migration inventory found two gaps behind the table's "own
Session/File state" claim. Until the follow-up change for
[#500](https://github.com/prisena/prisena/issues/500), that claim held only in
unit tests.

- **Unused state.** The Workbench instantiated a plugin's private Session and
  File-Tab state only for plugins that declared metadata Preview. The
  Open-only and verifier state contributions were therefore never used at
  runtime.
- **Wrong module.** Several provider-less module lookups chose the default
  plugin for their Sessions: the first Query draft, Tool admission, Quick
  Access labels and a selector fallback. In an A+B build, the Query draft
  lookup made the reducer throw when an Open-only or verifier Session was
  published.

The follow-up instantiates every declared state contribution and resolves
those lookups through the Session's producer. Automated tests cover both.

## Limits

- The verifier has no Generate hold directive. Overlap is proven with a held
  B Query while A runs Query and Generate, not with two concurrent Generates.
- The Open-only plugin and the verifier accept local standalone files only.
  Remote and table-member sources are refused with `unsupportedSource`.
- The native WKWebView check is waived and unmeasured, and so are native
  performance samples. The P07 lazy-loading work is separate.
