# Authoring a Format Plugin

The build selection controls which Format Plugins the app and Worker
compile. On `main`, the Workbench opens native local filesystem targets.
The Parquet selection is the product build. CSV is a small development example
with a native adapter and a generic Inspection Document.
[Build selection](BUILD.md#selection)

Each plugin has one declaration in `plugins/formats/<id>/plugin.json` and one
native crate in `plugins/formats/<id>/native/`. The generated registration lets
the selected adapters compile into one Worker executable. The Host describes
that executable at startup and starts one process per plugin on first use.
Owning Windows share the process. The adapter's Inspection Document gives
the Workbench its pages, retained projections, links and live read requests.
An optional frontend module provides renderers for the plugin's own custom
blocks and SQL defaults. [Composition and ownership](ARCHITECTURE.md#composition-and-ownership)

[PLUGINS.md](PLUGINS.md) owns the declaration, adapter, source and lifetime
contracts. [Local Acceptance](LOCAL_ACCEPTANCE.md) owns the native App
verification workflow.

## Start with a scaffold

Prepare the macOS toolchain and locked frontend dependencies. Run these
commands from the repository root.
[Development environment](../CONTRIBUTING.md#development-environment)

```sh
bun run plugin:new demo --shape file --extension .demo
bun run plugin -- --plugins demo open test-data/demo-scaffold.demo --plugin demo --json
bun run default-worker:check --plugin demo
```

The first command writes the declaration, native adapter, Open messages,
Host Driver, sample and plugin README. It regenerates registration and
resolves the local crate in `Cargo.lock`. The CLI report shows the Worker
Epoch, Session and Overview from the file's observed path, byte size,
Revision and modification time.

Use `--shape directory` to recognize a directory by its `format.marker`
file. The Overview lists the directory path and the observed facts of
that marker. File recognition uses `--extension`. Add `--query` to expose
one row of real source metadata in read-only SQL. The column is `bytes`
for a file or `marker_bytes` for a directory. The scaffold prints the
corresponding CLI command and verification commands.

The first Worker gate audits the new plugin and generated changes, then
runs four standalone selections and one with Parquet. The Extension Probe
exercises that sequence in a disposable worktree.
[Extension Probe](BUILD.md#extension-probe)

The plugin README names the parser, declaration and test entry points.
Continue with CSV when adding bounded reads, inferred schema or a
format-specific SQL provider.

## Function classes

| Class | Implement it when | Outcome |
| --- | --- | --- |
| `open` | An authorized target needs an initial bounded capture | The Worker publishes an Inspection Document and a Session under the Job's frozen policy. |
| `retainedProjection` | A page, list or custom block can be built from captured evidence | The adapter reads the owner's retained Session. This operation has zero source I/O. |
| `liveRead` | Preview, detail or Bytes need part of the held source | A bounded Job reads from the Session's authorized source and verifies its Revision. |
| `engineExecution` | The Session exposes a read-only SQL table or catalog | The adapter binds the source and schema. The shared Query runtime executes and publishes the Run. |
| `generation` | The format can create an admitted test-data artifact | A Job writes through the selected format's writer inside the Host's output scope. |

Recognition is a `control` Function. The Host uses the declaration's local
recognition rules to identify candidates for Open. Recognition creates no
Session. [Declaration](PLUGINS.md#the-declaration)

## Check bounded work

Use the SDK scope's checkpoint between bounded units such as decoding a
batch or constructing a retained page. The existing checkpoint checks
cancellation and liveness, honors the operation's deadline where one
applies, and checks the Rust request threshold when its Worker has a memory
ceiling. Propagate the returned failure through the normal cleanup path.
Each operation samples the Worker-wide count at its own checkpoint.
Growth between checkpoints is handled by the epoch's hard limit.
[Worker memory ceiling](PLUGINS.md#development-worker-memory-ceiling)

## Follow a CSV Open

Prepare the macOS toolchain and locked dependencies, then run these
commands from the repository root.
[Development environment](../CONTRIBUTING.md#development-environment)

```sh
bun run plugin -- --config build-configs/csv-development.json \
  open test-data/csv-standard-v1.csv --plugin csv \
  --page csv.schema '{}' --rows csv.preview '{}' 0 2 \
  --sql 'SELECT COUNT(*) AS n FROM data' --json
```

The command builds the selected Worker and the native CLI. It uses the
Host's description, startup Hello, confinement and local source admission.
Its report shows a Worker epoch, a Session and four operations. Open
returns the Document, `csv.schema` projects the inferred columns from the
Session, and `csv.preview` reads two rows from the held descriptor. SQL
returns the count `2`.

Use `--plugins parquet,csv` in place of `--config build-configs/csv-development.json`
to derive the same development selection from the plugin declarations.
CSV's Open label and extension hint live beside its declaration.
[CSV message catalog](../plugins/formats/csv/i18n/en.ts)

Inspect `steps[].wallMicros` for each step's CLI elapsed time and
`steps[].encodedResultBytes` for the received private payload size. Open's
`workerTiming` includes the Worker's source, read and document times. For
one step per line with indented Worker phases, replace `--json` with
`--timeline`.

One macOS arm64 run reported these first three operations in microseconds.

```text
open 86008 us  3290 result bytes  2 progress updates, 1/1
  execution 941 us
  open source 24 us
  open read 9 us
  open document 288 us
  finalization 141 us
page 1000 us  1825 result bytes
rows 3822 us  1510 result bytes
  execution 620 us
  finalization 75 us
```

Find those pieces in this order.

1. `plugins/formats/csv/plugin.json` declares the file target, extension rules,
   Functions and native adapter. The development selection enables Query.
2. `plugins/formats/csv/native/src/declaration.generated.rs` gives the adapter
   its Functions trait, Worker factory and catalog contribution. Set
   `native.sessionStore: true` and invoke the generated
   `impl_session_store!` when the adapter delegates both release methods
   to its `sessions: SessionStore<_>` field.
3. `plugins/formats/csv/native/src/lib.rs` resolves the local authority and Open
   policy. The SDK's `OpenScope` binds the Window and Session, sets the
   deadline, checks cancellation and the observed Revision, and publishes the
   completed Session. The CSV leaf detects dialect and infers the schema
   during validation. The adapter supplies the Document and the
   retained-byte allowances for the SDK's estimate.
4. `SessionStore` owns publication under the frozen policy. Schema reads its
   retained facts and returns the page through `page_result`.
   `LiveReadScope::start_local` binds Preview to the owning Window and held
   descriptor. Pass the format's `RecordBatchReader` and projected schema
   to `rows` to read, fence and frame the requested window.
5. `LocalQueryScope` binds the actual Query Job and the same Session. The
   adapter supplies a DataFusion CSV `FileSource` factory with the format's
   schema and dialect. The SDK provides the descriptor-backed table and
   Revision guard. The Run keeps the executor's Results and Plan evidence.
   [Worker adapter](PLUGINS.md#the-worker-adapter)

To verify a refusal, create a disposable CSV with a duplicate Header.
The CLI reports `csvContractViolation` with subject `header` on Open.

```sh
sample_dir=$(mktemp -d)
printf 'name,name\n1,2\n' > "$sample_dir/duplicate-header.csv"
bun run plugin -- --config build-configs/csv-development.json \
  open "$sample_dir/duplicate-header.csv" --plugin csv --json
```

## Change a declaration or a payload

Edit the declaration and native adapter together. Give each Function its
class and keep its private request and result bounds with the operation.
Add the native crate and generate its Worker feature and dependency. The
build configuration selects the adapter through that registration.
[Adding a format](PLUGINS.md#how-to-add-a-format)

```sh
bun run format-plugins:write
bun run format-plugins:check
```

A payload decoded by the WebView has a Rust type and a schema. Keep a typed
private plugin payload in its wire crate and register the root with
`prisena-schemas`. For incompatible private shapes authored outside the
fingerprinted wire sources, advance `native.privatePayloadRevision` in the
declaration. Rebuild the paired frontend and Worker for a private shape
change. [Payload contracts](PLUGINS.md#payloads-across-the-boundary)

```sh
bun run wire:write
bun run wire:check
```

## Add a plugin-owned Host test

The Worker compiles each selected plugin's `native/host_tests/mod.rs`.
Its existing harness exercises the actual catalog, source handles,
Sessions, Jobs and result claim. Decode each completed reply before
acknowledging it. Reuse fixture helpers in the owning plugin.

Give the driver its Open request and give each callable case the JSON payload
or SQL that it exercises. For a request that includes a retained identity or
Revision, provide a resolver that receives the actual Session and Open.
Before the first Open, coverage checks fixed requests and resolver
declarations for all compiled catalogs. The harness bounds resolved JSON
against the operation's limit before calling that operation.

Use `with_file_fixture` for an operation that needs a companion file, such
as ORC's index detail fixture. The shared runner uses the case's request and
file for semantic, revision, cancellation and ownership checks. Use
`with_table_fixture` if an operation needs a table other than the driver's
primary fixture. Pass the real selection to the harness callback and let
the fixture outlive that callback, which opens and releases its Session.
Each compiled plugin also gets Open cancellation and Session limit checks
with its primary fixture.

For directory LiveRead and Query cases, name the held Parquet member with
`with_parquet_revision_member` or `with_resolved_parquet_revision_member`.
A Rows case uses its fixture's exact population for boundary checks.
Supply it with `with_expected_rows` when the case uses a companion with a
different population. Use `with_end_row_total` when reaching the end of
that fixture yields an exact total.

File fixtures automatically run the shared seeded mutation check. Each
accepted mutated Open exercises its Session operations. The runner
resolves dependent requests on the original fixture and replays them on
the mutant. Use `PRISENA_MUTATION_TRACE=1` when investigating a failed seed
and `PRISENA_MUTATION_CASES` to change the default 256 seeds per fixture.
Set `exceptions: &[]` in the Driver to run all applicable checks. A named
exception needs its own reason in the Driver and the format's guide.
[Shared conformance](PLUGINS.md#host-path-tests-in-a-plugin)

For example, add this case to CSV's `native/host_tests/document.rs`.

```rust
#[test]
fn csv_authoring_example_opens_the_expected_fixture() {
    let hosted = HostedPlugin::start("csv");
    let (session, result) = HostedWorker::open_file(
        &hosted,
        "csv.open.v1",
        "csv-authoring-example",
        &fixture("csv-standard-v1.csv"),
        b"{}",
        decode_open_document,
    )
    .unwrap();
    assert_eq!(result.overview.source_name, "csv-standard-v1.csv");
    assert!(hosted.release_file(&session).unwrap());
}
```

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,test-support csv_authoring_example_opens_the_expected_fixture
```

The in-process harness exercises Host routing and the Worker adapter with
runtime-issued Jobs and descriptors. The confined harness starts the
compiled Worker, checks its real Hello and exercises process supervision,
Seatbelt, descriptor delivery, execution and retirement on macOS. Use the
native App for picker, WebView, multi-Window and appearance acceptance.
[Host-path tests](PLUGINS.md#host-path-tests-in-a-plugin)

```sh
bun run worker:build --config build-configs/csv-development.json
PRISENA_CSV_PROBE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,query-test-controls,test-support confined_csv_ -- \
  --ignored --test-threads=1
```

A single-plugin change uses the scoped Worker gate. It checks the diff from
`origin/main` and runs the full matrix when another surface has changed.

```sh
bun run default-worker:check --plugin csv
```

## Trace a failed Open

Create a disposable CSV with duplicate Header names and save the CLI report.
The command exits nonzero for this fixture.

```sh
scratch="$(mktemp -d "${TMPDIR:-/tmp}/prisena-authoring.XXXXXX")"
printf 'name,name\nAda,Lovelace\n' > "$scratch/duplicate-header.csv"
bun run plugin -- --config build-configs/csv-development.json \
  open "$scratch/duplicate-header.csv" --plugin csv --json \
  > "$scratch/open-failure.json"
jq '.failure | {code, subject, origin, wallMicros, workerTiming, workerLog}' "$scratch/open-failure.json"
```

The failure code is `csvContractViolation`, with subject `header`.
Use its origin to find the adapter's classification in the native crate.
The local development selection can include the approved Header explanation.
The log correlates the Worker epoch and failed operation. In the Workbench,
open **Failure details** on the failed File or Run. Its **Open Worker log**
action uses the failure's epoch and includes the Job when present.
Open **Format Workers**, then choose **Open Worker log** on the plugin's
row to see its latest attempt.
[Operation failures](PLUGINS.md#operation-failures)

Use the SDK's `prisena_plugin_sdk::development_note!("Bound local source")` to
record a first-party observation during a native Job or retained projection.
Pass a borrowed string literal or text in already funded storage.
An eligible local development selection shows the bounded, escaped Note
under the owning Job or Session in **Worker Log**. A string panic can add
**Unclassified developer detail** to its panic row. Notes have independent
coverage and may be lost under load. A product Worker drops the macro and
its arguments at compile time.
[Shutdown and diagnostics](PLUGINS.md#shutdown-and-diagnostics)

Add `--inherit-stderr` to the command when inspecting `eprintln!`, `dbg!`
or library output from the confined Worker. The raw stream goes to the
caller's blocking stderr, and the JSON report stays on stdout. The Workbench
uses the bounded records in the Worker Log.
[Run a plugin from the terminal](PLUGINS.md#run-a-plugin-from-the-terminal)

**Retry Worker** starts a fresh epoch for a retryable failure. Reopen the
File explicitly. Adapter-only development rebuilds can use that path with
the same Build Identity, operation catalog and admitted private payload
fingerprint. Rebuild the paired App for Build Identity or private schema
changes. [Start, Hello and epochs](PLUGINS.md#start-hello-and-epochs)

## Verify the change

| Change | Checks |
| --- | --- |
| One plugin's native code or Host tests | Run the scoped Worker gate, then the relevant native or confined smoke workflow. |
| Shared SDK, Host, runtime or contract | Run the full Worker matrix and affected Rust tests and strict Clippy. Check the engine-free graph with `bun run format-host:check`. |
| Declaration and generated wire | Run the write/check commands above. Check the chosen frontend bundle with `bun run frontend-selection:check`. |
| Failure mapping | Reproduce on the owning operation. Run `bun run failure-causes:check` and verify any approved local Developer Detail through the native CLI or App. |
| Document or frontend | Run `bun test tests` and `bun run build`. Use Browser Mock for presentation and the paired App for native, keyboard and appearance checks. |

Record the tested commit, selection, commands and results. Keep fixture and
source evidence tied to the produced artifact. [Verification matrix](../AGENTS.md#verification-matrix)
