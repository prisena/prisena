# Bounded Parquet protocol native regression — 2026-10-22

This records P3b-1 of [the table migration](../TABLE_FORMAT_PLUGIN_PLAN.md),
[PR #699](https://github.com/prisena/prisena/pull/699). It shares the existing
Page-header protocol and adds a separate footer preflight. No checkpoint
materializer, new row route or table Preview/Query is enabled. P3b-2/P3b-3,
Delta rows and the Iceberg stages remain required.

## Source and paired application

The native observations bind to implementation
`9b7bbb8505f5c97e187795f01f18fadb2381f73b`, from a clean primary checkout.
`PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run app:build
--debug --bundles app` built the debug Host and optimized Worker. Startup
admitted `[parquet]`, build `31e1ee56e4920128`; this repeated build identifier
is not a unique source-commit hash.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `Contents/MacOS/prisena` | 101425496 | `33c4ab626e4888ba51072ba9683397a1deb03b4a49a577cdc999be3dd9cce2ec` |
| `Contents/MacOS/prisena-default-worker` | 158779984 | `b8aff668fadec2aecab73320d01e9b224ad51d5c9e78da07f07190115bd12b1a` |

The verified Host PID was 48116; Worker PID 48320 had parent 48116 and epoch 1.
No prior Prisena instance was present in the application inventory before
launch. Executable/source/fixture inventory is
`/tmp/prisena-p3b1-native-inventory.json`; raw observations use the
`/tmp/prisena-p3b1-native-*` prefix.

## Disposable input and actual observations

The native file chooser selected a temporary copy of
`test-data/prisena-demo.parquet` under the system temporary directory
`prisena-p3b1-native-fqvc1or1/source.parquet`. Its 346300 bytes hash to
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The tracked fixture was never modified.

- Native Open published 6000 rows, 12 Row Groups, 15 primitive leaves,
  180 Column Chunks and 888 retained physical Pages. Preview showed native
  rows 0–49 of 6000, including null, Struct and List values.
- Row Group 0 showed 500 rows and 74 Pages, including 14 dictionary Pages.
  Its `vendor_id` Page 1 was Data Page V2: 128 values/rows, zero nulls,
  a 24-byte header and a 20-byte ZSTD payload decoding to 34 bytes.
- Its Bytes page selected the complete header at file offsets
  `0x0027–0x003E`. The Selected bytes Tool retained 11 fields. Selecting
  `type` chose exactly page offsets `0x0000–0x0001`, file offsets
  `0x0027–0x0028`, bytes `15 06`, value `DATA_PAGE_V2 (3)`.
  An independent read of the disposable file confirmed all 24 header bytes
  and the 20 stored payload bytes. The extracted protocol and private recorder
  still agree on the observed native field positions.
- Decompressed Bytes showed the 34-byte RLE_DICTIONARY stream, beginning
  `02 21 24 49 92`. Physical entries retained 100 of the declared 128 with
  an explicit Entry limit reached account; the visible values repeated
  1, 2, 3. This is the existing Parquet inspection route, not the new
  footer preflight or a checkpoint decoder.
- `SELECT COUNT(*) AS n FROM data` succeeded with `n=6000`, four plan phases
  and 255 real metric observations on six operators. Results, executed Plan
  and Profile were observed. The displayed 30 ms is one sample, not a benchmark.
- Appending one zero byte externally to only that disposable source changed
  its size to 346301. A fresh identical Query failed
  `sourceChanged (revision)`. Restoring the original bytes preserved their
  hash but changed the real file witness. Open Latest alone acquired a new
  Session/Revision: `rev·9f7bfa142215b316` became
  `rev·c6ff1cec0a0c86a2`. Its Query again returned 6000, four phases and
  255 observations (17 ms sample).
- Closing both File Tabs left the same live Worker holding two source FDs
  on behalf of retained Runs. Closing all three Runs left the same live Host
  and Worker with zero fixture FDs, verified by successful `ps`/`lsof`
  snapshots. Native Quit removed both PIDs; the launched Host exited 0.

One AX click on a visible overview Page cell reported offscreen; the screenshot
located the same cell and a coordinate click opened the stated Page. That input
failure is not a parser refusal. System appearance stayed selected. No UI
implementation changes were made; this scoped run does not repeat the full
appearance/minimum-window, Generate, cancellation or Worker-loss matrix.
No Browser Mock observation supplies native evidence here.

## Automated verification

At `04ed32d6`, locked workspace tests passed 1229 with 24 ignored (including
doctests), workspace rustfmt and strict all-target Clippy passed, and wire
verification confirmed 98 schemas and two generated outputs. The helper has
28 unit/adversarial tests in this graph. An earlier full-graph compile exposed
two ambiguous test `sum()` result types after dependency unification; explicit
`u64`/`usize` result types fixed them before this successful run.

The existing Parquet caller separately passed 98 unit tests with one ignored
and strict all-target Clippy. Original private field-recorder tests are
unchanged. Independent allocation probes cover valid and huge-declaration
refusal paths with zero scanner heap calls; this applies only to that
synchronous scanner, not callbacks, upstream construction, process memory or RSS.

Frontend checks at `9d7e05eb` passed 2390 Bun tests, build, 13 selected bundles,
plugin/mark generation, import tests and the engine-free Host/schema graph.
The later implementation changes only footer protocol checks and Rust tests;
the subsequent native build also passed frontend build at `9b7bbb85`.
The native build emitted the usual bundle-size notice; workspace test linking
reported the macOS large unwind-table warning. Strict Clippy passed.

The first complete Worker-selection attempt failed an Avro Query fixture
assertion equating dictionary keys with Avro enum ordinals. An isolated process
reproduced it: ID 1023 had key 1 in `[C,A,B]`, correctly decoding to `A`.
A deterministic full 15-column fixture after real Query/IPC made the original
assertion fail with valid remapped keys. The test-only `04ed32d6` instead checks
nonnull rows, valid keys, nonnull dictionary entries and their actual symbols.
Valid permutation and wrong/null-symbol regressions pass; all seven focused
Avro Host tests, 100 independent cross-batch Query processes and selected strict
Clippy pass. These three new tests run in Avro Worker modes, not the default
workspace Worker. No production decoder, fixture generator or source policy
changed. The native production tree is identical to `9b7bbb85`.
The full Worker-selection rerun at `04ed32d6` passes all 22 test modes and
strict all-target Clippy modes, including SDK/native-plugin/Generator checks
and dependency closures. The local runner exited 0. Ignored spawned/confined
mechanism tests were not rerun: this slice changes no Host/runtime/protocol
or source authority. The actual native Parquet checks above are fresh.

## Independent review and remaining authority

Standards review found zero documented breaches and zero actionable baseline
smells. Spec review initially found collection Boolean zero acceptance;
`e656cea3` fixed it and additionally checked empty List/Set element types
and extended lengths. Independent incremental review found no remaining
actionable issue; the later test-only type annotation, Avro semantic assertion
and native evidence were also independently reviewed. Final publication changes
only the acceptance record and migration ledger.

The pure footer walk is still not metadata/schema/codec/row admission. Its
known-reader wire map and limits are documented in the
[crate guide](../../crates/prisena-parquet-admission/README.md) and
[source audit](parquet-footer-schema-20261022.md). Unknown-field interpretation,
schema expansion, Pages, levels, dictionaries, Arrow construction and complete
checkpoint recipes stay later gates.
