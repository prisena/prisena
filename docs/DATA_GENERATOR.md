# Offline test-data generator

> [!IMPORTANT]
> [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
> removed the Avro, CSV, Paimon, Iceberg and Delta Lake writers along with
> their formats on 2026-09-26; ORC and Hudi Generate and their non-Rust
> C++/JVM helpers had already been retired by
> [ADR-0147](decisions/0147-retire-non-rust-orc-and-hudi-generation.md).
> **The Parquet writer is now the only Generator target**, compiled into the
> default `parquet` plugin. The dated multi-writer verification below this
> notice is historical evidence for the earlier product; it does not
> establish current generation support. Current Parquet output acceptance is
> tracked in [Local Acceptance](LOCAL_ACCEPTANCE.md).

The selected producing Worker owns Generate Jobs, a create-only output grant,
the Parquet writer, staging, validation, cancellation/drain and no-replace
publication. The grant's parent arrives as the directory descriptor the Host
holds, and the Worker and its writer create, check and rename only relative
to descriptors
([ADR-0166](decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)).
Every fallible step precedes the publication claim, including the result
envelope's 60 KiB budget, so an output set too large to report fails with
nothing published ([plugin guide](PLUGINS.md#generation)). The host owns the picker, Window presentation, Finder Reveal
and ordinary fresh Open. Existing Sessions and SQL remain read-only.
[ADR-0146](decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
records the retained Worker lifecycle and
[ADR-0089](decisions/0089-expose-format-native-generation-options.md)
records the retained format-native controls.

The Parquet writer declares an independently selected frontend Generator
contribution in its plugin declaration (`plugins/formats/parquet/plugin.json`,
`generator` field). The generated registration (`bun run format-plugins:write`)
supplies its fields, defaults, labels and cross-field validation. This
composition does not alter Worker output authority, frozen options or
publication behavior.

## Use

Select **Data generator** in the far-left Activity Bar. The Primary Sidebar
shows the generation flow: four steps — Dataset, Tables, Format & settings,
Destination — one open at a time. Each step's header states what the step
currently says (for example `TPC-H · SF 0.01`, `8 of 8 tables`, and
`Parquet · default settings`) and marks a step that needs attention; every
step stays reachable out of order because the defaults are all valid.
Choose one or more TPC-H tables, choose one of SF 0.001, 0.01, 0.1 or 1, then
choose the current local Workspace directory or a separate output folder. The
launch row beneath the steps restates `tables → format → outputs` and holds
the one Generate. The default scale is 0.01 and all tables are initially
selected.

The output name creates one new child folder. Names are 1–80 ASCII letters,
digits, dots, underscores or hyphens, beginning with a letter or digit. A
collision fails without overwriting. A remote or absent Workspace requires the
independent local folder picker; that picker does not change the open Root.

Each owner Window accepts at most one unfinished generation. Different Windows
can generate concurrently under their producing Workers' admission limits. The
accepted attempt opens a **generation Tab** in the active Pane, titled by the
new folder's name (ADR-0092). The Tab is an Account Grid page: its identity
band names the folder and destination, with the page's action bar on the
name's line, and carries the Prepare → Generate → Finalize → Published rail
across its width; the action bar is drawn as every page's actions are, one
row of separate buttons of one width. Its claims band states scale, tables,
format and
finished outputs; a Progress account shows the current table, rows written and
finished-output count while the walk is on; the frozen writer configuration is
always shown. No percentage or ETA is calculated from an estimated population.
Cancel sits in the page's action bar and in the sidebar; cancellation waits for
writers and cleanup. Closing the Tab does not cancel the generation. Closing
the owning Window or normally quitting the application cancels and drains the
task.

Changing Activity keeps the draft and the job; existing Query/Open behavior
remains independent. While a job runs or after it completes, the sidebar
shows a pointer to its Tab (**Show generation**) with the phase, folder, and
finished-output count, plus Cancel or **New batch**. One job is one Tab:
showing a job that already has a Tab activates it.

All selected outputs publish together only after success. The Tab's
**Published outputs** account lists every exact generated target with its
rows, size and path and offers **Open** per target; **Reveal in Finder** is in
the page's action bar. Open uses the existing tracked native Open and creates
a normal independent File Tab. The current Root may refresh discovery;
existing Sessions remain bound to their own Revisions. A failed or canceled
batch stays in its Tab with an Outcome account and the failure in the page
boundary; nothing is published. The Tab holds its own copy of the bounded
snapshot, so a later batch never rewrites an older Tab. The frontend controller
follows the Window's current request and disables older Tabs' actions once a
later batch starts. Separately, the native Published Generation Binding is
replaced only when a newer successful result is validated and attached, before
its receipt; acceptance, failure or cancellation alone does not replace it. A
directory containing TPC-H tables does not become a multi-table Query Context
or a benchmark runner.

## Parquet writer controls

Selecting **Data generator** shows the Parquet configuration below the table
selector — the only format available in the default product.

| Format | Available parameters |
| --- | --- |
| Parquet | Row Group rows; target Page KiB and rows; none/snappy/zstd/gzip; dictionary; none/chunk/page statistics; Offset Index; no/key/all-column Bloom Filter and FPP |

Parquet Page statistics include Column Index and require Offset Index.
Invalid numeric text stays editable and blocks generation. Native admission
also checks ranges, dependent settings and conservative structural bounds:
at most 8,192 projected Row Groups, 16,384 projected pages per column and 1,024
Parquet-backed table files per selected target. Increase sizes or reduce scale
when a layout exceeds that envelope. Page/file byte sizes are targets;
normal Open budgets still apply.

## Default profile

The selected logical tables each produce one Parquet file beneath
`<output>/parquet/`.

| Format | Default profile |
| --- | --- |
| Parquet | SNAPPY, 65,536-row groups, 1,024 KiB/20,000-row page targets, dictionary and Page statistics/Offset Index enabled, Bloom disabled |

The generator preserves `tpchgen` 2.0.2's logical rows. Dates remain calendar
dates and decimals use exact scaled values rather than floating-point
conversion. Selecting only some tables can omit tables referenced by foreign
keys. This is a TPC-H-derived inspection dataset, not a benchmark-conformance
claim.

Logical input is deterministic for the pinned generator/profile and choices.
Table IDs, commit timestamps, physical files and compression bytes need not be
identical across generations. Scale factor is not an encoded disk-size
promise.

## Runtime and build

The default application bundles the full Parquet plugin Worker with the
Parquet writer, compiled into the single `prisena-default-worker` binary
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)). A
build with an empty Generate set has no public Generator entry point. See
[Building Prisena](BUILD.md) for selection and the build identity.

The generation Tab owns one non-durable snapshot; closing the Tab does not
create saved history. Worker Job, result receipt, cancellation/drain, Window
binding and no-replace publication rules apply to the Parquet writer.

## Verification and limits

```sh
cargo test -p prisena-generator --locked
cargo test -p prisena-core --test generator_roundtrip --locked -- --ignored --nocapture
```

Rust integration-test targets, including the generator round-trip test above,
were removed on 2026-09-26 along with the rest of the integration-test lanes;
its coverage now lives in `prisena-generator`'s in-crate unit tests and the
Worker's unit tests. Re-run the Rust writer and Worker unit tests, frontend
Generator checks, and an offline `.app` smoke (generate at least one table,
open and query the published file) before claiming acceptance for a changed
writer. See [Local Acceptance](LOCAL_ACCEPTANCE.md) for the current native
smoke workflow.

There is no saved job history, resumable generation, remote output, arbitrary
schema/seed/scale, new partition schemes, table updates/history scenarios or
mutation of existing opened tables. Force termination may leave a hidden
unpublished staging directory; normal failure/cancellation attempts own
cleanup and report cleanup failure. Existing signing/notarization and
remote-release limitations remain unchanged.
