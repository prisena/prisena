# Plugin SDK S01a: strict conformance drivers, 2026-09-26

**Status:** S01a is implemented and verified in the working tree on
`main@a9ff8a6adfb8672712cc40714abff4484066e526`. This is the first test-only
slice of [S01](../PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md), after the
[S00 baseline](parquet-plugin-sdk-s00-20260926.md). S01b's independent
full-capability verification plugin remains pending; S01 is not complete.

## Behavior

The common real-package test now registers a driver from each plugin's own
`plugins/formats/<id>/tests/conformance.rs`. Drivers supply the source manifest,
fixture, private requests/result oracles and optional deterministic Query
controls. Provider IDs come from those manifests and resolve against the
supervisor's trusted inventory; the harness no longer constructs them by
concatenating strings.

Before startup, every admitted optional capability must have both a declaration
and an oracle. Unknown plugins and missing oracles fail. The shared lifecycle
test no longer recognizes private result schemas itself or logs an unknown
schema as if it were checked. Query and Generate private results are validated
before receipt acceptance, including a Query that completes during cancellation.
The existing cross-owner/Session checks, concurrent running acknowledgement,
both directions of Worker failure/retry, and final process reaping remain.

Schema and Data Preview expectations now follow admitted capabilities. The
full plugin exercises successful Schema and a three-row Preview; basic and
verifier exercise absent-capability rejection. Metadata verifies a known fixture
field and the Preview verifies its bound and total. A metadata-capable B will
use the same assertions; its independent package evidence is still S01b.

Open validation now receives the actual scenario's expected row count. This
removes the old full-plugin oracle's assumption that every opened file has
6,000 rows, which would reject a full-plugin Open of the generated five-row
REGION fixture. Generation still uses an owned temporary directory and verifies
the published row count, nonempty file, re-Open and Query readback when offered.
The broader independent full-capability output oracle remains part of S01b.

No production implementation, source manifest, frontend contract, default
selection or native authority behavior changed in S01a. The new Rust driver
files compile only through the integration test module. This is not a new
WKWebView, performance, distribution or other-format acceptance.

## Verification

`bun run plugin-conformance` completed successfully on the final code:

| Gate | Result |
| --- | --- |
| Focused frontend tests | 36 passed, 353 assertions |
| New driver/negative-oracle tests | 4 passed: admitted capability coverage, wrong/empty Schema, foreign/wrong Query result, generated-REGION Open count |
| Real Parquet Worker integration | 13 passed; 3 existing opt-in scenarios ignored |
| A + Open-only B prepared packages | Passed: real process, ownership, absence, failure/retry and cleanup |
| A + verifier B prepared packages | Passed: real Query/Generate values, deterministic overlap/cancel/failure, readback and cleanup |
| Preview without Query/Generate package | Prepared/verified and capability-exclusion check passed |
| Targeted Clippy, warnings denied | Passed: `cargo clippy --locked -p prisena-format-plugin-host --test plugin_packages -- -D warnings` |
| Formatting, generated declarations, complete-plugin imports, diff whitespace | Passed |

The real ignored package test was explicitly run for both B packages; it is
not counted from an ordinary Cargo run that skips it. The three unrun Worker
scenarios are compute-heavy cancellation, the wide-file Query and near-capacity
measurement. They are not new acceptance claims for this test-only change.

The initial sandbox run could not execute `ps` (`Operation not permitted`).
The successful native runs used local test permission and only enumerated or
terminated verified test-owned child Workers. The final complete log is local
at `/private/tmp/prisena-sdk-s01a-conformance.log`.

| Development configuration | Final prepared receipt, also verified |
| --- | --- |
| `parquet-plugins-development.json` | `2cc74187aac1147918f7d91b800f52191fe16aa65b3ff87fa20de8a3e9c96a77` |
| `parquet-verifier-development.json` | `041452836686f7feb9b8c2f6e1d9d8d865d22bf9d0f76f70214c3a36d129328b` |
| `parquet-preview-no-query-development.json` | `7f52950abd371e47207640f835775ce758b2e63b8c48e3e7b95c6e552eb4beef` |

The corresponding source-manifest digests are `758f9cea…`, `6f065f3e…` and
`35704b72…`; complete values remain in each archived receipt under
`.scratch/format-build/receipts/`. The runner leaves the Preview-only prepared
selection active, as before; each later build must use its explicit config.

Because this checkpoint is uncommitted, these SHA-256 values identify the
exact test implementation independently of subsequent documentation edits:

| File | SHA-256 |
| --- | --- |
| `crates/prisena-format-plugin-host/tests/plugin_packages.rs` | `52d336974274870707d339e37acf07b479b56c53755e375321732655a225f9b9` |
| `crates/prisena-format-plugin-host/tests/conformance/mod.rs` | `46e725778ae5634899f5c2ff7a5019c8fa04e719642bc7f9a776be3f5a0eb290` |
| `scripts/ci/run-parquet-plugin-conformance.sh` | `e366ec101ec4de56d89fcfe6ed3b13f2cc835f45e1affcf89c272f12b3284817` |
| `plugins/formats/parquet/tests/conformance.rs` | `501e406c078405009279d4481826e1801006d59cbbd5f30c203d4ea4ef899a0b` |
| `plugins/formats/parquet-basic/tests/conformance.rs` | `0c9abbfd51cfabe5daf45b42ee57592e5ab16d6c5334613a0d090e308eafda81` |
| `plugins/formats/parquet-verifier/tests/conformance.rs` | `57067cdc9cfecd1a913acb4deba941b0fe7322066e317244fb85bc49b97ba578` |
