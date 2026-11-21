# Format plugin diagnostics

Use these procedures with the [format plugin guide](PLUGINS.md) and the matching Worker build.

## Diagnose a failing operation

### Find the producer of a failed Open

Use the paired Parquet development selection and the four-byte
`short-footer.parquet` from the
[native smoke procedure](LOCAL_ACCEPTANCE.md#workbench-failure-details-and-worker-log).
After Open fails, expand **Failure details**. The code `parquetCaptureFailed`
and subject `open` classify the failure. **Failure origin** is the recorded
`file:line:column` where Rust built the failure. Use the source from the same
build. In this case the Parquet adapter's Open calls `parquet_open_failure`
and the development detail says the selected file is too short to contain
a Parquet footer.

Select **Open Worker log** and check the **Worker Epoch** and the matching
Job, operation and code. For a retained projection, compare its owning
Session's Worker Epoch and the recorded operation. For a startup failure,
open the Status Bar's **Format Workers** panel and select the Worker log
for the launch attempt. **Export log…** saves the selected attempt's bounded
records. An expired attempt, loss marker or unavailable log channel limits
the records you can correlate. A standalone origin identifies a mapping
site. The retained input and any approved explanation are the evidence for
investigating the underlying cause.

Run the same short-footer case and two other failures through a confined
Worker from the repository root:

```sh
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run worker:build
cargo test --locked -p prisena-default-worker --lib \
  --no-default-features --features plugin-parquet,query,developer-detail,test-support \
  host_query_tests::spawned_worker::spawned_worker_logs_failed_jobs_and_projections_with_real_origins \
  -- --ignored --exact
```

The test creates and removes its own short-footer fixture. It checks the
Open, a retained projection with an invalid limit, and a SQL execution
failure for the matching attempt, operation, and origin. The App separately
shows these fields through the Workbench. The CLI is tracked in
[Stage B2](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b2-the-command-line).

For `queryExecutionFailed` or `queryMemoryExhausted`, the shared engine
maps a generic failure at its own call site. A source, admission or native
read-budget failure takes precedence and carries the source-side origin.
For `sourceChanged`, follow that location to the Revision check for the
Session's held input.

The plugin guides record scoped failures for [Delta](../plugins/formats/delta/README.md#development-failure-evidence), [Iceberg](../plugins/formats/iceberg/README.md#development-failure-evidence), [Paimon](../plugins/formats/paimon/README.md#development-failure-evidence), [Hudi](../plugins/formats/hudi/README.md#development-failure-evidence).

### Preserve the cause at the mapping site

Carry the typed error into the adapter's classifier. Keep an existing
source or budget failure when it owns the reason for the refusal. Use an
approved public diagnostic for its defined stage. Use
`with_static_developer_detail` for an approved fixed explanation, or
`with_developer_detail` when the bounded, producer-selected local text and
its allocation are eligible. An adapter can forward a typed failure as
well as classify an error variant. A wrapper that constructs a failure
can use `#[track_caller]` to attribute it to the mapping site. Source
authority, build selection, and the limits in
[Operation failures](PLUGIN_NATIVE_LIFECYCLE.md#operation-failures) govern both text fields.

Use the SDK's `ResultFailureExt::map_failure_with_cause` for eligible typed
local causes when an actual `JobExecutionContext` is available. Pass
`DeveloperDetailStorage::StaticOnly` on prepaid paths. Use `Owned` on paths
whose failure may own the bounded new text. The context checks source
provenance and catalog eligibility before formatting. Review `Display` for
every cause in the chain. It must stream to the formatter with bounded work
and storage. For engine types that build intermediate strings, select the
eligible borrowed reason and stream it through `UnclassifiedDetailScope::format_message`.

Run `bun run failure-causes:check` after changing a mapper.
`verify-local.sh` runs it before the build. It checks syntax in the native
plugin modules, shared Worker, Host, runtime and SDK. It recognizes
`map_err`, `match` and `if let` error bindings and arguments forwarded to
helpers it can resolve by Rust module or associated-function path. It counts
lexical uses of a binding. A function that forwards two parameters directly
to `AdapterFailure::new` needs `#[track_caller]` at that call boundary.
Closures and async bodies introduce another call boundary. Expanded macros,
unresolved aliases, dynamic dispatch and complete data flow require code
review. The scan excludes test-only items and generated source.

The [exception ledger](../tools/failure-causes/baseline.tsv) identifies
one site per row by repository-relative file, qualified symbol and
tokenized source and mapping. Line shifts and comments keep that identity.
Duplicates require separate rows. A removed or relocated site produces a
stale entry. If a move keeps the same behavior, map the old row to the new
one in review. Prefer carrying the cause. When intentional, document a
public classification (`classification`), a cancellation
(`cancellation`), or a funded path's fixed refusal (`funded-static`).
`legacy` records the existing producer audit queue. Each region's ceiling
must match its remaining `legacy` count. Lower the ceiling in the same
change that removes a site. An unlisted region has a ceiling of zero. The
check reads the reviewed ledger at the local `origin/main` ref and rejects
any increase. Fetch `origin/main` before reviewing a topic branch.
[Regional ceilings](../tools/failure-causes/legacy-limits.tsv)

Adding or removing an unrelated entry cannot satisfy another site. To
inspect source locations and the two expressions, use
`cargo run --locked -p prisena-failure-causes -- inspect`.

### Run a plugin from the terminal

`bun run plugin` builds the host-architecture Worker and the unpublished
`prisena-plugin` tool using locked Cargo inputs. A leading `--config`
selects the same build file as `PRISENA_BUILD_CONFIG`. Use `--plugins` with a
comma-separated ID list for a temporary development selection that derives
Query and Generate from those declarations. The CLI build resolves
its engine dependencies with that Worker selection. The command uses the
Host's description, startup Hello, confinement, source admission and result
acknowledgement. The bundle declaration contains the Worker sidecar.

```sh
bun run plugin -- --config build-configs/parquet-development.json \
  open test-data/prisena-demo.parquet \
  --page parquet.row-groups '{"offset":0,"limit":1}' \
  --rows parquet.preview '{"scope":{"kind":"file"}}' 0 3 \
  --sql 'SELECT COUNT(*) AS n FROM data' --json
```

The example opens one File Session, projects its first Row Group listing,
samples three Preview rows and returns the count 6,000. By default Open uses
the Host's recognition of the path. Use `--plugin <id>` to select a
compiled provider explicitly, including when a damaged file cannot be
recognized. Open still checks the provider's declared local target shape.
For a table whose Open takes a selected metadata file, pass its root as
the source path and supply `--metadata <file>`. Paths are relative to the
invocation directory.

`--request <json>` supplies the Open request. Page and rows steps accept
the declared Function ID or the versioned operation key and the private
request object from the Document. Supply `{}` for an empty request.
`--rows` then takes the numeric offset and limit. Each of up to 16 steps
runs in argument order. SQL uses the Session's declared read-only Query.
The CLI observes the Host's Job channel, validates the result before
acknowledgement and consumes Run Evidence chunks once in order.

`--json` writes one `prisena-plugin-cli-v1` report of at most 1 MiB plus
the final newline. It includes the actual Worker Epoch, Session, completed
steps and their Job or projection association. Each Document's content
appears up to 16 KiB. Tabular results report retained row counts and a
sample of up to eight rows and eight columns. Sample values are Arrow
display text or JSON null. Each sample cell has a 96-byte UTF-8 bound.
On failure, the report keeps the admitted code, subject, origin, optional
diagnostic and allowed Developer Detail. It includes up to 32 scoped
Worker Log records and their loss and coverage facts. A callback panic's
row can carry Unclassified Detail. The log labels eligible Development
Notes by record kind. Without `--json` the CLI prints a text summary and
labels the development content in the failure's log.
In development, the optional `developmentLog` contains up to 32 observed
Notes from the invocation's Window, including completed steps before a
failure. The CLI snapshots the optional log before releasing its owner or
shutting down the Worker. Its coverage facts describe what was observed
by that point, and a queued tail can still be lost. The text and timeline
reports print those Notes with their label on the CLI's stderr.

Each attempted Open, page, rows or Query step can add `wallMicros`, measured
by the CLI from the step's selection through its result or refusal. Open
includes Worker startup after discovery. A stopped step includes any drain
needed before it returns. A failed step puts the same observations on
`failure`. `workerTiming` carries
the bounded durations reported in the Job snapshot. `progress` counts
changed readings the CLI observed on the existing Job channel and gives the
last completed and optional total counts as exact decimal strings. The
channel can coalesce intermediate readings. `encodedResultBytes` measures
the received private result, with Run Evidence reported separately. A
retained projection can report its wall time and result bytes. Missing
observations are omitted. Worker phase timings can overlap.

Use `--timeline` for a text report of steps in order, with Worker phase times
indented below each step. The timeline shows names, durations and counts.
Failure diagnostics still go to stderr. `--json` selects the structured
report when both flags are present.

The default invocation deadline is 60 seconds. Set `--timeout-ms` to
change it. Ctrl-C and the deadline withdraw startup waits or cancel an
active Job. A stopped synchronous Host call shuts down the invocation's
supervisor to drain the lanes. The CLI releases its Session and reaps the
Worker before it returns. Exit statuses are 0 for success, 1 for operation
or setup failure, 2 for argument errors, 124 for deadline and 130 for
Ctrl-C.

The native tests use the paired binaries produced by these commands.

```sh
PRISENA_BUILD_CONFIG=build-configs/csv-development.json bun run worker:build
cargo build --locked -p prisena-plugin-harness --features cli --bin prisena-plugin
cargo test --locked -p prisena-plugin-harness --features cli --bin prisena-plugin \
  native_tests:: -- --ignored --test-threads=1
```

The standalone tool looks for the Worker beside it unless
`--worker <binary>` is given. Set `--developer-detail` on the standalone
tool to allow the detail admitted by a paired development Worker. The
Bun command derives this policy from the build selection.

Pass `--inherit-stderr` to `bun run plugin` or the standalone CLI to send the
confined Worker's raw stderr directly to the caller's fd 2. The supplied
descriptor must be writable and blocking. The Host duplicates it without
changing its flags. The Worker uses `/dev/null` for stdin and stdout, and
the CLI writes its report on stdout. The caller controls the raw output's
destination. The Host dependency gate checks that the app cannot reach
the CLI-only inheritance feature.

### Build and startup symptoms

| Failure | Action |
| --- | --- |
| `format-plugins:check` reports stale outputs | Run `format-plugins:write` and review the whole generated diff |
| `format-plugins` names a declaration rule | Fix the declaration; the message names the plugin and field |
| `wire:check` reports drift | A Rust wire type changed: run `bun run wire:write` and review `schemas/` and `src/generated/wire/` together |
| `--describe` fails with `manifestMismatch` | The contribution disagrees with its declaration (format, target or Functions); the whole description fails, so at startup the directory root reports `workerLaunchFailed` and the log line carries the code |
| An entry is `repairRequired` at startup | Read the `prisena format worker:` log line; rebuild after changing the Worker and restart |
| Dispatch fails with `capacityExceeded` | A limit is full: queued Jobs or parameters (clears as queued work runs), or the Worker's pool of unclaimed results (acknowledge or discard them; an unclaimed result expires after `unclaimedResultSeconds`) |
| Dispatch fails with `payloadTooLarge (job-request)` | The submit would not fit its 64 KiB control message; nothing was sent. Shorten what it carries inline beside the private request (settings, authority paths) |
| A Generation fails `resultTooLarge (result-envelope)` | Its result envelope would pass the 60 KiB budget; nothing was published. State fewer outputs or shorter keys and paths |
| An unselected frontend appears in a bundle | Check import-boundary violations and `@__PURE__` annotations; rerun `frontend-selection:check` |
| Retry succeeds but a File stays lost | Reopen the File; Retry changes the epoch and rebinds nothing |

## Local performance recording and export

Ordinary builds provide Performance controls and the native Help submenu under
[ADR-0170](decisions/0170-record-data-free-performance-captures-through-the-host.md).
The [capture contract](research/observability-phase2-contract-20261006.md) owns the
exhaustive stage classification, closed code enum, runtime gates, owner/generation/realm
validation, limits, clocks, preview and native export. New adapter stages must be
classified there without changing results. Worker terminal durations do not establish
a start and remain unplaced; the independent optional Worker diagnostic FD is specified below.
Lane counters enabled after a connection opens are marked partial, with bytes omitted
from the canonical sample. A malformed capture segment closes diagnostics only;
ADR-0164 business-protocol fencing remains separate.

The [phase 3b extension](research/observability-phase3b-contract-20261006.md) classifies
all added WebView Event Timing/action, heartbeat/window/refresh, React region/phase and
Editor projection stages. The phase 2 commands accept their generated typed segments;
no child or plugin gains authority. Reports keep input sources/categories, action codes
and React region/phase distinct. Only the explicit profiling build supplies real React
actual/base elapsed observations; normal production reports them unavailable. `retained*`
remain logical retention proxies, not physical WebContent memory. Window occlusion and
unavailable environment fields are explicit. Diagnostics preserve all Job and Editor
business acknowledgements, including when an observer fails.

Performance state/flush transport explicitly targets each native WebviewWindow,
including the connected Editor's owner-allocated callback transport. The owner-scoped
state view pairs an optional `endReason` with its frozen `captureToken`, taken from
the same retained facts. Both are absent without that owner's snapshot, including
after discard or expiry. Explicit Stop (`manual`) and Save Watching
(`watchingSnapshot`) open the preview; `deadline`, `jobsSettled` and `extensionLimit`
announce readiness politely without opening a modal. Native menu and WebView controls
project the same Host facts. Readable closed-enum labels sit beside verbatim wire
names; the bounded copied summary keeps wire names.

Recording Stop and deadline drain currently available diagnostics without waiting
for a Worker final flush and conservatively mark `workerTailUnavailable`, even
when no Worker participated; Watching snapshots do not use that marker.

Save Watching uses a Host cutoff and a unique one-second all-realm drain; late post-cutoff records
stay in Watching, while unavailable finals and unaligned tails remain explicit
coverage. Valid client overflow and trusted Host refusals are counted separately,
once, including rate-limited finals; no diagnostic exception changes Job behavior.

Cold/reconnecting Editor diagnostics use the owner's cached generated state after
child-connection authentication and before initial projection delivery. Prepared
nonce/subscription startup observes genuine first receive/commit without a new
command or business wait. Same-generation refresh retains those observations;
Off/replace/dispose retires them, and diagnostic failure preserves `didRender`.

The phase3b accuracy follow-up separates uninspected Event Timing entries from
known dropped records. Generated segments carry cumulative realm/generation entry
counts, and final manifest coverage includes report/summary omitted group counts.
Private UI action incarnations are de-identified by the Host; shared Editor
projection attempts keep their intentional correlation. Limits and units are
owned by the [phase3b contract](research/observability-phase3b-contract-20261006.md).

### Optional Worker performance streams

[ADR-0171](decisions/0171-isolate-bounded-worker-diagnostic-streams.md) and the
[phase4 stage contract](research/observability-phase4-contract-20261006.md) own the
independent optional FD202, closed2048-byte packets, source rates and trusted
Host Job mapping. Its dedicated receiver parks on Off; diagnostics never fence
a Worker or change a terminal result. Real scopes/partial and queue reason sets
complement unplaced fixed terminal timing. Query/account and Worker/cohort
reservation peaks share the authoritative ledger; typed spill metrics use the
exact executed Arc, with rows bucketed. No descriptor authority or permission changes.

The fixed terminal timing accumulator remains allocation/lock free. Enabled
streaming enqueues records into one bounded lock-free queue and never touches the
socket on a business thread. The dedicated diagnostic thread alone sends, at most
8 packets per 10 ms turn, and keeps a batch a full peer buffer or the packet budget
refuses for its next turn; only a full queue or an invalid record is counted as
loss. Off adds no diagnostic clock reads.

Host probe callers publish one coalesced generation request and wake the dedicated
receiver; they do not read a clock, acquire transport locks or send a datagram.
The receiver timestamps and sends it, retrying only an **unsent** probe once per
10 ms for at most **1 second** (at most 100 attempts). Requests coalesce without
extending that pending window. Only successful delivery adds a ticket to the
existing eight-ticket table; a sent probe is not retransmitted, and its genuine
reply remains eligible. Begin establishes the renewal timestamp before it
acknowledges the generation, so the next lease renewal waits 10 seconds. Off or a
generation change cancels pending delivery. Expiry leaves proof unavailable and
never fences the Worker, alters Job results or manufactures aligned records.

The revision check, acknowledged receiver park, tail drain and gate change are
one protected Host transition. A stale Off refresh cannot stop a newer generation.
Launch/Ready/accepted-Job paths offer bounded trusted metadata; they never enter
the diagnostic registry or wait for endpoint acknowledgement. Each exact endpoint
owns a single accepted-Ready canonical cell and a generation-tagged mapping queue.
At most32 bindings exist across pending/registered endpoints; each endpoint has
at most1,024 queued mapping entries and1,024 installed mappings (2,048 total).
Contended/full authority handoff marks only diagnostics unavailable; it is not
counted as a fabricated dropped record. Received packet/source loss is capture-
endpoint coverage independent of the packet's first owner, counted once in record
units, including association expiry and receiver/pending overflow. A batch can mix
Jobs: records of a Job not yet associated wait in order for at most one second while
the rest proceed, and only they count as lost after it.

Business connection retirement marks its diagnostic endpoint unavailable with
atomics, without waiting for socket disposal. Retained Sessions and Runs may
keep the connection alive, but a new capture Begin admits only open endpoints.
Off still drains the ending generation's queued records and unreported closure;
closed endpoints never wait for a receiver acknowledgement. Closure and absent
finals remain in the capture that lost them, while later captures do not inherit
that endpoint or spend their WebView final-segment window waiting for it.
The diagnostic consumer completes retirement by closing the socket and waking
an Off-parked receiver before excluding it; retained references do not keep
that receiver asleep indefinitely.

Query/cohort peak snapshots come from the already-required account close
transaction, without a separate diagnostic ledger lock or scan. Finalization
ends after the actual terminal commit and state-lock wait; preparation success
cannot override late cancellation, source/envelope rejection or accounting failure.
Failed/canceled counts remain visible for partial records while duration
quantiles exclude them. Worker trace lanes use synthetic IDs and dense owner/epoch
axes; terminal-only or unproved starts remain unplaced. The reserved shared native
clock and conservative proof/anchor error remain in every frozen mode.

### Capture analysis and V1 compatibility

The local `scripts/perf/` tools consume the same typed canonical observations and
generated contracts; they do not acquire a second copy of Job metrics. V1 stderr
remains opt-in and data-free. Its sink now treats serialization/write failures as
diagnostic failures, including BrokenPipe, without changing Job outcomes. Ordinary
runs still print no performance records. Fixed terminal timing remains always-on.

Baseline files keep producer, elapsed metric, mode, paired loop control, sample
outcome and capture coverage explicit. Worker resource bytes/structural counts are
exact and data cardinality remains bucketed. Summary elapsed, true spans, input
fallback, Event Timing and React render measurements remain separate distributions;
none are CPU measurements. Capture loss counters preserve their own units, including
observer entries, missing segments, closed realms and omitted report rows. Analysis
uses canonical records and can recover report/projection omissions, but never missing
observations or unplaced starts. Native probe results do not replace GUI acceptance.
The bounded streaming consumer resolves each batch's Ready/Clock controls before
consuming record packets. A Clock reply between a deferred Begin and its End
cannot invert their order; both keep their genuine timestamps. Failed proof still
closes only diagnostics, and expiry without proof remains explicitly unplaced.

The [phase5 actual evidence](research/observability-phase5-verification-20261006.md)
keeps all accepted timings and every coverage counter. A lossy capture prevents
the baseline contrast even when business Jobs succeed; both warm Recording
attempts are retained with that result. Warm Watching and process-cold Open have
qualified coverage in the recorded runs. Interleaved Open read/decode summaries
remain canonical/report observations without fabricated continuous trace spans.
