# Dependency and toolchain upgrade research — 2026-09-30

Research date: 2026-09-30, Asia/Shanghai. This note records published release
targets and compatibility findings. An upstream release or recommendation is
not evidence that Prisena has compiled or passed native acceptance with it.
Implementation verification, if performed, is recorded separately below.

## Baseline and candidates

The baseline is the repository's root `Cargo.toml`, `Cargo.lock`,
`package.json`, and `rust-toolchain.toml` before this upgrade.

| Component | Baseline pin | Verified stable release | Recommended target |
| --- | --- | --- | --- |
| DataFusion | 54.1.0 | 55.1.0, published 2026-09-11 | 55.1.0 |
| Rust Arrow / Parquet | 58.4.0 | 60.0.0, published 2026-09-15 | 59.3.0, the latest published compatible 59 release |
| Bun | `bun@1.4.0` | 1.4.2, released 2026-09-05 | 1.4.2 |
| Rust compiler | 1.94.0 | 1.98.1, released 2026-09-03 | 1.98.1 |

DataFusion's official [download instructions](https://datafusion.apache.org/download)
name 55.1.0; its [published package metadata](https://docs.rs/crate/datafusion/55.1.0)
records the release date and dependency requirements. Parquet's
[published version list](https://docs.rs/crate/parquet/60.0.0) records both
60.0.0 and 59.3.0 (2026-09-01). Bun's [release index](https://bun.sh/blog)
and [1.4.2 notes](https://bun.sh/blog/bun-v1.4.2) identify 1.4.2 as the
latest release. Rust's [official release index](https://blog.rust-lang.org/releases/)
identifies 1.98.1 as the latest stable announcement available on the research date.

## Keep DataFusion and Rust Arrow / Parquet together

The immutable [DataFusion 55.1.0 workspace manifest](https://github.com/apache/datafusion/blob/55.1.0/Cargo.toml)
declares Arrow / Parquet `59.2.0` caret requirements, `object_store 0.13.2`,
`sqlparser 0.62.0`, Rust edition 2024 and `rust-version = "1.94.0"`.
59.3.0 satisfies that Arrow / Parquet requirement. The
[59.3.0 Arrow manifest](https://github.com/apache/arrow-rs/blob/59.3.0/Cargo.toml)
declares Rust 1.85 as its minimum. The existing Rust 1.94.0 compiler already
satisfies the new engine cohort's declared minimum.

The recommendation to upgrade every directly selected Rust Arrow subcrate and
Parquet to 59.3.0 follows from these manifest requirements and Prisena's shared
Arrow types. Independently selecting major 60 would create incompatible types
across the DataFusion boundary. Keep `object_store =0.13.2` for this cohort;
do not independently select its newer incompatible minor.

Arrow / Parquet 60 is a released standalone candidate, but is a later migration:
its [changelog](https://github.com/apache/arrow-rs/blob/60.0.0/CHANGELOG.md)
includes page-index model changes, an ordered `Metadata` type replacing
`HashMap<String, String>`, an `object_store 0.14.1` upgrade and additional API
removals. Its [manifest](https://github.com/apache/arrow-rs/blob/60.0.0/Cargo.toml)
sets Rust 1.88 as minimum. These do not make it compatible with DataFusion
55.1.0's major-59 Arrow requirement.

Release availability must be established from published packages and release
tags. The [mutable DataFusion main manifest](https://github.com/apache/datafusion/blob/main/Cargo.toml)
already selects Arrow 60 and `object_store 0.14.2`, even while its package
version is 55.1.0. That is development state, not the released 55.1.0 manifest.
The public documentation also contains a DataFusion 56 upgrade guide; the
published DataFusion version list still ends at 55.1.0 on this research date.

## Parquet raw Page-header migration

Parquet 59 removed `parquet::format` and the Apache `thrift` dependency.
This is documented by the [59.0.0 changelog](https://github.com/apache/arrow-rs/blob/59.0.0/CHANGELOG.md)
and [removal PR](https://github.com/apache/arrow-rs/pull/9962). The PR also
removed raw page-detail output from `parquet-layout` because it depended on
that API. Prisena's `crates/prisena-parquet/src/inspection.rs` uses the removed
`PageHeader`, `PageType` and `TSerializable` for its bounded scanner.

An import rename is insufficient. In the released
[Parquet 59 reader source](https://github.com/apache/arrow-rs/blob/59.0.0/parquet/src/file/serialized_reader.rs),
raw header reads are private methods using internal protocol types.
[The metadata module](https://github.com/apache/arrow-rs/blob/59.0.0/parquet/src/file/metadata/mod.rs)
declares its `thrift` module `pub(crate)`, and
[the crate root](https://github.com/apache/arrow-rs/blob/59.0.0/parquet/src/lib.rs)
keeps `parquet_thrift` private. Public decoded `Page` APIs alone cannot supply
all the raw header evidence and exact header byte count currently collected.

The recommended published replacement is `polars-parquet-format =0.1.0`,
with default features disabled, confined to the Parquet inspection leaf.
The [published package manifest](https://docs.rs/crate/polars-parquet-format/0.1.0/source/Cargo.toml)
has no mandatory runtime dependencies; async dependencies are optional. This
selects a format and compact-protocol parser, without the Polars query engine.
Its [package metadata](https://docs.rs/crate/polars-parquet-format/0.1.0)
records publication on 2024-10-27, and current
[Polars Parquet 0.55.2 metadata](https://docs.rs/crate/polars-parquet/0.55.2)
still uses this published format parser. Its
[Statistics type](https://docs.rs/polars-parquet-format/latest/polars_parquet_format/struct.Statistics.html)
retains both `is_max_value_exact` and `is_min_value_exact`, allowing the
existing raw statistics parser tests to remain meaningful.

Two alternatives were assessed. `parquet-format-safe 0.2.4`, published
2022-08-17, has a public raw
[PageHeader](https://docs.rs/parquet-format-safe/latest/parquet_format_safe/struct.PageHeader.html)
and bounded allocation protocol, but its
[Statistics type](https://docs.rs/parquet-format-safe/latest/parquet_format_safe/struct.Statistics.html)
lacks the exactness flags. `parquet-format 4.0.0` is the
[sunchao format crate](https://github.com/sunchao/parquet-format-rs), generated
using Thrift 0.13, not an ASF-maintained replacement for Arrow's removed module.
The Polars format parser preserves the required shape more completely.

The published Polars package was inspected locally, including its
`.cargo_vcs_info.json` revision `185ee3b9a16ca35fa76778e49fa4a589e1cb1e24`.
Its [compact protocol source](https://docs.rs/crate/polars-parquet-format/0.1.0/source/src/thrift/protocol/compact.rs)
uses one cumulative allocation budget per protocol: binary lengths debit their
byte length, containers debit `count × size_of::<usize>()`, and struct starts
debit two bytes. It checks that budget before binary allocation. Primitive
reads do not debit it; it is not a literal source-byte limit. A wire-sized budget
accepts known headers, but can reject dense unknown containers. A conservative
compatibility budget is `wire_limit × (size_of::<usize>() + size_of::<i16>()) +
size_of::<i16>()`, using checked arithmetic. An unknown list of empty structs
accounts for ten budget bytes per one-byte element on arm64.

The [published protocol trait](https://docs.rs/crate/polars-parquet-format/0.1.0/source/src/thrift/protocol/mod.rs)
limits recursive unknown-field skipping to 64 levels. Its default skip for
Thrift `String` validates UTF-8, although that type also represents arbitrary
binary. Preserving forward binary extensions requires a small protocol adapter
that skips those fields as bytes. Known binary fields already use `read_bytes`.
Also, `read_bytes` does not itself enforce an exact-length read; retain outer
source bounds and truncated-header regression coverage.

The replacement must retain Prisena's independent source-byte ceiling,
`CountingRead`, bounded refill/read-ahead accounting, cancellation and malformed
input behavior. A parser's allocation budget is a separate bound from delivered
source bytes. Validate CRC, V1/V2 and dictionary attributes, unknown fields,
oversized statistics, truncated input and interruption handling against real
writer output; keep parser-consumed `headerBytes` distinct from actual
metadata-source reads. This recommendation does not expose new statistics as
product evidence or broaden existing evidence contracts.

## Other engine API changes and source conflicts

Versioned [DataFusion 55.1.0 ExecutionPlan documentation](https://docs.rs/datafusion/55.1.0/datafusion/physical_plan/trait.ExecutionPlan.html)
requires `apply_expressions`, and deprecates `partition_statistics` in favor of
`StatisticsContext::compute` and `with_new_children` in favor of
`replace_children`. Any future custom plan implementations must follow these interfaces. The
current tree has no custom `ExecutionPlan` implementation; its new
`PeakMemoryUsage` metric variant requires a byte-unit projection. Terminal
metrics must still come from the physical plan actually executed.

The [55 upgrade guide](https://datafusion.apache.org/library-user-guide/upgrading/55.0.0.html)
describes filter reordering, decimal plan formatting changes, Parquet reader
factory changes and deprecation of upstream `ParquetObjectReader`. These can
affect SQL behavior, plan evidence and source adapters, so compile errors alone
are not sufficient verification.

The same mutable guide currently states that `TableProvider::scan` takes
`Option<&[usize]>`. The immutable
[55.1.0 TableProvider source](https://github.com/apache/datafusion/blob/55.1.0/datafusion/session/src/table.rs)
still takes `Option<&Vec<usize>>`. Treat the released source as authoritative
for that signature; do not copy a later-development migration into 55.1.0.

## Toolchain implications

Bun 1.4.2 is a patch upgrade within the already selected Bun 1.4 series. Its
[release notes](https://bun.sh/blog/bun-v1.4.2) include JavaScriptCore correctness
fixes and a lockfile panic fix, as well as repairs for two 1.4.1 regressions.
Keep the runtime pin and installed executable consistent, and verify the
locked install, frontend build, Bun tests and generated output checks with the
new executable. Resolve `@types/bun` from its own published package version;
runtime and types version numbers need not match.

Rust 1.98.1 is preferable to 1.98.0: the
[official 1.98.1 announcement](https://blog.rust-lang.org/2026/09/03/Rust-1.98.1/)
documents a repair for invalid vtable generation and resulting undefined
behavior in 1.98.0. A compiler pin update need not raise each crate's minimum
Rust version above the engine's 1.94 floor. Treat new Clippy warnings as errors
and validate the locked workspace with the selected compiler.

## Verification and scope

The upgrade changes engine and native inspection behavior, so repository
acceptance requires Rust format, locked workspace tests and Clippy, frontend
build/tests, generated wire and plugin gates, host/worker dependency gates,
a disposable generated-fixture query and the native workflow from
`docs/LOCAL_ACCEPTANCE.md`. Browser Mock verifies presentation only.

Keep the root Cargo patch to the immutable `prisena/rusqlite` revision and
SQLCipher 4.19.0 unchanged. This research does not authorize replacing the
credential-vault adapter or recreating removed product formats. Changes to the
engine dependency policy are recorded by the owning decision and current docs;
old accepted decision bodies remain immutable.

Direct frontend framework/editor upgrades can be assessed separately from this
engine cohort. JavaScript `apache-arrow` has its own release numbering and is
not required to equal Rust Arrow's major version; verify IPC interoperability
against the real bounded response path before changing it.

## Direct frontend dependency inventory

`bun outdated` completed on 2026-09-30 after enabling registry access. This
is an inventory of published candidates, not an implementation acceptance
for the entries retained below. Bun's matching type package was the only
frontend dependency changed in this upgrade.

| Dependency | Locked baseline | Reported latest | Assessment |
| --- | --- | --- | --- |
| `@types/bun` | 1.4.0 | 1.4.2 | Updated with the runtime |
| CodeMirror commands/search/state/view | 6.10.4 / 6.7.1 / 6.7.1 / 6.43.8 | 6.11.1 / 6.7.2 / 6.7.6 / 6.43.13 | Separate editor regression check |
| `@lezer/highlight` | 1.2.3 | 1.2.5 | Separate editor dependency update |
| `@tauri-apps/api` | 2.11.1 | 2.12.0 | Review alongside native Tauri versions |
| React / React DOM | 19.2.8 | 19.3.0 | Separate frontend behavior update |
| React / React DOM types | 19.2.17 / 19.2.3 | 19.3.0 | Update alongside React |
| `@vitejs/plugin-react` | 4.7.0 | 6.1.1 | Review alongside Vite migration |
| Vite | 6.4.3 | 8.3.1 | Major build-tool migration |
| TypeScript | 5.8.3 | 7.0.2 | Major compiler migration |
| `json-schema-to-typescript` | 15.0.4 | 16.0.0 | Check all generated wire types before adoption |

Published frontend metadata is available from the owning packages' registry
entries: [CodeMirror commands](https://www.npmjs.com/package/@codemirror/commands),
[CodeMirror search](https://www.npmjs.com/package/@codemirror/search),
[CodeMirror state](https://www.npmjs.com/package/@codemirror/state),
[CodeMirror view](https://www.npmjs.com/package/@codemirror/view),
[Lezer highlight](https://www.npmjs.com/package/@lezer/highlight),
[Tauri API](https://www.npmjs.com/package/@tauri-apps/api),
[React](https://www.npmjs.com/package/react),
[React DOM](https://www.npmjs.com/package/react-dom),
[React types](https://www.npmjs.com/package/@types/react),
[React DOM types](https://www.npmjs.com/package/@types/react-dom),
[Vite React plugin](https://www.npmjs.com/package/@vitejs/plugin-react),
[Vite](https://www.npmjs.com/package/vite),
[TypeScript](https://www.npmjs.com/package/typescript), and
[JSON schema generator](https://www.npmjs.com/package/json-schema-to-typescript).

The remaining direct dependencies were inventoried from the manifests and
lockfile; this was not an exhaustive security audit or an attempt to update
every transitive Rust package. HTTP/signing, Protobuf/gRPC, SQLCipher and
source-authority pins have separate compatibility contracts.

## Implementation and verification — 2026-09-30

Verified against base commit `9388550f95e592c7457bcc1d4c08f8af25e8e3a5` plus
the dependency-upgrade working diff, on macOS arm64, before publication.
This section records the tested implementation and does not claim acceptance
of a new release bundle.

The root lockfile now resolves one DataFusion 55.1.0 family and one
Arrow/Parquet 59.3.0 family, with `object_store 0.13.2`. Bun 1.4.2 was installed
in the existing local Bun installation; `rust-toolchain.toml` selects the
already installed Rust 1.98.1. The SQLCipher Git revision and tracked canonical
Parquet fixture are unchanged.

The scanner uses `polars-parquet-format =0.1.0` and its private protocol adapter.
New unit coverage checks raw CRC/statistics exactness, non-UTF-8 forward binary
fields, dense forward structures, oversized allocation declarations and unknown
field nesting. Existing long-header, interrupted-read, source ceiling and
read-ahead accounting tests pass. Compression metadata now names the stored
codec (`ZSTD`) rather than a synthesized default level (`ZSTD(ZstdLevel(1))`).
Writer Bloom-filter methods use the 59-series maximum-NDV API.

The new peak-memory metric projects as bytes, with a unit regression test.
Rust 1.98 Clippy also required smaller Document/remote-error layouts: deferred
page descriptors and optional remote-read summaries use indirection. Their
serialized JSON and all generated schemas/TypeScript outputs are unchanged.
A payload test now verifies JSON object contents independent of member order;
its string/array and retired-field rejection checks remain. Other Clippy fixes
use the equivalent byte-string delimiter constant and fixed-size slice chunks.

### Automated results

| Check | Result |
| --- | --- |
| Rust format; whitespace/relative links | Passed |
| `cargo check --workspace --all-targets --locked` | Passed |
| `cargo test --workspace --locked` | 502 passed, zero failed |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed |
| `bun install --frozen-lockfile`; exact Bun version check | Passed with Bun 1.4.2 |
| `bun test tests` | 1,371 passed, zero failed |
| `bun run build` | Passed; no Browser Mock recordings in the bundle |
| `wire:write` / `wire:check` | 68 schemas and both TypeScript outputs current; no generated diff |
| `format-plugins:check`; `marks:check`; plugin import check/tests | Passed; 12 import-boundary tests passed |
| `frontend-selection:check` | All five profiles passed |
| `format-host:check` | Passed on both macOS dependency targets; native Host check passed |
| `default-worker:check` | Every plugin/capability selection check, unit suite and Clippy gate passed |
| Disposable fixture writer plus smoke SQL | Passed: 346,300 bytes, 6,000 rows, 12 Row Groups, 15 leaf columns, aggregate SQL results collected |

Sandboxed first attempts were blocked by macOS Xcode icon services and local
loopback sockets. The same gates passed with normal native/test service
permissions; no Tauri permission was broadened. The engine upgrade exposed
old assertions that assumed sorted JSON members or a default ZSTD level; the
final results above include their contract-preserving repairs.

### Fresh native observations

`bun run dev` used `build-configs/parquet-development.json`. The Host admitted
`target/debug/prisena-default-worker`, build `15c1cc453649130d`, with the
`parquet` plugin. macOS computer-use initially selected an older installed app
with the same display name; its observations are excluded below. For an
unambiguous target, the fresh debug Host and its adjacent Worker were copied
into a disposable `.app` under `/tmp/prisena-upgrade-20260930.NJuk0E/`, with a
distinct smoke-test bundle identifier. Its WebView loaded the local native dev
frontend at `localhost:1420`; the real native picker, Worker jobs, engine
version and writer provenance were observed. This is a native debug smoke,
not Browser Mock or release-bundle acceptance. The temporary app was closed
and the dev session stopped after these cases.

| Case | Observed result |
| --- | --- |
| Open existing canonical fixture | 6,000 rows, 12 Row Groups, 15 leaves, 180 Column Chunks and 888 physical Pages; source Revision retained; codec `ZSTD` |
| Column Chunk / physical Page | Row Group 0, `vendor_id`, Data Page V2 #1 opened; detail was read automatically; RLE_DICTIONARY and the real 20-byte compressed payload sample rendered |
| Page Preview / Arrow IPC | Native Preview showed `0–49 of 128`, then `50–99 of 128` on Next |
| Query / bounded result / plans | `SELECT COUNT(*) AS n FROM data;` returned 6,000 in one captured row; immutable Run; four Plan artifacts; executed Profile explicitly stated `datafusion 55.1.0` |
| Failure / cancellation | Development fail directive reported `queryInjectedFailure`; hold directive entered Running, Cancel returned `Query canceled.`; the prior successful Run remained |
| Generate / reopen / query | SF 0.01 `nation` published a 3,074-byte file with 25 rows; Properties stated `parquet-rs version 59.3.0`; native Query after reopening returned 25 |
| Generation Cancel | SF 1 `lineitem` reached Canceled and explicitly stated no output batch was published |
| Window close during writing | Retry of SF 1 `lineitem` showed 4,161,536 rows in the current output; closing the owner removed its staging directory and left the intended publication absent |

The successful nation path was
`/private/tmp/prisena-upgrade-20260930.NJuk0E/tpch-0.01-20260930-125934/parquet/nation.parquet`.
The canceled/window-close target
`tpch-1-20260930-131437` was absent after drain, and no
`.prisena-generating-*` directory remained. An additional small nation batch
was generated while changing the scale; all generation was confined to the
same disposable parent. The canonical tracked fixture was never overwritten.

Console inspection was limited to captured dev CLI diagnostics and
UI-visible job outcomes; a complete Web Inspector console export was not
performed. The debug linker emits an `__eh_frame` greater-than-16-MiB compact
unwind warning, including on some engine test binaries; compilation, tests
and native cases above passed. Release-mode bundling was not tested here.

No real S3 lane, credential-entry native flow, x86_64 UI execution, signing,
notarization, distribution gate or exhaustive theme/window-size matrix was
claimed. HTTP/signing and credential source policies were retained; the vault's
23 unit tests passed with the unchanged SQLCipher adapter pin. Older compiler
floors were not separately retested.
