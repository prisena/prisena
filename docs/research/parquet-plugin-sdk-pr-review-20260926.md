# Parquet SDK PR review and final candidate, 2026-09-26

The owner requested creation and merge of [PR #510](https://github.com/prisena/prisena/pull/510).
The fixed review base was `main@a9ff8a6adfb8672712cc40714abff4484066e526`.
Two independent review axes examined the typed SDK, private drivers, ownership,
contract identities and current-state cleanup. The final code candidate below
includes the follow-up fixes in `0780ea61dfaf5e3bb032952a9c4edf9eeb11df83`.

## Standards

One P3 finding identified static Auditor/SDK UI copy outside the typed i18n
catalog. It is resolved: the shared Overview fallback uses the existing
translator; Auditor uses its independent typed catalog and existing number/time
formatters. Import and bundle gates keep the catalog producer-owned and absent
from unselected builds. The readonly re-review reported no unresolved hard
standard violations or actionable baseline smells.

## Spec

Two P2 findings were resolved:

1. Preview conformance previously accepted a correct row count with arbitrary
   placeholders. Both opting-in drivers now verify the demo's 13 column names,
   principal scalar types, window and row widths, and deterministic values/nulls.
   Wrong column, type, row width, value and three-null-row cases fail. Shared
   process/lifetime tests continue using opaque plugin-owned oracles.
2. Public declaration fingerprinting previously retained only the last same-name
   declaration. It now includes every overload/merged declaration and earlier
   dependencies. Local export aliases and re-export bindings are followed;
   unsupported anonymous/default-assignment and namespace-export forms fail
   explicitly. Mutation fixtures exercise these cases, including an observed
   failing-then-passing overload test.

The readonly re-review reported no unresolved spec findings. S06, other-format
migration and remote/distribution remain the previously explicit scope limits.

## Identity and verification

The corrected public declaration identity is `frontend.parquet.v2` with digest
`7adaa1c5e1fcdc7e8b7fc77d9e4048f609c83cd914cc4e3b1d7d8c533ae332e5`.
All four authored manifests and generated bindings were regenerated together.
The added re-export declarations affect the fingerprint; prior `f07939c2…`
receipts remain evidence only for their earlier exact candidates.

The final reviewed source passed:

- 2,066 frontend tests and 823 locked Rust workspace tests; three ordinarily
  ignored cases remain labelled rather than counted as passes.
- Real A+basic, A+verifier and A+auditor package conformance, including actual
  Preview values and independent DuckDB output reads; Preview-without-Query
  package selection also passed.
- All 20 selected frontend profiles, including explicit private-catalog exclusion.
- Three declaration mutation tests, nine import-boundary tests, TypeScript,
  generated consistency, rustfmt and relevant all-target Clippy with warnings denied.

The matching ordinary A+auditor release application was built and verified:
`6393f233e0509d6258417bcae97bc38a1fd3cdc04baee66c696a9ff251fc009b`.
Its twelve archived files were rechecked against receipt hashes, sizes and modes.
The [application receipt](parquet-plugin-sdk-pr-review-20260926/application-receipt.json),
[prepared receipt](parquet-plugin-sdk-pr-review-20260926/prepared-receipt.json) and
[native results](parquet-plugin-sdk-pr-review-20260926/native-result.json) are retained.

Fresh WKWebView smoke on that candidate verified Auditor Open of the 6,000-row
demo, 15 physical leaves/13 top-level fields, the real `0–49 of 6,000` Preview,
COUNT returning `6000`, private Summary/Rows and their Result Tool. Light and
dark presentation and native Left-tile narrowing retained readable results.
Appearance, window size and default `parquet` selection were restored; normal
Quit reaped the task Host and Workers. This is a focused review follow-up, not a
new performance, full visual or four-variant native acceptance matrix.

## Remote CI disposition

The [PR Silo job](https://github.com/prisena/prisena/actions/runs/36230678439/job/108373131763)
executed no steps. GitHub's annotation reports an account billing/spending-limit
restriction preventing job startup. This is **not run**, not a source-test pass
or a demonstrated source failure. No account billing setting or branch rule was
changed, and no remote/release acceptance is inferred from local checks.

[Validation provenance](parquet-plugin-sdk-pr-review-20260926/validation.json)
and the [artifact checksums](parquet-plugin-sdk-pr-review-20260926/sha256-manifest.json)
record the portable publication evidence. Earlier SDK/performance and cleanup
records retain their original candidate and measurement scopes.
