# Format plugins

> [ADR-0293](decisions/0293-maintain-local-filesystem-on-main.md) defines the
> local filesystem scope of `main`. Sections describing remote sources, stages,
> build selections or acceptance are historical records of the paused branch.

This is the one guide to Prisena's format plugins: what a plugin is, the Rust
adapter contract, the Inspection Document it publishes, its optional frontend
contribution, the native lifecycle it runs under, recognition, and how to add
a format. [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
governs it. [Building Prisena](BUILD.md) owns build commands, selection and
the build identity; [Architecture](ARCHITECTURE.md) owns the module map and
lifetime rules; [Application Settings](APPLICATION_SETTINGS.md) owns the
configurable Job policy. It replaces the five `FORMAT_PLUGIN_*` guides, archived
under [research](research/) on 2026-09-28.

Everything below describes the implemented source tree unless it says
**deferred** or **not verified**. Browser Mock evidence proves presentation
only; native behavior needs the native checks in
[Local Acceptance](LOCAL_ACCEPTANCE.md).

**Local DuckDB development:** [ADR-0218](decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact dependency/private bridges and native C++ coverage exception
only for the final qualified `duckdb-development` cohort `cf2f1997b94702d893e80ba73150305c37620d65`.
The [verification record](research/duckdb-local-readonly-development-verification-20261027.md) separates signed ARM rows at `5f7b5c47`,
current integrated automation at `cf2f1997`, final gates and older metadata.
User SQL stays in DataFusion; Open publishes the complete bounded eligible
catalog, including present-empty, and selected-table Preview shares the same
admitted base-table identities. Views/generated or unsupported whole tables
remain metadata. Source drain, runtime/provider Drop before encoding, the
canonical original `retained_value_owner`, actual managed payments and Job zero
checks remain mandatory; escaped controlled values retain their original debit
and fault the real account. No second retirement hook or invented allowance is
introduced. The native C++ decoder/catalog/execution/errors/chunks are outside
P/W under this explicit exception, not funded by a guessed scan allowance.
Native heap/RSS/read volume and hard native-call deadlines stay unmeasured.
All other readers keep their full funding requirements. Parquet remains the
default; no DuckDB writes, Generate, remote sources or arbitrary native SQL.
Recording/consumer publication is a separate presentation slice.

**HDFS role: internal foundations, application integration pending:** [ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) add a Host-supervised single-Job Reader role in the same selected Worker binary, without another Format Plugin, sidecar package or per-plugin receipt. Existing Format Workers retain one process per plugin, catalog admission, four lanes, Sessions, Query and results. They receive a typed bounded range channel and Host completion receipt, never HDFS tickets/keys/block tokens. The Reader owns the exact credentials, HDFS observations/ranges and native drain under original source/Job/Binding/Generation plus both epochs/readiness. Success requires final NN validation and actual Host-confirmed Reader exit/reap before the receipt/publication; returned aliases remain paid afterwards. The shared HDFS controller includes Host preparation and Format Worker aliases rather than multiplying allowances by Reader count. Role/Host/source/GSS and native application qualification remain pending; current remote transport is S3.

## What a plugin is

A plugin is repository-owned and statically compiled. Its own sources are:

```text
plugins/formats/<id>/plugin.json                  the declaration
plugins/formats/<id>/native/                      the native crate (`prisena-plugin-<id>`): the Rust adapter
plugins/formats/<id>/wire/                        optional engine-free crate of its payload types (`prisena-plugin-<id>-wire`)
plugins/formats/<id>/frontend/                    optional frontend module, its components and stylesheets
plugins/formats/<id>/generator/                   Generator options, exactly when it declares Generate
plugins/formats/<id>/i18n/en.ts                   optional catalog of its own messages
```

plus one `plugin-<id> = ["dep:prisena-plugin-<id>"]` feature line, with its
optional dependency, in `crates/prisena-default-worker/Cargo.toml`. A native
crate builds on `crates/prisena-plugin-sdk` and its own leaf crates, never on
the Worker. Every selected plugin is compiled
into the one Worker binary, `prisena-default-worker`, behind that feature; the
Host runs one application-wide, lazily started process per plugin
(`--plugin <id>`), shared by every owner Window. The Workbench presents every
plugin the same way: from the Inspection Document its Worker returns. An
optional frontend module adds only renderers for its own `custom` blocks and
its SQL defaults. Changing a plugin means rebuilding the application.

| Plugin | Capabilities | Selection |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate; frontend module (Quick Look block, SQL defaults) and Generator options | Default product (`build-configs/default.json`) |
| `csv` | Open, Metadata Preview, Data Preview, Query; no frontend module | Development only (`build-configs/csv-development.json`) |
| `orc` | Open, Metadata Preview, Data Preview, Query, Stream Bytes; no frontend module | Development only (`build-configs/orc-development.json`) |
| `avro` | Open, Metadata Preview, Data Preview, Query, Block Bytes; no frontend module | Development only (`build-configs/avro-development.json`) |
| `paimon` | Open, Metadata Preview, finite logical Data Preview/Query, held Parquet footer pages; no frontend module | Local development (`build-configs/paimon-development.json`); five Functions and the 512 MiB/K1 Preview operational profile have [finite native acceptance at4719](research/paimon-finite-local-read-only-native-acceptance-20261027.md). The sixth, `paimon.physical` (held data-file footer pages, ADR-0233, 2026-10-28), shares that profile and has Rust, Host and spawned confined checks only. Source-labelled Rust/wire/confined results remain separate. Query-disabled selection keeps five Functions including Preview; unlisted profiles retain explicit shortfalls. |
| `delta` | Open, Metadata Preview, finite logical Preview/Query and held Parquet footer inspection; no frontend module | Local development (`build-configs/delta-development.json`); finite local read-only workflow natively verified at f985; matrix passes by explicit source composition; final review/publication pending |
| `iceberg` | Open, Metadata Preview, finite logical Preview/Query and held Parquet footer inspection; no frontend module | Local development (`iceberg-development.json`); finite Complete/ordinary local workflows have scoped native verification at f985. Labelled JSON compatibility remains. [Current migration gates](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) precede adoption |
| `hudi` | Open, held base-file Parquet footer pages, finite local v6 COW/MOR Preview and Query; no frontend module | Development (`hudi-development.json`); [currentc0/f7 qualification](research/hudi-mainf7-integration-verification-20261028.md) has passed current checks and scoped final review. The later footer read (`hudi.physical`, ADR-0233, with the `metadataPreview` capability) has Rust, Host and confined COW checks only. Prior main66f acceptance stays source-labelled; writes/Generate unavailable |
| `duckdb` | Open, retained Metadata Preview, selected-table Data Preview and schema-qualified shared Query; no frontend module | Explicit local-development scope at `cf2f1997b94702d893e80ba73150305c37620d65` under ADR-0218; [separate source/artifact records](research/duckdb-local-readonly-development-verification-20261027.md). Native C++ funding exception only; managed/source/Job rules preserved. No writes/Generate/remote/native SQL; no RSS or Intel runtime/release claim. |

Delta/Iceberg normal factories opt Preview and physical callbacks into Some local
profiles; ordinary SQL uses the common current-Task/source-funded binding.
The [native workflow](research/delta-iceberg-local-read-only-native-verification-20261027.md) binds the finite supported flows to the
Saved f985 pair. The feature matrix passes by explicit source composition;
final review/publication remains pending. Dated source-only/None
checkpoints below retain their original source status. The approved goal remains full local
read-only inspection, Preview and SQL through the generic path.

Delta/Iceberg local detail has a finite contract: historical Delta CDF rows,
table-member Page detail, stored Bytes, physical Preview, ORC/Avro child detail
are unavailable. `delta.cdf` remains retained
configuration/declaration inspection; `delta.bytes` remains captured metadata
byte windows, not a data-member read. Held-Parquet footer declarations use only
an already held member and do not grant physical rows or Page/Bytes access.
Their pages come from the shared `prisena-parquet-footer-document` leaf
([ADR-0233](decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)):
the data file, its physical schema, its Row Groups, each Row Group and each
Column Chunk, in the Parquet page grammar, every request paid from the
plugin's own original P. Every held data file opens its footer from the
listing that names it and from its own page, and the footer's data file page
leads back through the navigator's `member_links`: Delta's to the Add's file
page, Paimon's to the file's rows and its manifest entry's page, Hudi's to a
COW slice's rows and page or a MOR member's associations window.
Logical table Preview/read-only SQL and independent standalone plugins retain
their separate contracts. These limits require catalog/refusal/recovery and
native qualification; no new acceptance is implied by the source change.

The `paimon-development.json` configuration selects the intermediate `paimon`
declaration. Its retained `paimon.page` Function serves section/member/field
windows; requests come from the engine-free `prisena-plugin-paimon-wire` crate.
Finite append and the implemented normal-entry PK classifier use the existing
`paimon.query` EngineExecution declaration and held-member source path. The
ordinary Preview declaration exposes `paimon.preview` as the fifth Function
and selects `paimon.preview.v1` with 512 MiB/K1, thread 1, partition 1 and
batch 256. For an append table, its rows name their data files and each held
file's page reads that file alone (`{ "entry": n }`); a primary-key merge
stays whole-table (S6e). The sixth, `paimon.physical`, shares that profile: a held data
file's Parquet footer pages through the shared footer leaf (ADR-0233), with
its funding in the [footer ledger](../plugins/formats/paimon/native/FOOTER_INSPECTION.md).
No frontend module is introduced. Unsupported row profiles retain
inspectable metadata and refuse row execution. The [adapter guide](../plugins/formats/paimon/native/README.md)
states limits and component/actual Host evidence. The
[exact `ed2a1203` native record](research/paimon-append-query-native-acceptance-20261027.md)
passes confined Worker and paired native Query for this finite profile, including
source refusal, cancellation/recovery and FD/shutdown cleanup. The normal PK
route has a [current shared-source integration record](research/paimon-production-pk-query-verification-20261027.md#current-shared-source-integration--2026-10-27):
the latest [verification](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
composes14 Rust gates at `78af00ae`/`ade0edb7`, current wire checks and a fresh
ordinary Worker with2 Paimon/7 shared confined checks. The later
[4719 finite native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
closes the listed Preview/Query/profile and lifecycle scope. The changed route is not covered by
the append acceptance or by private Native89/Worker24 components. Its
MOR partition/user-sequence/field-ID subset and narrower unpartitioned,
internal-sequence, same-Schema DV subset are owned by the adapter guide.
Shared #798/#802 sources and the Paimon caller updates are integrated in the
current main integration. Paimon converts its existing payloads to the shared carrier,
keeps the optional QueryCatalog absent and rejects unaudited populated catalogs,
and calls `bind_current_source` before Query binding. The ordinary Query caller checks its borrowed actual Job witness before
Session/source binding, while Local Preview explicitly supplies no Query
witness to the shared funded binder. This source integration adds no Paimon
catalog. Its Rust/ordinary-child and finite paired-native results are recorded
separately, without inferring process/RSS or other-profile qualification.
The [Paimon plan](PAIMON_PLUGIN_PLAN.md) tracks admitted profiles, source-bound
acceptance and remaining limits.

These are the only declarations. Capability subsets and several plugins of one
format are unit-tested with synthetic declarations (`tests/sourceOnlyPlugin.ts`,
the Worker's catalog tests), not with extra repository plugins.

Hudi has an approved local read-only development scope under
[ADR-0213](decisions/0213-reintroduce-local-read-only-hudi-plugin.md).
Its [plan](HUDI_PLUGIN_PLAN.md) separates implemented source, qualification and
remaining COW/MOR acceptance. Current development source declares `open`,
`dataPreview` and `query`. Open captures literal `.hoodie/hoodie.properties`;
fixed declared profiles 6/1, 8/2 and 9/2 also capture bounded active names and raw
payloads. Property paths never direct I/O. Completed canonical metadata is
Required; pending payloads and namespaces are Discovery. Inline properties,
catalog and original-byte pages need no metadata callback. Open reads no Parquet
rows and derives no row schema/count from declarations.

The narrow v6/1 COW path additionally captures a complete bounded Discovery
tree, a Required empty `.hoodie/archived` directory and selected Required held
base members. The owned reduction freezes an actual completed instant and
recipe; unsupported semantics remain labelled raw metadata, while actual unsafe,
failed or limited source operations refuse Open. Later ordinary commits do not
advance that Session. Required changes fail subsequent verification; Open Latest
captures a new recipe/Revision. The [native guide](../plugins/formats/hudi/native/README.md)
owns its exact capture bounds and source/quote contracts. The raw 8/2 and 9/2
profiles remain metadata-only for row operations.

Candidate Preview/Query use the same private held-source binder, original
planning P and actual producer W. Before table binding, every selected physical
schema must agree and satisfy the original latest commit's bounded logical
declaration, including ordered user names/types/nullability. An absent or true
`hoodie.populate.meta.fields` requires the exact five stored metadata fields;
false permits either that complete observed prefix or data-only fields. The flag
controls value population, not whether the writer stored the prefix. No prefix
is fabricated and user-field comparison stays strict. There is no missing-field
fill, virtual column,
cast or schema evolution. Binding admits complete topology; executed scans check
full rows before projection. The StreamingTable supplies no admitted row statistics. Empty
recipes lack an admitted physical schema and refuse rows. The helper's explicit
[v6 physical subset](../crates/prisena-parquet-admission/README.md#explicit-inventoried-hudi-v6-physical-option-source-implementation-unbuilt)
and [logical subset](../crates/prisena-hudi/COW_SCHEMA.md) bound compatibility.

The combined H4 source also captures a narrow v6/1 MOR candidate through the
same original Open C/input. Open admits no merged Snapshot. The common binder
chooses the full MOR path, preparing metadata/profile/latest/writer/physical
schemas under original P, then complete checked records, typed Delete-v3 and one
input-wide legacy overwrite merge under actual W before output. Every failure
aborts without base-only fallback. A separate Rows operation has no inferred
columns/count. [The native planning and producer guides](../plugins/formats/hudi/native/MOR_CANDIDATE.md)
own source, work, shared read and alias limits. Combined MOR source is not yet qualified; earlier pure/native metadata
results do not qualify its original P/W, Some or row behavior.

Candidate H5 inspection adds generic paged COW partition/group/slice/inventory/
transition catalogs and a strict latest declared logical-schema TreeTable.
Every value remains labelled as a declaration, selection or observed source
fact; original Raw links retain source-member/token offsets. Unsupported schema
syntax remains inspectable as unavailable plus Raw, while source, cancellation,
allocation and budget failures fail Open. The same original Open C pays the
projection and one whole-result count-before-encode pass within the existing
2 MiB/256-page/1,024-outline ceilings. Source213 has 375 real Worker recording
files with independent audit0 and scoped native presentation/lifecycle evidence.
The source94 Properties route repair has its own matched-pair native delta.

`hudi.preview.v1` selects a candidate local Some profile: 512 MiB, one active
Job, one thread/partition and batch size 1,024. The held footer read
`hudi.physical.v1` shares it; its [footer ledger](../plugins/formats/hudi/native/FOOTER_INSPECTION.md)
states its own funding. It uses the actual context/Task/runtime
and ordinary read_table Snapshot. Rows windows accept limit 1–100 within the Job
allowance, with offset+limit at most 2,097,152 and total None; the actual reader,
work or result bound can refuse earlier. A nonempty recipe page offers the Rows
operation without fabricated columns/counts. Each COW file slice page offers its
own rows (S6d2): the request names the slice (`{ "slice": n }`), the scan reads
that one base file, and the rows header states the slice as its scope and
annotates each row with the base file whose footer page it opens. Query uses
the shared read-only SQL/Run path and `data` binding. The private Preview
binding returns the same
original P. Two once-only W scopes on that P/task/account separately prepay the
bounded staging Vec (at most 100 rows/nonempty batches) and new encoder scratch.
The latter invoice borrows the actual staged typed graph before constructors;
physical buffers retain their original source W. The actual prior-paid receiver
writer receives the existing Rows/IPC frame directly and mints the nominal
result; no legacy result Vec is returned. Ordinary success/error paths drop
execution aliases and await source cleanup/final Required verification before
minting. Panic requests stop and follows central owning-error/runtime cleanup;
it claims no successful final fence. Original schema/buffer last-Drop and central
account-zero remain separate obligations.

Current c0/f7 qualification is recorded in [the source record](research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.

Declared capabilities and source conformance cases are not runtime acceptance. Scoped active-metadata native qualification at
`4fc02769` ([record](research/hudi-active-metadata-native-verification-20261027.md))
and properties-only `c64fb874`
([record](research/hudi-properties-native-verification-20261026.md)) remain
historical, separately scoped evidence. They qualify neither this frozen recipe
nor Preview/SQL. H3/H4/H6 were incomplete at those historical metadata-only
checkpoints; current finite qualification is recorded separately above.
Generate and writes remain absent.

Local read-only Delta Lake and Iceberg development plugins are approved under
[ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md).
Delta has a bounded JSON/checkpoint metadata implementation; Iceberg has a
normal Complete metadata factory source with labelled JSON compatibility,
implemented but uncompiled/unverified. Historical native acceptance remains
selected-JSON only. Row execution and broader Iceberg
manifest/delete interpretation remain incomplete. The [migration plan](TABLE_FORMAT_PLUGIN_PLAN.md)
separates dependency/source-authority prerequisites, adapter delivery and
source-bound native acceptance.

The `delta` plugin accepts one native local table-root grant and recognizes
only a literal `_delta_log` directory. A complete bounded immediate listing
selects the fixed latest Version and a complete checkpoint instance at or
below it, followed by every contiguous JSON tail commit. Without a base,
every JSON commit from 0 through V is required. Classic Parquet V1/V2,
complete multipart V1 and UUID V2 JSON/Parquet roots are supported within
the checked physical subset. V2 uses complete inline file state or exact
sidecars, never a mixture. No missing, malformed or incomplete selected
recipe silently falls back to an older Version or another checkpoint.
`_last_checkpoint` remains bounded Discovery evidence, not source authority.

The pure `prisena-delta` leaf shares typed constructors and one reducer
between JSON and checked Parquet actions. It retains active Add/Remove/DV
identities, tombstones, signed application transactions and latest domain
actions. Checkpoint state does not invent prior commits or the original Add
Version. History contains only actual JSON tail commits. Protocol/features,
mapping, DV/CDF declarations and non-Parquet providers remain visible metadata
with explicit row-admission limitations; data-file, DV and CDF payloads are
not read. Unknown non-null actions are refused. Unprojected known checkpoint
fields remain explicitly named as unread rather than fabricated evidence.

Delta's shared JSON source parser additionally refuses the exact decoded object
keys `$serde_json::private::RawValue` and `$serde_json::private::Number` before
Value construction, even when escaped, nested or after another member. Both
names are legal JSON; this is a Delta admission restriction against downstream
serde representation changes, independent of the selected feature mode. String
values containing a name and keys with a suffix are unaffected. The neutral
preflight has no serde-specific rule; its optional borrowed rejection list is
work-metered and an empty list preserves the original API behavior. Refusal is
`KeyRejected`, separate from JSON syntax failure, with the original quote offset
and no source excerpt. Original interruption causes and memory ceilings remain.
The [leaf/source proof](research/delta-json-key-policy-proof-20261024.md) records
six actual serde test units, aligned checkpoint/OCF/helper regressions and actual
Complete cohorts. All13 standard gates and eight paired Worker tests pass at
2f33c38e. Its new native pair rejects both keys, retains prior checkpoint Bytes,
recovers after restoration and passes ORC/Avro/Parquet regression, retained Run
evidence, source-handle release and normal retirement. These results establish
neither an enabled native vulnerability nor complete native budget/row admission.

Its generic Document offers Overview, Schema, History, Files/file detail,
Metadata, checkpoint/member facts and captured Bytes, retained state and
bounded original JSON/decoded-string windows. Tables use 100-entry windows;
Schema retains ancestor context. Text windows are at most 16 KiB; original
binary members use the standard fixed 16 KiB Bytes grid under ADR-0193.
Declared sizes/statistics/timestamps remain declarations; absent commit
timestamps and original checkpoint Add versions stay absent. Raw Parquet is
never serialized into purported source JSON. Long map names/values and domain
configuration have full decoded-value windows. The common overview omits
file size/source modification time and retains its own publication time.
All projection functions read only retained bytes/evidence, including after
source changes. Worker-minted log identities in private raw/Bytes requests use
canonical decimal strings, preserving every admitted Version across WebView
JSON. Rust also accepts legacy safe numeric identities but refuses unsafe
numeric requests rather than resolving a potentially rounded log. Decoded or
escaped value Code is decoder-native evidence; original log/member text and
bytes keep source-artifact provenance. State catalogs and complete values
preserve null/string types, including a literal string named null. The plugin has no Data Preview, Query, Generate or frontend
module; `delta-development.json` also selects ordinary Parquet capabilities.

Open permits at most 1,024 immediate log entries (1,026 raw including dots),
64 actual JSON tail commits, 32 checkpoint parts, 32 sidecars and 128 captured
metadata members. Each commit/checkpoint member is at most 1 MiB; all captured
source bytes total 8 MiB. JSON actions are at most 64 KiB; the shared action
count is 16,384. JSON admission permits 262,144 nodes, depth 32, 8 MiB aggregate
source string bytes and 64 Mi work steps. Embedded schema is at most 32 KiB,
512 nodes/depth 16; stats JSON is at most 32 KiB; distinct references at most
256. Normal relative UTF-8 paths are at most 4,096 bytes/32 components, each
at most 255 bytes. URLs, traversal, aliases and foreign/absolute references
are refused before corresponding member I/O. Sidecar paths resolve only
below `_delta_log/_sidecars`; declared size is checked against the held input.
The [physical guide](../crates/prisena-parquet-admission/README.md) owns supported
codecs/types/encodings and complete footer/Page/Arrow admission limits.

Immutable admitted JSON preserves fresh-deserialization capacity bounds for
the engine-unified IndexMap graph; the default BTreeMap graph is also checked.
One leaf ledger joins retained source/semantic ownership and live physical/
lexical permits, with 64 MiB retained/working policy ceilings. Native input
scratch and Document encoding use separate lifetimes inside the existing
8 MiB transient allowance; there is one 64 MiB semantic working reservation.
These are conservative component accounts, not RSS measurements. Independent
SDK raw/final semantic/Session audits combine at one capture seal within the
tighter of 64 MiB and Job/Worker retention headroom.

The SDK freezes descriptor-backed inputs. The log listing and checkpoint hint
are discovery observations: all must still match at Open publication, but
future commits/hint changes do not move a published Version. Selected JSON/checkpoint/sidecar
members are required observations, retained by descriptor and exact bytes.
Source Revision hashes root label/log-directory identity, selected Version,
recipe topology/order/roles/part/encoding, member witnesses and bytes; it uses neither an acquisition ID nor a clock.
No permanent Open Job context/deadline is retained. Retained projections do
no I/O; later source operations must use their own Job runtime and verify the
frozen required members. These input facilities alone do not admit row scans.

The private checked Delta constructor has a source-only contiguous JSON path:
1..64 logs0..Version,32KiB aggregate original JSON,8KiB schema and0..16 final
active Adds, with the same flat schema/one nullable String partition/NoDV
profile. Each active Add's actual version and physical line select its own
original tags declaration; None/null and Some(empty) remain distinct. Every
held log contributes its real witness to the official recipe/current Version,
including Remove-only logs. Original Task/P/C/W, per-log URL/clone and per-Add
parser/error payments remain explicit. Required verification fences all recipe
logs and final active data; removed files acquire no row source role. Normal
metadata-only/None declarations, NoPredicate/core filter refusal and engine
residual behavior stay unchanged. New tests and C/artifact/native acceptance
are pending; the [source ledger](research/delta-json-tail-source-binding-20261026.md)
distinguishes this slice from full checkpoint/DV/mapping/evolution/read-only work.

The gated active-data source strategy implements proposed
[ADR-0205](decisions/0205-bind-gated-delta-active-data-source-closure-at-open.md).
The [scoped acceptance](research/delta-held-data-native-acceptance-20261024.md)
records strict in-process source tests separately from normal-factory native
metadata regression and completed File/Run release/normal Quit at `fa33a003`.
That earlier generated factory remained metadata-only. An explicit native
`test-support` factory exercised the same Open body in strict candidate mode
through submitted TableRoot Jobs; it is not a WebView option or row Function.
Known unsupported metadata declines before data binding. A candidate uses the
same joint128-member/133-descriptor inventory for hint, metadata and active
Adds; any failure after strict binding begins aborts that Open with its original
cause. Data payload bytes remain unread. Reserved log directory case aliases
and held device/inode aliases of selected metadata/hint are refused as data
roles. Shallow Add/recipe IDs are prepaid and audited in the original capture,
retained by the same covered Session; strict revisions have their own fixed
held-source domain. This gated source mechanism is separate from official
normalization, physical/partition admission, provider/Preview/SQL and actual
strict confined/native row acceptance. The
[migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md) records those distinct gates.

The inventoried excluded core also has a process-only typed reconciled-seed
route under [ADR-0207](decisions/0207-import-reconciled-delta-seed-through-official-core.md).
It imports genuine fixed-Version protocol/metadata and the complete active Add
inventory through official schema/configuration construction, with NoDV and
NoStats execution. Predicates retain full residuals before limits; actual
metadata queue activity and original owning errors retain the caller's scope.
The [source guide](../third_party/deltalake-core/README.prisena.md) and
[finite proof](research/delta-typed-seed-proof-20261024.md) distinguish historical
verification from the main-based99f539a5 gates (43/72, both strict modes and
source/cohort/format pass). This independent
source mechanism uses existing merged APIs; runtime/source-closure and actual-
context mechanisms remain separate and supply no native authority here. Production
constructor/physical P/W, application dependency adoption and native rows remain
required. The accepted application evidence covers metadata only; the later ordinary Delta row source remains unqualified.

The later [excluded execution-controls proof](research/delta-execution-controls-proof-20261024.md)
at f4724337 on actual main6fa21acf validates and lends the actual execution Arc
before child work, retains it through lazy opening/cleanup, and admits format
rebuilds before cloning or delegation. Existing contexts keep no-op defaults;
metadata failures preserve their original owning causes. Pure layout getters
reflect actual controls without constructing work. Fresh43/82 tests and nine
source gates pass, but the global Scalar/layout gate remains false. These
excluded-core mechanisms are not adopted plugin/SDK contracts, a complete native
P/W allowance, ADR-0209 approval or application row authority. No new app native
smoke is supplied or required by this excluded-only source change.

P3a local native acceptance and exact tested source/executable hashes are
recorded in the [migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md) and its
[native record](research/delta-json-native-acceptance-20261022.md). This is
metadata acceptance only; remaining table stages stay required.

The `iceberg` plugin uses the existing `tableWithMetadata` picker and generic
TableRoot grant. Recognition checks the literal `metadata` directory; Open
captures the exact explicitly selected regular JSON member. It performs no
listing, latest-file discovery or catalog lookup. The same once-captured JSON
and paid leaf tree choose the mode before referenced I/O: the supported V1/V2
source-quote profiles select current-Snapshot Complete metadata, while
unqualified V1/V2 families retain labelled JSON declarations. Once Complete is selected,
missing/corrupt/unsupported references and admission/publication errors fail
without JSON fallback. Only its local list/manifest references are followed, using explicit
`NativeZlibRsDeflateV1` permission for Null and strict raw Deflate from the
captured Header. Compiled Snappy/Zstandard/Bzip2/XZ features grant no admission;
unsupported codecs fail without fallback. The original Open control funds
codec prepass and independent checked-reader working state before construction,
then original Schema/Value/official/retained owners keep their payments. This
new policy still requires actual this-round source/artifact/backend/C gates.
The finite ordinary path now captures admitted data/delete descriptors for
logical Preview/SQL. Historical selection and out-of-profile rows remain
unavailable. This implemented ordinary-Open path has compiled components and
has the recorded component/App/closed-Worker bindings and scoped native verification at f985; the feature matrix passes by explicit source composition and final
review/publication remains open. Its shell-free
[leaf](../crates/prisena-iceberg/README.md) checks one bounded v1/v2 declaration
tree, with original covered Session admission and final source verification.
Complete Documents page eight retained evidence records with512-byte cells;
legacy JSON pages retain32 declarations and their original renderer rules. Captured raw windows keep at most
8 KiB of original source at UTF-8 boundaries, displayed as original JSON or
explicitly labelled continuous lowercase hex when legal DEL/C1 bytes cannot be
represented as Code text. The same original byte offsets apply; hex uses two
digits per byte and at most 16 KiB. This changes no capability, wire type,
source I/O, permission, Session or Open account. Admitted optional collections remain unknown when absent; explicit
empty collections count retained declarations only. An absent current snapshot
is unknown; explicit null and -1 preserve distinct no-current declarations.
None establishes an empty table, active files/deletes or rows. Recognized
IDs/counters follow the leaf's i32/i64 domains; opaque unknown JSON integers
retain their existing policy. Any declaration containing a parsed float is
unavailable as a parsed projection, with original raw bytes still accessible.
The leaf guide owns the 64 KiB source, syntax/semantic bounds and prior quotes.
The initial normal inventory has130 metadata members/133 descriptor slots,
8MiB aggregate source bytes and the same64KiB selected-JSON ceiling. Referenced
OCF members have their existing1MiB per-file bound. Native retained/working
ceilings remain16/32MiB under the frozen user policy. Inventory bookkeeping
also increases for JSON-only Sessions. There is no Data Preview, Query or
Generate capability. Historical private-parent real-Host and browser checks
remain distinct from completed public-main automated checks at267f430b and
main6fa21acf checks at984db983. Confined/functional native checks pass at paired
source305cd0f5; a separate third cohort at that same pair passes native400×270
presentation and normal cleanup, as recorded in the migration ledger. That JSON-only slice did not adopt the separate official core/provider.
[ADR-0212](decisions/0212-adopt-inventoried-iceberg-core-and-provider.md) now
authorizes their exact application dependency selection. Normal factory source
now invokes finite Complete metadata capture; source/C and native qualification
remain required, and ordinary row authority remains unadmitted.
Corrected automated raw verification passes all 23 listed commands with
workspace at 8dc8fbb6 and the equivalent test-only a9ec61e9 follow-up explicitly
separated. The completed 267f430b gates and f96ae523 documentation retain their
past source binding. The [scoped native record](research/iceberg-json-native-verification-20261024.md)
records real selected-member paging, all three hex themes, mutation/refusal/
restoration, Parquet regression and File/Run/FD/normal-Quit cleanup. A separate
third cohort at the same305cd0f5 pair completes the native400×270 check.
Properties remain temporarily unavailable at that size; this does not change
capabilities or complete Iceberg rows. A separate fresh37454827/main638 pair
passes confined Parquet7/Iceberg2 and scoped explicit-member/raw/Parquet/
retained-Run/same-cohort-FD/normal-Quit smoke; older full/minimum observations
retain their original305 identity.

The inventoried Iceberg core/provider source mechanism under
[ADR-0208](decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
contains a restricted checked Value normalizer and actual per-execution metadata
reader injection. This source proof adds no plugin declaration or native
capability. Its [source guide](../third_party/iceberg-rust/README.prisena.md) and
[source-bound record](research/iceberg-checked-normalization-proof-20261024.md)
separate historical compiled results from fresh main-based source 7f647ac4 on
merged #716: all 22 tests and strict/source/cohort/format/actual-artifact gates
pass with unchanged source. Normalization merged in
[#717](https://github.com/prisena/prisena/pull/717) as 752d24d5.
The separate [private Complete OCF bridge proof](research/iceberg-complete-ocf-bridge-proof-20261024.md)
retains writer representation through physical EOF and original finite-fixture
ownership. Main-based bridge source 62c497aa preserves all 13 final private
source paths. Fresh verification at 9205ed81 on this actual parent passes 40/41,
strict/source/cohort/format and actual 54/60-artifact gates with warm reuse
explicitly recorded. Independent Standards and Spec reviews at 0fb5c684 each
report 0 actionable findings; PR #718 publication remains pending.
Production constructor/cold-bootstrap admission,
original Query alias/error payment, actual source/task drain, physical/delete
admission and native P5/P6 remain required. This excluded proof adds no native
plugin, application SDK/dependency adoption or row authority.

Local read-only ORC and Avro OCF development plugins are approved scope under
[ADR-0184](decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md).
ORC and Avro inspection, bounded Preview and guarded Query are implemented. The [execution plan](FORMAT_REINTRODUCTION_PLAN.md) records acceptance
and later slices, using this same path.

The ORC adapter uses `prisena-orc` over the public protobuf declarations
of the inventoried `orc-rust =0.9.0` snapshot
([ADR-0186](decisions/0186-adopt-an-inventoried-checked-orc-reader.md)),
never its legacy unbounded reader/schema/decompressor constructors. It accepts local
unencrypted ORC v0.11/v0.12, captures the full admitted Schema and Stripe/Stream
directory and publishes Overview, Schema, Stripes, Stripe, Column and Stream
pages. Inventories use 100-row windows and deferred pages. Schema windows
hold 100 new types plus at most 31 ancestors, with each value bounded to the
Document text limit and the window's scope stated explicitly. Stream Bytes
is a live read of the Host-delivered file in
the shared 16 KiB window protocol; a retained Stream page performs no read.
The file's Revision is checked before and after Open and every Bytes read.

Opening a ROW_INDEX, BLOOM_FILTER or BLOOM_FILTER_UTF8 Stream completes its
fixed page with a live `orc.stream-detail` read. Separate entries, entry and
raw positions/bitmap pages use 100-row table windows. These pages show raw
ordinals, exact stored integers, known optional statistics fields, hash counts
and bit population counts. Positions include encoder state; they establish
no row mapping. Bloom bitmaps establish no membership, false-positive rate or
index usability. Missing and unknown-only statistics stay distinct; non-finite
numbers, large integers and unrepresentable signed fields are never silently
rounded or narrowed. Timestamp nanos require exact int32 values before Prost;
Date's sint32 fields use the full u32 ZigZag domain. Native displays preserve
stored timestamp units, without calendar/timezone interpretation.

Per index read, stored and decoded bytes are each capped at 8 MiB, protobuf
materialization and retained detail at 16 MiB each, entries at 4,096, positions
at 1,024 per entry/262,144 total, aggregate bitmap bytes at 4 MiB, statistics
strings at 16 KiB and boolean bucket values at 64. Codec windows/chunks remain
at most 8 MiB and actual source deliveries at most 64 KiB. Before any read,
the adapter validates the fixed 72 MiB sum of reader component allowances.
This is no RSS, aggregate memory or Query-pool reservation; LiveRead uses its
existing concurrency/authority gates and frozen result payload. Parsed details
are not cached in Sessions. Paging makes another bounded, revision-fenced read.
The [leaf guide](../crates/prisena-orc/README.md) states hard ceilings and the
deterministic index fixture generator.

ORC Open defaults to separate cumulative ceilings of 64 MiB for metadata
source delivery, decoded metadata, protobuf allocation admission and retained
evidence, with at most 16,384 Stripes, 4,096 schema types, 262,144 Streams,
depth 32 and 64 KiB strings/paths. The adapter further narrows retained bytes
to the frozen Session policy and current admission headroom. These are
component allowances, not an RSS or aggregate Open working-memory promise;
bounded input/output, materialization and retained evidence can coexist.
Compression chunks and ZSTD windows are capped at 8 MiB. NONE, ZLIB, SNAPPY,
LZ4 and ZSTD metadata are supported; LZO, encryption and v2 are rejected.
No row count is used as an allocation authorization. The deterministic
`test-data/orc-inspection-v1.orc` fixture is generated by
`cargo run -p prisena-orc --locked --features test-support --example generate_demo_orc -- <path>`;
the helper is test scaffolding, not a Generate capability.

The file's declared row count must be at most 9,007,199,254,740,991 so every
Stripe/Outline/Preview count remains an exact wire integer. Larger counts fail
capture with a contextual limit error, including otherwise valid zero-data
empty Struct files.

ORC rows use only the snapshot's checked synchronous reader. Open retains the
exact preflighted messages, measured tail framing and cached Arrow schema,
within the same combined Session retention account. A row-mapping refusal
leaves metadata inspectable with a contextual warning; it does not manufacture
null rows or invoke an unchecked fallback. Each Preview/Query scans the
Host-delivered descriptor afresh, in at most 64 KiB source-read quanta, with
Revision and Job fences. Preview retains incrementally: at most 100 rows,
1,024 columns, 4,096 characters per cell and the smaller of 2 MiB or the Job's
payload allowance. It stops requesting batches once retention is full.

The row policy separately bounds stored/decoded bytes to 32/64 MiB per Stream
and 128/128 MiB per Stripe, array/child values to 262,144, per-batch allocation
admission to 64 MiB, one string/binary value to 1 MiB, dictionary entries/bytes
to 65,536/16 MiB and aggregate persistent decoder/dictionary admission to
64 MiB. Scans use at most 1,024-row batches. Actual metadata narrows limits
where safe; Query reserves their conservative working bound before reader
construction and closes/drains producers before its final Revision fence.
The untightened bound is 884 MiB; tested tiny scalar/string/dictionary sources
reserve less than 64 MiB, while nested sources retain worst-case allowances.
These are component accounts, not RSS. The
[reader source guide](../third_party/orc-rust/README.prisena.md) gives the full
type/codec matrix and exact bounds: scalar, Unicode/binary, Decimal128,
Date32/nanosecond timestamps, Struct/List/Map and sparse Union; five codecs.
Ancient dates require explicit proleptic Gregorian evidence, wall-time
timestamps require a known writer timezone, and out-of-range/inexact values
fail explicitly. Index/Bloom extents remain separate from decoded evidence.

The shared OCF leaf also has an explicit `complete-records` path under
[ADR-0199](decisions/0199-admit-complete-ocf-records-through-a-neutral-guarded-path.md).
It validates the entire immutable body through the same checked reader, all
writer columns and actual EOF, under the named neutral acyclic/nullable family
and one current prior-admission control. `complete-native-deflate` separately
selects an exact audited backend/cohort; merely selecting Avro codecs grants no
Complete policy. Its source/artifact gates and finite profile are owned by
[the leaf guide](../crates/prisena-ocf/README.md). Success or owning failure must
outlive every retained raw Arrow alias; callbacks pay their own copies/domain
constructors/errors. A later official parser needs fresh admission. Current
Avro/native behavior stays on its existing path; Iceberg semantics/provider and
native table rows remain separate required work. Selected-source acceptance is
tracked in [the table plan](TABLE_FORMAT_PLUGIN_PLAN.md).

The Avro adapter retains the `prisena-avro` public surface, whose existing
framing/schema/checked-record implementation is shared through shell-free
`prisena-ocf` ([ADR-0196](decisions/0196-share-bounded-ocf-reader.md)). The neutral
module owns no source grant, Job/Session, format declaration or scheduling;
its default surface has JSON-only dependencies, with optional checked records
and the same five codec features. Avro selects every existing codec. Source
policy and per-caller Header/working admission remain explicit. It uses the
inventoried checked synchronous Arrow Avro 59.3.0 reader of
[ADR-0187](decisions/0187-adopt-an-inventoried-checked-avro-reader.md).
It accepts local OCF files only and publishes Overview, Header, Writer Schema,
Data Blocks and Data Block pages. Open captures the complete admitted Header,
writer-schema graph and Block framing/sync directory while seeking past stored
payload; its row counts are declared evidence, not decoded validity. Recursive
schemas stay inspectable but cannot supply rows. Unknown attributes and binary
Header values remain evidence. No remote source, Generator or frontend module
is added. The combined `format-development.json` selects both returning formats
beside Parquet; the default selection stays unchanged.

Open defaults cap delivered metadata/framing and retained storage at 64 MiB
each, Header at 4 MiB, metadata entries at 1,024, schema nodes at 4,096,
depth at 32, strings at 64 KiB, Blocks at 16,384, stored payload at 64 MiB
per Block, records at one million per Block and 100 million total. Session
retention and Document depth can narrow those limits. Arrow schema expansion
separately caps nodes at 4,096, depth at 32 and expanded metadata at 4 MiB,
with conservative 16× intermediate admission. Oversized or recursive row
mappings leave a metadata-only Session with a reason.

Complete row scans cap actual source bytes at 64 MiB and records at one million;
they fail rather than silently returning a prefix. Preview explicitly requests
a prefix and retains incrementally through the shared bounded Rows encoder.
Each Block caps stored/decoded bytes at 64 MiB, collection items at one million,
values at two million and individual values at 1 MiB. Accounted Arrow batch
storage is capped at 64 MiB across Blocks, with at most 1,024 rows per batch.
The null, Deflate, Snappy, Zstandard, Bzip2 and XZ codecs use checked output
and workspace limits. Header/sync fragmentation, first-error termination,
negative collection extents, Boolean/decimal/duration mappings and dense-Union
batch offsets are covered by the checked source tests. This selected contract
does not claim every Avro schema-resolution/logical-type semantic.

Query uses fresh delivered readers through SDK blocking producers, reserves
its conservative schema/codec/buffer/batch working allowance before reader
construction and drains every producer before the final Revision fence.
A small Query memory pool can refuse a nested source before I/O. Preview and
Block detail have bounded components under LiveRead admission, without a
Query-pool or aggregate RSS claim. Cancellation and source authority fence
source/CPU checkpoints and final publication. Retained pages perform no I/O.

`avro.schema` projects Header/type tables in 100-entry windows; exact writer
JSON uses canonical UTF-8 windows with distinct page IDs. `avro.blocks` pages
the captured directory and Outline, with Block ordinals as identities. A Block
page completes once through `avro.block-bytes` (`{block,detail:true}`), then
states **On disk** (actual count/length framing, stored payload and sync) and,
when compressed, **Decompressed** (measured decoded payload) independently.
Further windows use the shared 16 KiB byte protocol and minted requests;
no source offset, decoded length or record-byte mapping is invented. Decoding
failure leaves the stored evidence and a reason for unavailable decoded bytes.
Decoded views have no file-coordinate mapping and are not retained as a Session
cache. See the [leaf guide](../crates/prisena-avro/README.md) for exact limits
and deterministic fixtures.

| Owner | Owns |
| --- | --- |
| Declaration | Plugin, format and target identity, target shape, capabilities, Functions, recognition, Open presentation, entry points |
| `scripts/format-plugins.ts` | Validation of every declaration and the generated frontend facts, registration, selection constants, Generator registration, Worker factory table and each native crate's declaration |
| Build configuration | Which plugins, Query and Generate are compiled, as Vite defines and Cargo features ([Building Prisena](BUILD.md#selection)) |
| Native adapter (`plugins/formats/<id>/native`) | Parsing, bounded evidence and live reads, the Inspection Document, the Session's DataFusion table, generation |
| Plugin SDK (`prisena-plugin-sdk`) | Declared facts and the operation catalog they imply, Session retention, Document and `rows` encoding, the S3 transport (`remote`) |
| Worker runtime | Jobs, scheduling, authority gates, cancellation and drain, result transfer, the one Query executor |
| Host (`prisena-core`, `prisena-format-plugin-host`, `src-tauri`) | Description and admission, recognition, source and output authority, supervision, epochs, Job events, result delivery; engine-free (`bun run format-host:check`) |
| Workbench | Windows, Tabs, layout, one typed Document state, one Document renderer, one Arrow grid, the shared Run page |
| Frontend module (optional) | Renderers of its own `custom` block kinds, SQL defaults and completion |

Frontend modules share the Workbench's WebView. Process isolation is backend
isolation: each Worker process is confined by a Seatbelt profile
([ADR-0167](decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md)),
and the frontend is not.

## The declaration

`plugins/formats/<id>/plugin.json` is a closed `prisena-format-plugin-source-v11`
document of at most 1 MiB; unknown fields fail and the plugin directory holds
nothing else but its native crate, `native/`, its optional wire crate,
`wire/` (package `prisena-plugin-<id>-wire`), and its optional `frontend/`,
`generator/` and `i18n/` sources.

| Field | Rule |
| --- | --- |
| `schemaVersion` | `prisena-format-plugin-source-v11` |
| `id` | Lowercase kebab-case, at most 64 bytes, equal to the directory name |
| `formatId` | Lowercase alphanumeric, at most 64 bytes (`parquet`, `csv`); it prefixes Function ids and operation keys. Several plugins may share a format |
| `targetKind` | Lower-camel Inspection target (`parquetFile`). Plugins of one format declare the same target and shape; a target belongs to one format |
| `targetShape` | `file` or `directory`: whether a target, and a generated output, is one file or one directory tree |
| `capabilities` | Unique subset of `open`, `metadataPreview`, `dataPreview`, `query`, `generate`; `open` is mandatory |
| `functions` | An object from each Function id to its class, at most 128 entries in sorted order. Ids are `<formatId>.<kebab-name>` of at most 96 bytes whose snake-case form is not a Rust keyword or a `PluginSessions` method |
| `sources` | What the plugin's Open, live reads and Query may read, in this order: `localFile`, `localDirectory`, `remote`, `capturedCopy`; at least one. `capturedCopy` is a Host-captured copy of one SFTP or FTPS file, read through its delivered read-only descriptor ([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)); it requires a `file` target and excludes `native.fileReadLease`. Parquet declares this source on the paused remote branch |
| `recognition` | File: `extensions` (1–16 unique lowercase extensions, at most 24 bytes each) plus optional `magic.start`/`magic.end` (printable ASCII or lowercase hex, 1–64 bytes) and `magic.extensionless`. Directory: only `directory.markers`, 1–4 literal `{path, kind: "file" \| "directory"}` predicates, all required; see Recognition below |
| `open` | `label` and `hint` (keys of `src/i18n/en.ts`), `icon` (a Workbench icon name), `order` (unique, 0–65535), `picker` (`file`, `directory` or `tableWithMetadata`), optional `start` (`label`, `help`), optional `progress` (`label`, `detail`, `icon`): what one unit of a local Open's metadata capture is, which the Open page names that count by, such as Parquet's Row Groups |
| `frontend` | Optional `{entry, moduleExport}`: a `.ts`/`.tsx` file under the plugin's `frontend/`, named relative to the plugin directory (`frontend/parquet.ts`), that exports it |
| `generator` | `{entry, moduleExport}`: a `.ts` file under the plugin's `generator/` (`generator/parquet.ts`), present exactly when `generate` is declared; one Generator per format |
| `messages` | Optional `{entry, moduleExport}`: a `.ts` file under the plugin's `i18n/` (`i18n/en.ts`) exporting the plugin's own message catalog, merged into the application's when the plugin is selected; the declaration's own keys (`open.label` and the rest) may be in it |
| `querySettings` | Optional, requires `query`: 1–16 switches the plugin adds to the Query Engine domain, each `{key, kind: "boolean", displayName, default, label, description, note?, engineKeys}`. `key` is a lower-camel identifier the engine does not own (`memoryLimitMib`, `diskSpill`, `executorThreads`, `targetPartitions`, `batchSize`), stored as `queryEngine.<key>`; `displayName` is the English name its Query declaration states; the message keys are the application's or the plugin's own; `engineKeys` are 1–8 DataFusion configuration keys (`datafusion.execution.parquet.pushdown_filters`) the shared executor assigns the value. Plugins that declare one key declare it identically |
| `queryTableLayout` | Optional closed native layout: `dataWithMetadata` (default) or `schemaQualified` (requires `query`). The latter generates a `QueryBinding` callback and disables the engine's virtual `information_schema` before constructing the actual Query context |
| `levels` | Optional, 1–4 structural levels of the plugin's documents in palette-slot order, each `{id, icons}`: a lower-camel `id` a table column's `level` names, and 1–32 bound Workbench icons the level's pages, cards, crumbs and Outline rows name. The first level is drawn in the slot `level-1` (`--level-1`), and so on; the target's `open.icon` is the file and no level's. Across plugins an id or an icon takes one slot. Parquet declares `rowGroup`, `columnChunk` and `page`; the four table plugins declare the same three for a held data file's footer and `tableDataFile`, their table's data file, in slot 4 |
| `native.adapter` | The adapter struct at the root of the native crate `native/` (package `prisena-plugin-<id>`), whose `src/lib.rs` defines it and includes the generated `declaration.generated.rs` |
| `native.privatePayloadRevision` | Optional positive 32-bit revision, default `1`. Increase it when an incompatible private request or reply shape changes outside the plugin's wire crate. |

Capabilities and Functions agree: `open` requires `<formatId>.open` and
`<formatId>.recognize`; `dataPreview`, `query` and `generate` require
`<formatId>.preview`, `.query` and `.generate`, and those names require their
capability. Every other Function is a metadata read: it requires
`metadataPreview`, which in turn needs at least one of them.

A Function's class is how its operation runs. The capability Functions have
fixed classes: `open` is `open`, `recognize` is `control` (the Host recognizes
from the declared rules; it never runs as a Job), `preview` is `liveRead`,
`query` is `engineExecution` and `generate` is `generation`. A metadata
Function is a `retainedProjection` (no source read) or a `liveRead`.

Derived, never written in `plugin.json`: the provider identity
`prisena.plugin.<id>.v1`, each Function's operation key `<function>.v1` and
the authority it requires (an Open, live read or Query requires the declared
`sources`, a generation the output transaction, a projection or control
nothing), the Query profiles of the engine-backed Function, and the Worker
features a build enables (`plugin-<id>`, `query`, `generate`). `open.picker`
chooses the native dialog intent independently of `targetShape`: file targets
use `file`, directory targets use `directory` or `tableWithMetadata`. The latter
authorizes one explicitly chosen root plus one contained metadata file.
`targetShape` still decides the generated target shape. See
[ADR-0190](decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md).

An optional native-only `native.fileReadLease` declares an Open admission policy
for a file target whose only source is `localFile`. Its closed fields are
`mode: "sharedOfdWholeFile"`, a nonnegative safe-integer `maximumSourceBytes`,
and `absentSuffixes`: zero to four unique literal suffixes sorted by UTF-8 bytes,
each nonempty, at most 32 UTF-8 bytes and containing no NUL, `/` or `\`.
The generator emits `DeclaredFileReadLease` into the native manifest; the SDK
puts its typed policy only on Open's `OperationDeclarationV1`. Native catalog
validation additionally caps source bytes at `i64::MAX`. The policy is retained
by validated operation selection and deferred Opening routes. It introduces no
WebView request flag and no source path or FD number. The eight earlier
repository plugins omit it. DuckDB declares the exact three WAL suffixes and
16 GiB cap. Its first actual application source-admission/metadata workflow is
[verified at b99d1001](research/duckdb-metadata-native-verification-20261027.md);
rows/resource adoption remains separate. Synthetic declarations retain their
generic mechanism scope.
[ADR-0217](decisions/0217-admit-declared-standalone-file-read-leases.md) and the
[DuckDB plan](DUCKDB_PLUGIN_PLAN.md) separate implementation from native adoption.

The `csv` declaration needs no frontend module:

```json
{
  "schemaVersion": "prisena-format-plugin-source-v11",
  "id": "csv",
  "formatId": "csv",
  "targetKind": "csvFile",
  "targetShape": "file",
  "capabilities": ["open", "metadataPreview", "dataPreview", "query"],
  "functions": {
    "csv.open": "open",
    "csv.preview": "liveRead",
    "csv.query": "engineExecution",
    "csv.recognize": "control",
    "csv.schema": "retainedProjection"
  },
  "sources": ["localFile"],
  "recognition": { "extensions": [".csv", ".tsv"] },
  "open": { "label": "app.csvFile", "hint": "app.csvExtensions", "icon": "csvFile", "order": 20, "picker": "file" },
  "native": { "adapter": "CsvAdapter" }
}
```

`plugins/formats/parquet/plugin.json` shows the rest: `PAR1` magic at both
ends, an Open `start` action, an Open `progress` unit (its capture counts Row
Groups), all five capabilities, metadata Functions of both classes, local and
remote `sources`, a `frontend` entry, a `generator` entry and one Query
switch, filter pushdown.

### Generated outputs

```sh
bun run format-plugins:write   # validate and rewrite the generated outputs
bun run format-plugins:check   # validate, render to memory, fail on any difference
```

`scripts/format-plugins.ts` validates every declaration, the rules across them
(unique `open.order`, one target per format, one Generator per format) and the
facts they name: entry files exist, are not symlinks and literally export
their symbol, the native crate is the package `prisena-plugin-<id>` whose
`src/lib.rs` defines the adapter struct and includes its declaration, a wire
crate, when there is one, is the package `prisena-plugin-<id>-wire`, the
message keys and the icon name exist, and the Worker `Cargo.toml` declares
`plugin-<id>` enabling `dep:prisena-plugin-<id>`. It then renders:

| Output | Content |
| --- | --- |
| `src/formats/frontend/manifests.generated.ts` | One frozen fact object per plugin (`PLUGIN_MANIFEST_<ID>`), `PLUGIN_MANIFESTS` and the derived types `PluginManifest`, `PluginId`, `FormatId`, `TargetKind`, `TargetShape`, `FormatFunctionId` |
| `src/buildSelection.ts` | `PLUGIN_SELECTED_<ID>`, `BUILD_QUERY`, `BUILD_GENERATE`, `BUILD_GENERATOR`, `SELECTED_PLUGIN_MANIFESTS` and the built plugin ids, formats and target kinds (`BUILT_PLUGIN_IDS`, `BUILT_FORMAT_IDS`, `BUILT_TARGET_KINDS`) |
| `src/formats/frontend/plugins.generated.ts` | `BUNDLED_PLUGINS`: `defineDocumentPlugin(pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE), frontend?, generator?)` per selected plugin |
| `src/formats/generator/bundled.generated.ts` | `BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS`: one Generator contribution per format with a selected Generate plugin |
| `src/i18n/plugins.generated.ts` | `PluginMessages`, every declared plugin's keys for `MessageKey`; `PluginMessagesAreDisjoint`, which fails to compile when two catalogs (the application's included) share a key; `SELECTED_PLUGIN_MESSAGES`, the selected plugins' messages the catalog merges |
| `crates/prisena-default-worker/src/plugin_factories.generated.rs` | `COMPILED`: each plugin behind `#[cfg(feature = "plugin-<id>")]` with its native crate's `MANIFEST` and `create` |
| `crates/prisena-default-worker/src/host_tests.generated.rs` | Worker test modules and conformance drivers from declared plugins with a `native/host_tests/mod.rs` entry, gated by the corresponding plugin feature |
| `plugins/formats/<id>/native/src/declaration.generated.rs` | The plugin's manifest facts (`MANIFEST`), the trait of its declared Functions (`<Plugin>Functions`), the wrapper that serves an implementation as its operations (`<Plugin>Plugin`) and `create`, the adapter the Worker serves |

It evaluates no plugin code and reads no build configuration: selection enters
only through Vite defines and Cargo features, so the tracked outputs never
change with the selected build. Without Vite defines (Bun tests) each
format's first plugin by `open.order` is selected, with Query and Generate.
Commit the declaration with all of its outputs; never edit them by hand.

## The Worker adapter

A native crate defines `struct <adapter>` at its root with
`fn new(admission: Arc<SessionAdmission>) -> Self` and implements two traits:
the generated `<Plugin>Functions` of its declaration (`CsvFunctions`,
`ParquetFunctions`, in its `declaration.generated.rs`) and the SDK's
`PluginSessions`. The trait has one method per declared Function, named after
it (`page-introspect` is `page_introspect`), whose signature its class decides:

| Class | Method | Contract |
| --- | --- | --- |
| `open`, `liveRead`, `generation` | `fn <name>(&self, job: AdapterJob, context: JobExecutionContext) -> Result<AdapterResult, AdapterFailure>` | Decode the private request and serve the Job; return an `AdapterResult` (private bytes, an optional published Session, an optional generation envelope) or an `AdapterFailure` code and subject. A generation method exists only with the `generate` feature |
| `retainedProjection` | `fn <name>(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure>` | Answer one zero-source-I/O projection of a retained Session |
| `engineExecution` | `fn <name>(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<QueryTable, AdapterFailure>`; `Result<QueryBinding, AdapterFailure>` for `schemaQualified` | Bind one retained Session in its declared Query layout for one Query Job (below) |
| `control` | none | `recognize` is the Host's |

`AdapterResult.private_result` is an immutable `AdapterPayload`. Existing Vec
producers move their bytes with `.into()`. A producer that must retain an
original payment or another owner supplies its already paid `Arc<T>` through
`AdapterPayload::from_shared_owner`, where `T: AsRef<[u8]> + Send + Sync`.
The producer pays for constructing that Arc before allocation; the carrier's
unsizing, result retention and transfer aliases allocate no new owner control.
No owned variant exposes a naked Vec. Digesting and result/projection framing
borrow the exact bytes while retaining the same original owner. Existing bounded
wire-chunk copies keep the transport's current ownership and bounds; they are
separate copies, with no alias into the source payload. This carrier grants no
source authority, funding, working-to-retained transfer, Open seal or projection
account. Those remain the producing operation's separate obligations.

A real retained-projection callback now receives `request.memory = Some(...)`,
a source-free `RetainedProjectionContext` minted by its actual Worker runtime.
The context lends no historical Open control, Job, Query task, Session, path,
credential or read authority. A native producer uses its own allocation-free
quote and calls `reserve(bytes)` before creating its model, error, encoding or
owner controls. The original non-clone `RetainedProjectionPermit` must remain
inside the produced owning value through its last alias. A context clone grants
no additional allowance; foreign operation/Worker permits fail validation.
`RetainedProjectionControl` in the Iceberg native module adapts only this pure
memory/checkpoint vocabulary to its CompleteControl, without source I/O.

The Rust-only `JobRuntimePolicy.owned_payload_memory_bytes` and
`owned_payload_operations` defaults bound one shared pure Worker ledger to
64 MiB and 64 outstanding operations. Actual retained projections, Open response receivers and the proposed compiled-local
LiveRead result receivers share that aggregate; their nominal contexts/permits remain
distinct. Active callback concurrency
remains 4. All outstanding original leases share the same byte total, including
responses whose callbacks have returned but whose encoding/framing owners still
live. Each operation keeps one outstanding slot until its callback closes and
its last permit drops; zero-byte permits also retain that slot. Byte/slot
exhaustion refuses without evicting or refunding existing owners. The existing
generic resource report exposes `owned-payload-memory-bytes` and
`owned-payload-operations`; these count requested leases, not RSS. These
bounds are operational Rust policy, not new WebView/settings/declaration fields.

Returning or unwinding the actual callback closes its context before runtime
result validation. Further reservations fail while original permits stay
charged. Dropping an in-flight gRPC request cancels that actual call's token;
it does not abandon the blocking callback's cleanup or refund live values.
Shutdown immediately stops new reservations and waits for these callback/value
owners to drain, in addition to its existing gates. Usage/checkpoint reads do
not wake their own drain waiters. The ledger has no native/source owner
back-reference and no lock invokes adapter code or source I/O. Integer/poison
invariants fence the Worker with truthful counts; capacity refusal is a normal
error. The normal Complete Iceberg Session projector reserves from this context;
other existing adapters keep their current projection behavior. Direct legacy
unit fixtures may supply `memory: None`.
Funded native paths must refuse an absent actual context and check its stop state
before returning success. The implemented normal Iceberg Complete path still requires metadata-native
C/process/backend, ABI/closed-Worker and actual native acceptance before adoption.

An actual Open dispatch alone receives `JobExecutionContext::open_result_receiver`
(`None` for Query, LiveRead and Generate). Its distinct `OpenResultReceiver`
uses the actual dispatch's private timing-allocation identity. It is never a
projection or Query context. The callback's non-clone runtime owner closes new
receiver reservations when that actual callback returns/unwinds. Response
permits retain only the pure ledger/private operation identity/bytes, without a
Job, source, per-call cancellation token, timing or context back-reference.

The source-only [ADR-0229](decisions/0229-own-local-live-read-encoded-results.md)
implementation adds a separate `JobExecutionContext::live_read_result_receiver`
only to the actual declared LiveRead callback with a compiled local resource core.
It never lends Open receiver authority or creates a Query/second source account.
Its `frozen_bounds()` is the actual dispatched Job's result policy. Reserve
`encoded_bytes_quote(capacity)` before `writer(&context, permit, capacity)`
constructs its fixed durable Vec. Additional native model/retainer/header/encoder/Arrow scratch requests
retain their own prior original-account bill; this utility grants no new
framework exclusion. The writer implements `io::Write`,
never grows/exports its Vec, and any write refusal is sticky. Existing typed Rows
limits still govern rows/cells/batches; the sink enforces its finite byte capacity
and the frozen payload bound.

`writer.mint(&context)` moves that exact Vec and typed permit into the private
source-free `AdapterPayload`, without retaining the context/timing/cancellation,
source, Task/runtime, old Open account or P/W. Refusals keep the original permit
or opaque writer. The runtime validates nominal minted output against this actual
Job/phase before callback close. With an actual compiled-local receiver, only
that current issuer's direct nominal payload is accepted: Vec and opaque Shared
wrappers (including Arc<AdapterPayload> or a custom AsRef owner) refuse. This is
a closed outer-carrier rule, not recursive inspection of arbitrary AsRef contents.
No-local-core legacy LiveRead/Open/Query/Generate keep their existing carriers;
a direct nominal LiveRead payload still cannot borrow a different phase. Closed/canceled/shutdown calls cannot grow or mint; existing
encoded aliases retain the same pure ledger charge until their last Drop.
Source stop/drain/final Required, Arrow/model last Drop, engine join and actual
local account-zero/seal still precede terminal success. The Rows/IPC writer variants
encode directly into the prior-funded sink; legacy Vec APIs and Open/Query remain.
This source has the recorded compiler components and scoped f985 native
verification; normal table Preview/physical callbacks use Some. The passing
feature-matrix composition and pending final PR review/publication remain separate.

Iceberg `Encoded<CaptureReservation>::into_open_payload` transfers ownership of
already paid encoding without copying its bytes. Original Open W first covers
construction/validation/encoding. The helper checks the original reservation's
runtime brand, derives the receiver from that control's actual Open context,
and reserves receiver credit for the exact existing Vec capacity plus actual
new shared owner Layout before moving either owner. Only after the receiver is
inseparable from the same Vec does it drop the original encoding W payment.
Every refusal retains the original Encoded/payment, and `into_encoded()` may
recover that same owning value for a legitimate retry. `CaptureReservation::belongs_to`
is a pure allocation-identity comparison; it grants no source, credit, liveness
or seal permission. The final source fence, metadata retained audit/transfer,
drain and `CaptureRuntime::seal` are unchanged and remain required. No old Open
runtime or Job is stored in the detached response owner or retained Session.

Iceberg retained requests have one closed Rust router: the existing legacy
`{offset?, section?}` window and the typed Complete `{completeSection, offset}`
request. It reads fields directly without an intermediate JSON content tree.
Duplicate keys (including null), mixed selectors, unknown fields/variants,
foreign Functions and invalid u32 windows refuse with the existing private
request errors. Legacy sections keep their own `Section::function()` route;
Raw accepts no actual section (legacy null still means omitted). Every Complete
producer names only `iceberg.metadata`, including Snapshot/history pages.
JSON-only Sessions explicitly refuse valid Complete requests. The normal
adapter source routes Complete Sessions to their current funded projector,
including legacy schema/properties/spec/order/raw requests. Legacy source quotes
cover pre-skip key clones, full selected-declaration serialization temporaries,
model/validation and encoding; they perform no source I/O or semantic-tree clone.
The focused router/producer/normal-factory cases are covered by the recorded
compiler components; the finite ordinary local path has scoped f985 native verification.

The test-support capture probe can explicitly return an actually encoded paid
Document through unchanged publication and the real AdapterResult/framing path;
the normal generated factory source now has its own Complete metadata path.
That finite ordinary-Open path has the recorded component/App/closed-Worker
bindings and scoped f985 native verification; the feature matrix passes by
explicit source composition, while final review/publication remains pending.
Shutdown discards the runtime's own terminal results, which cannot be fetched
after shutdown admission closes. Active transfers and escaped original aliases
keep their original receiver payments until last Drop. It does not refund or
evict a value still held by another owner. Existing-session internal teardown
has separate cleanup accounting admission after shutdown begins; public Jobs,
projections and release requests still refuse. Clean shutdown waits for the
actual adapter release callback, including its owned FD/admission cleanup.

`PluginSessions` adds the methods every plugin implements beside its Functions:

| Method | Contract |
| --- | --- |
| `release_session`, `release_owner` | Drop a Session, or everything one owner holds: an Open request, a Session, a generation, or (owner kind `process`) a closing Window's whole hold on the process; called once logically, but a retried Host release can repeat `release_owner`, so it must be idempotent |
| `revoke_connection_revision` | Install a read fence for a revoked remote Connection revision before acknowledging; the default has none to install |

The generated `<Plugin>Plugin` wraps the adapter as the SDK's
`DefaultFormatAdapter` (`adapter.rs`), which the Worker serves: it derives the
contribution from the declaration and dispatches each `<function>.v1`
operation key to its method, so an adapter spells neither. A missing or
mistyped method is a compile error.

A declaration without an Engine Function also has an optional `table_provider`
method on that same generated trait. It defaults to the SDK's unsupported Query
failure, and the existing wrapper forwards to it. This internal preparation seam
adds no Function, operation, capability, profile or Host callability. A declared
Engine Function continues to use its one required declared method and the same
wrapper/Query executor; it does not use the optional hook. The Rust name
`table_provider` is reserved against declared-Function collisions. Delta's normal
ordinary Query contribution uses this same wrapper and checked binder; its
test-support contribution forwards to that same implementation. Test-only
fixture roots, inboxes, allocation observers and trusted constructor entries are
not part of the normal binder.

The SDK (`crates/prisena-plugin-sdk`) is everything a native crate builds on;
its modules are named below where they matter. An adapter keeps its retained
Sessions in a `SessionStore<S>` (`session_store.rs`), built from the
`admission` it is given, where `S` is
only what its format retains. `publish` admits the Session's retained bytes
under the Open's frozen policy and refuses an id the store already holds;
`owned` returns a Session only to the Window that opened it (a live read or
Query), `get` to any caller (a retained projection, whose owner the Host
checked); release methods are idempotent, so the adapter's methods delegate.
Legacy release returns admission immediately; optional covered publication
retains the one original bill through actual last Session cleanup (below). A Worker
process serves one adapter, so nothing routes Sessions between adapters.

CSV uses the SDK's `OpenScope` and `LiveReadScope` in `operation_scope.rs`.
The Open scope derives the Window and Session identifier from the Job,
resolves its deadline at capture start, reports progress and timing, and
publishes the completed Session under the frozen read policy. The adapter
selects the source, parses the bytes, builds the Document and sets the
per-source retention limit. After CSV validation, the scope checks
cancellation and the observed file Revision before Document construction.
For Preview, the LiveRead scope authorizes the bound source and admits
completion around the adapter's final Revision check. Retained projections
serve an existing Session without a LiveRead scope.

Parquet uses the same Open scope for the Session identity, capture start
and deadline, Document timing and publication. Its leaf capture still owns
Row Group progress, each admitted metadata read and delivered-byte counts.
After capture the adapter checks its descriptor Revision and read completion
before building the Document. Parquet's Preview, Page Detail and Bytes share
their per-range reader and final Revision check.

ORC uses the Open scope for Session identity, Document timing and
publication. Its checked reader owns capture, and the adapter checks
cancellation, Revision and the ORC deadline before publishing. Avro uses
the same scope for those Session and Document steps. Its adapter handles
OCF framing and checks read completion, Revision and its own deadline
after Document encoding.

`plugin_support::declared_contribution` turns the declaration into the
catalog contribution: one operation per Function with its class, the
authority it requires, request and response bounds, cancellation and its
execution permit. The engine-backed one names the
`settings.datafusion.<format>.v1`, `editor.datafusion.<format>.v1` and five
`evidence.datafusion.<kind>.<format>.v1` profiles. The declaration is the
only definition of Function semantics: it becomes the operation catalog that
`--describe` and the startup Hello carry.

At assembly the Worker keeps only the declared Functions whose features are
compiled (the `engineExecution` Function needs `query`, the `generation`
Function needs `generate`) and refuses a contribution that disagrees with its
declaration (`manifestMismatch`: another format or target, a missing or extra
Function) or whose catalog is inconsistent (`uncallableFunction`,
`invalidOperationCatalog` and the other catalog codes). A native crate's
further modules are its own (Parquet's `document.rs`, `support.rs`,
`source.rs`); its own features follow the Worker's (`generate`: the Worker's
`generate` feature enables `prisena-plugin-<id>?/generate`). A plugin that
reads a local file directly holds it as a `LocalSource` (`local_source.rs`):
the delivered descriptor beside its observed Revision, an Open's capture in
bounded chunks with the Job's cancellation and deadline, checked range reads,
readers with their own offsets, and `register_scan`, which makes the file the
one object of a read-only object store in the Query's own runtime so
DataFusion's file sources scan it (CSV does all of this). The
S3-compatible transport (`remote_store.rs`) is the SDK's `remote` feature,
which a plugin that reads remote sources enables on its SDK dependency (the
Parquet crate does); shared leaf crates (`prisena-parquet`, `prisena-csv`,
`prisena-capture`, `prisena-query`, `prisena-generator`) remain reusable.

Document construction shares two internal mechanisms in `document_support.rs`:
`bounded_utf8` cuts text at UTF-8 boundaries, and `BoundedJsonRows` keeps an
ordered prefix within both row-count and encoded JSON byte limits. It counts
one separator byte per row and stops at the first shortfall or serialization
refusal; the enclosing page/array allowance remains separate. These helpers do
not clean evidence, infer coverage or choose tree depth. Parquet and development
CSV retain those rules in their own adapters; this is not a new declaration or
public plugin interface.

### Bounds and authority

- The Host authorizes a canonical local file or table root, or a remote object
  under a prepared S3 Mount. For a local Open the Host opens the source itself,
  component by component without following a link, and delivers the
  descriptor ([ADR-0165](decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md));
  `local_standalone_file` returns it as
  a `LocalSourceFile` (its path is display text), and
  `open_local_table_member` opens a member below the root's descriptor, one
  normal component at a time, never through a link. The Worker enforces
  read-only access, containment and the format-native Revision. The WebView
  never submits a path, object key or byte offset.
- Confined table-root sources additionally require a source-lifetime read-only
  sandbox extension for the exact accepted root
  ([ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md)).
  The Host prepares the descriptor/token/private wire together and checks root
  device/inode around token issue. Standalone files cannot carry that token.
  The token is opaque UTF-8, nonempty, NUL-free and at most 2,048 bytes; its
  exact bytes cross the private wire unchanged, including spaces/non-ASCII.
  Shape validation grants no authority: the Worker must consume the actual
  system-issued token before installation.
  The Worker releases the handle explicitly on source release; already opened
  descriptors and another grant over the same root can remain readable.
  Per-source Job/read/publication gates still apply. Token bytes are redacted
  even in nested native protobuf Debug and never enter WebView data or settings.
- A standalone local file Revision is what the opened descriptor's `fstat` states: device,
  inode, size and modification time, not a content hash. A Session reads the
  object it opened: a file renamed over its path does not affect it, and Open
  Latest Revision opens the path again. Retained projections read no source;
  live reads and Query recheck the Revision and fail with a source failure
  (`sourceChanged`) when the object changed in place. Every read is
  positional, so the Jobs of a Session never move each other's offset.
- An Open with `localFileReadLease` accepts only the real Host-acquired
  `FileReadLease` under its exact frozen policy and selected native path; an
  ordinary `File` cannot satisfy it. File selection preserves the literal final
  basename, canonicalizes its parent and opens the leaf no-follow with an
  identity check. The Host requires a read-only regular file with nlink one,
  a nonblocking whole-file shared OFD lock and the declared byte cap. It probes
  only exact basename-plus-suffix siblings relative to its pinned parent FD,
  using no-follow `fstatat`; only ENOENT qualifies absence. Before any right is
  sent it repeats identity/negative observations under the original absolute
  Open admission deadline. The full lease/parent stays owned through the send;
  after taking the lane lock it repeats these checks before every nonblocking
  attempt and retry, also bounded by the existing two-second send limit. Known
  local checkpoint refusal commits no right and keeps the epoch; transport or
  partial-send ambiguity still retires it. Each leased prepared source holds one additional
  Host-only parent FD within the existing shared 64-right preparation quota;
  no parent or sibling authority reaches the Worker. The Worker checks the
  received regular-file/read-only kind and static cap, then observes its own
  Session Revision. Host metadata is a separate earlier observation. OFD
  ownership survives queued/received rights and issued aliases until last
  close; no explicit unlock or successful-Session deadline expiry is added.
  Open Latest prepares a fresh lease. These observations cover the selected
  parent/basename namespace, not global WAL absence, historical alias recovery
  or Complete crash recovery. Unsupported locks, multiple hard links, present
  siblings and observation errors refuse; no directory scan or path fallback
  widens authority. The DuckDB source candidate is the first declaration to enable
  this policy. Its scoped native metadata record above qualifies the observed
  application workflow, separately from row/resource acceptance.
- Table directory observations fence member discovery; they are not a table
  Revision. A format must freeze its selected Version/Snapshot, metadata/member
  witnesses and required negative observations before publication. Root moves
  either preserve the delivered object or fail under its extension; an adapter
  never switches to the replacement at the old display path.
  The confined post-issue move proof currently observes successful source
  installation followed by member refusal (`SourceChanged`); it never reads
  the replacement's bytes. This measured path differs from an unconfined
  descriptor-only traversal and does not trigger a path fallback.
- Native table discovery uses `list_local_table_directory` with an explicit
  `LocalSourceDirectory::Root` or bounded `Descendant`; it never returns a
  cursor. Hard ceilings are 16,384 raw entries (including `.` and `..`), 4 MiB
  of retained entry/name capacity, 255 UTF-8 bytes per name, 32 relative
  components and 4,096 relative-path bytes. Adapters may narrow the policy.
  Listings use independent directory offsets and bytewise name ordering,
  check a directory witness before/after, and return complete admitted evidence
  or a limit/source failure. Symlinks, special files, non-UTF-8 names and
  absolute, empty or normalized traversal spellings are refused. All member
  opens are no-follow/nonblocking and require regular files. The listing's
  checkpoint preserves its exact Job cancellation/deadline failure; source
  liveness is checked around each operation. Only `ENOENT` becomes
  `sourceTreeNotFound`; permission and I/O errors are not absence. The retained
  component allowance is not process RSS or a complete table memory bound.
- A remote reading Job asks the Host for a fresh credential through the
  Session's original binding; the Worker has no ambient credential chain.
  Vault lock blocks later acquisition only ([Credential Vault](CREDENTIAL_VAULT.md)).
- A captured copy ([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md))
  is the private `SourceAuthority` scope `captured_copy`: the ticket of the
  copy's read-only descriptor, delivered as a Submit-owned right like a local
  file's ([ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)),
  and bounded non-secret provenance. It carries no credential, pin, user
  name, local path or authority to connect.
  - Provenance: protocol (SFTP or FTPS); endpoint display
    (`sftp://host:port` or `ftps://host:port` matching the protocol, at most
    512 bytes, with no user information, path, query, fragment, backslash,
    whitespace or control character, the one rule the capture kernel's
    requests also use); location display (the endpoint display, then the
    absolute server path, at most 16,384 bytes for the path, so no local path
    validates); size; content SHA-256; the server's modification time with
    its precision; the capture's start and completion as the Host's wall clock
    read them (display only, unordered); the checks it passed; and its length
    basis (`exact`, or FTPS `streamEnd`).
  - The capture kernel refuses, before any data byte, an observation no
    provenance can state: a modified time coarser than seconds or of unknown
    precision, outside 0001–9999, or for SFTP beyond whole 32-bit seconds,
    and an SFTP size that is not exact. A sealed witness then converts
    through one mapping (`provenance_of_sealed`); its checks map many-to-one,
    and every kernel check behind a provenance check, `HandleClosed`,
    `BinaryType`, `SizeWhenOffered` and `PinnedDataChannel` included, must
    have passed.
  - Host: a copy source is formed only from a `CapturedCopyDelivery`, which
    cannot be cloned: the capture module seals it from one sealed capture's
    witness and the read-only descriptor `CapturedContent::into_delivery`
    hands over, while the copy's quota lease stays with the Session until the
    Worker's source-release acknowledgement or the epoch's end. It comes with
    a delivery fence over the retained capture authority. The Open dispatch
    checks the Open's declaration (`CapturedCopyRead`) before the twin leaves
    its slot, then the fence: a revoked or changed Connection, Revision,
    Binding or trust epoch refuses delivery and frees the copy. The twin then
    leaves once. Open Latest is refused with
    `captured-copy-recapture-required`: Copy Again captures anew. The Open
    Copy dispatch (WP12f) calls `validate_captured_copy_source` when it
    accepts the source and before it captures, and
    `captured_copy_delivery_current` at its other delivery points.
  - Worker: it refuses a copy for any operation that does not declare
    `CapturedCopyRead`, and installs only an unnamed, read-only regular file
    of exactly the stated length; the Worker binary also refuses a directory
    manifest that declares the source. `captured_copy_file` returns the
    descriptor as a `LocalSourceFile` whose path is empty, with the validated
    `CapturedCopyProvenance`; reads, the descriptor witness and release are a
    standalone local file's, and the copy's Revision is `sha256:<hex>` of its
    bytes. A delivered grant binds no remote authority: it waits for no
    credential, and no Connection revocation fences it.
  - Parquet (WP12e) captures the descriptor with its existing local reader,
    retaining the local descriptor witness while publishing the copy's
    `sha256:<hex>` Revision and remote display location. Its Document says
    **Copy · SFTP** or **Copy · FTPS**, with capture start/completion (Host wall
    clock, display only), content SHA-256, server modification time and
    precision, passed checks and length basis. The Host computes the SHA-256
    while receiving; Worker reads are bound by the local descriptor witness.
    Full source facts and caveats appear only in Overview/Properties;
    other Pages keep the access tag and one Copy Revision row, including
    their Bytes route. Preview carries identity and modification-time precision
    in its `notes`, leaving its structural `scope` unchanged, and states the
    caveats in `warnings`. Extra header bytes can change a byte-limited
    window's row boundary; local/copy row oracles compare the common
    `retainedRows` prefix and its annotations. Query Results and
    Run Evidence retain the copy's SHA-256 Revision; the Run binding profile
    and fixed, path-free Parquet scan name identify the copy protocol.
  - Every recorded check is observational. The labels state: "Proves only
    the bytes received; cannot prove the server file was unchanged during
    copying or that the copy matches its current content." Same-size rewrites
    within the stated modification-time precision, non-POSIX handle semantics
    and same-size/same-time name replacements can go undetected; no source snapshot or path containment
    is proved. No local copy path or descriptor identity enters these labels.
    The Host's Open Copy dispatch (WP12f) creates these deliveries on the
    opt-in Storage Browser path only
    ([Architecture](ARCHITECTURE.md#captured-copies-wp12)); owner native
    acceptance is pending
    ([Local Acceptance](LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending)).
    The ignored M1 remote Open measurement uses
    `ParquetOpenBudget::default()`; application Open policies are frozen and
    truncated to their Session allowance, so optional-index fallback may
    change their read count. Captured-copy Open uses the local descriptor
    path with smaller Page-header reads; M1 ratios do not measure that path.
- A Job's result allowance is the smaller of its operation's declared maximum
  and its frozen `resultPayloadMib` (default 8 MiB). Query operations declare
  the 64 MiB private-payload ceiling; every other operation declares 2 MiB.
  Every operation declares a 1 MiB request bound. Private requests are
  JSON objects; a private result is JSON unless it is a tabular frame (a
  Query Run or a `rows` window), and the fetching client names which.
- Progress is one latest snapshot (phase at most 64 ASCII bytes); failure code
  and subject are at most 96 ASCII bytes, and invalid text is replaced, not
  truncated. Optional [operation diagnostics](#operation-failures) have a
  separate 2 KiB UTF-8 bound and explicit truncation/omission.
- An Open publishes its Session only after complete capture and validation;
  a failed or canceled Open publishes nothing. The Worker admits published
  Sessions and retained bytes under each Open's frozen policy
  (`SessionStore` over `SessionAdmission`); these are Worker reports, not
  host-verified RSS.


For a fresh local table delegation, `FrozenTableInput::bind_current_source`
borrows the frozen native authority and current grant. The runtime checks
current then original liveness, exact opaque Source Reference, local form and
explicit metadata member, then device/inode from the two already-held directory
FDs. It uses the grant-owned resource accessor, drops temporary Arc aliases
within the check and repeats both live fences; stale authority clones cannot
retain released grant descriptors. No display path is opened/statted/resolved,
no member is read and no descriptor, grant or Query account is created. A new
directory at the old label is refused; a fresh grant for the same held directory
survives rename when its exact form/reference/metadata member also agree.
Synthetic access refuses native binding. Both test-support native observers
forward this same matcher. The listing-only helper keeps its original meaning;
`capture_with_native_access_observer` also retains its existing check/open
observations from #775. Neither stores a new Query/read owner or grants source
rights. Original Job/account/task and Session/window ownership, source drain
and final Required namespace/member revision fences remain separate duties.
The selected Paimon cohort has [source-bound shared component results](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures)
at `30bb6e41` / `46c138f4`. These do not activate an adapter, Some profile, Rows or factory or
qualify native adoption.

### Covered Session publication

[ADR-0203](decisions/0203-retain-original-session-admission-through-source-cleanup.md)
adds `SessionStore<CoveredSession<S>>` beside legacy publication. Delta uses it
for its existing metadata-only Session; it adds no row capability. One plain
Owned record and unique private token retain the original SessionAdmission
bill. One covered Arc owns S before its token, so metadata/FD cleanup precedes
refund. Arc clones extend that same bill; the counter map holds no S/store.
Public legacy release cannot refund an Owned record. Source revocation remains
the runtime's immediate independent gate, even while held FDs remain paid.

The native Open first pays/constructs S under its original capture. SDK
`prepare_covered` prepays the checked single-Arc wrapper/header/padding and
three Session-id String capacities plus Window capacity from that same unsealed
CaptureRuntime, before construction. It makes exactly one original global
reservation and returns an unpublished move-only owner. The caller independently
remeasures `publication.session()`, combines actual bookkeeping through
`publication.retained_audit`, drops construction working owners, seals the
original full account and runs final current Job/source gates. `publish_covered`
requires that exact original sealed full audit and ledger/record identity, then
moves prepared ownership; it creates no new String/Arc or reservation. A
temporary clone of the same capture control exists only in publication, never
in the final Session/token. Native audits remove their old Arc-header term to
avoid counting two headers.

Removal deletes lookup first and drops original paid keys before a final
covered S/token outside the store lock. Explicit whole-store Drop gives that
order without relying on private BTree destruction. Source-capable queued tasks
retain the actual covered Arc before scheduling and through reader cleanup;
an identity-only scope or naked input Arc is insufficient. Original Host File/
Run references remain unchanged. Admission-ledger poison stays charged rather
than clearing unknown state; actual store destruction can still drop known
values outside its lock. S/FD cleanup is distinct from the token's own logical
destruction epilogue, physical allocator release and RSS.

All new owned String payloads/wrapper storage join the original source account.
Existing SDK BTree node/split storage, bounded cleanup copies and shared native
framework bootstrap retain their existing bookkeeping boundary; insertion is
not claimed allocation-free. Failure preserves original capture/admission
causes. Consuming payment-commit failure can roll back temporary capture credit
before publication drops only after original liveness has irreversibly failed;
no continuing constructor may reuse it, and the global Owned bill stays held.
Safe output Bytes/Arrow/error aliases have independent original P/W payment;
they do not retain a readable Session just to retain values. Table provider/
Preview integration must compose this hold with its current-Job/source and
terminal account fences.

### Query is a runtime service

[ADR-0202](decisions/0202-prepare-one-actual-query-context-before-provider-binding.md)
prepares the one actual Query runtime, SessionContext and retained TaskContext
before synchronous provider binding, from frozen settings and the actual Job
account. `QueryTableRequest<'_>` lends `task_context` and `query_runtime` on the
existing blocking adapter caller, outside a running Query async future. The
`task_context` field borrows the actual retained `Arc<TaskContext>`, allowing a
Weak allocation identity without constructing a replacement Task or retaining a
strong Task/runtime back-reference. Native
preparation uses these resources; the same Session registers tables/plans SQL
and the exact retained TaskContext Arc drains the plan. Providers retain only
admitted values/Weak identity, not strong context/runtime back-references.
The request borrows `&Arc<TaskContext>` directly from that existing retained
Arc, allowing binding to derive an allocation-specific Weak without creating
or cloning a Task. Existing resource-only consumers borrow its Task through
Deref; no new execution context, executor or source authority is introduced.
`query_job` optionally borrows the current ordinary Query Job's IDs, original
account, context and Task. The Worker verifies the concrete QueryMemoryPool
uses that same ledger/account before lending it; native funded constructors
refuse absence, retired/foreign accounts, changed Task/context and mismatched
Session/window/source. It is not a LocalLiveRead handle or a credential, and
creates no new account. Existing adapters may ignore the optional witness.

The canonical [ADR-0222](https://github.com/prisena/prisena/blob/15c40d08269d2a141cb38794db149a01b486b794/docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
value hold is `prisena_query::RetainedValueOwner`, re-exported by the SDK.
`QueryTableGuard::retained_value_owner` clones an existing original paid value
allocation before SQL/planning. It supplies no new storage credit or source
permission and must not retain the active source/guard, provider/plan, Job/Task
or runtime. Delta erases its existing `SchemaResultOwner` Arc; Iceberg erases its
existing `SchemaEscrow` Arc, without allocating a new wrapper. Forwarding guards
forward this same optional hold. Guards needing no original value hold default
to None; the Delta/Iceberg funded bindings in this migration supply Some.

`prepare_datafusion_run_with_value_owner` groups the DataFrame before its value
hold for unpolled-future Drop and passes a clone to
`RowRetainer::with_value_owner` before schema measurement. `RetainedRows` drops
schema/batches before that hold on empty, trim, error and encoding paths. There
is no late settlement getter or second `ResultRows` transport owner. Bare Arrow
aliases extracted outside the retainer still need their original buffer/owner
coverage. Source stop, actual join/final Required and value last-Drop remain
separate; all values and original leases end before account-zero/terminal.

`RetainedRows::encode_to<W: Write>(W)` returns its completed sink. The native
Rows helper passes a mutable borrow of the independently paid fixed LiveRead
writer and maps that returned borrow to unit; it never moves source P/W into
the final encoded payload. The previous borrowed `write_ipc_stream` helper is a
thin compatibility entry over that one canonical implementation and creates no
copy or payment. This integration is a source-only candidate; all new Rust and
combined/native gates remain unrun. Accepted ADR-0222 alone does not qualify the
ordinary table profiles or the proposed ADR-0229 receiver.

The shared owner/Task/unwind implementation and all20 #772 regressions are now
incorporated by main `af712b46` (#738). #836 preserves the records and #772 is
closed as superseded; its evidence remains the historical
[component](research/query-retained-value-ownership-verification-20261026.md) and
[7393 application/native](research/query-retained-value-native-verification-20261027.md)
records. That existing-None acceptance keeps its original source/artifacts and
does not qualify the new Delta/Iceberg Some bindings, sink additions or Hudi rows.

`QueryTableGuard::request_stop` synchronously closes new work/wakes checkpoints
on every outcome; it is idempotent, nonblocking and normally allocation-free.
Wrappers forward it. Returned tables have a stop-on-Drop owner, with explicit
stop before error/cancel/panic runtime shutdown and settlement. Settlement first
moves the source table into a local hold, then the planned attempt; on unwind,
the attempt's values/context drop before the source hold's original payment,
including a panic in the first stop request. Pre-return
binding owns its admitted stop-on-Drop attempt and transfers it only on success.
Stop neither joins queued/running work nor consumes successful final verification;
the actual runtime still joins. ORC/Avro forward to SourceDrain, whose awaited
final validation reports drain errors. Bounded encoding must drop the last
paid value/error aliases before original account-zero/terminal publication.
Covered publication supplies the original retention mechanism; actual table
provider tasks must hold it through cleanup. A table Preview resource policy
and provider adoption remain separate required integration work.

[ADR-0222](decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
adds an opt-in value-only handoff: `QueryTableGuard::retained_value_owner` returns
an already-admitted `RetainedValueOwner`, erased from the original Arc without a
new allocation or allowance. Native guards can import that same type through
`prisena_plugin_sdk::adapter::RetainedValueOwner`; this is a re-export, not a
second owner or hook. Wrappers forward it. The Worker acquires it before
SQL/planning; Query preparation retains it through errors and transfers a clone
into the row retainer before schema measurement. `RetainedRows` keeps it through
batch clone/slice, trim-to-empty, typed empty schema and final IPC encoding or
encoding failure; schema/batches drop before that payment. Public bare
schema/batch extraction does not transfer this hold. Actual source stop/drain,
Required final verification and original account-zero/terminal order are unchanged.
The hold contains only independently admitted payment/schema/value state, never a
source, guard, Session, TaskContext, old Job/Open runtime or read-capable store.
It does not attach original W to arbitrary escaped bare Arrow/SchemaRef aliases;
future readers still need that separate last-buffer-alias bridge, complete
allocation/control/error admission and actual closed-source qualification. This
shared prerequisite grants no application table-provider, Preview or row authority.
Its [component verification record](research/query-retained-value-ownership-verification-20261026.md)
retains original focused-source labels. The later [application/native record](research/query-retained-value-native-verification-20261027.md)
qualifies combined source `7393e45b` and existing production None behavior,
including Parquet Query/Run and Hudi active metadata. Native Some/provider
adoption, original physical W and Hudi rows remain separate.

A plugin that declares Query writes no Query handler. Its legacy `query` method
(behind the runtime's `table_provider`) returns a `QueryTable`: the DataFusion provider, the
Session's source Revision (restated by the Run), the bound table profile and a
`QueryTableGuard` that validates the Revision after execution and explains an
engine failure by the source failure it recorded (`UnguardedTable` for
retained rows). The shared executor (`query_engine.rs`) decodes the closed
`{sql, captureProfile}` request — the Run Input the Workbench froze at
submission, whose `captureProfile.runtimeMetrics` is `collect` or `off`
(ADR-0180) — applies the frozen engine settings (the engine's own five,
then the plugin's declared `querySettings`, each by assigning its
`engineKeys`), registers the provider as
`data`, plans under the read-only guard (one statement; no DDL, DML or `SET`),
executes and fully drains one physical plan with cancellation, keeps terminal
metrics from that exact plan (with `off`, none: the Executed phase is drawn and
displayed without runtime metrics and no spill observation reads them), and
encodes the Run frame within the Job's row, cell and byte bounds.

A synchronous format reader can use SDK `blocking_source::blocking_source_table`
or `blocking_source::blocking_batch_source` for a direct batch stream. The
latter's `execute` uses the actual execution `TaskContext`, including its Query
memory pool and frozen batch size; it creates no replacement Session or runtime.
Each physical execution reserves its declared working allowance before creating
a fresh source iterator on a blocking worker. The direct batch factory receives
`(batch_size, checkpoint, SourceWorkingOwner)`; the table wrapper preserves its
existing two-argument factory. The opaque owner retains the same prior
memory-pool reservation. Cloning it extends that charge's lifetime and grants
no extra source authority or allocation capacity.

The queue holds one batch; the producer checks both its consumer and the
plugin's Job/source checkpoint between bounded work units. Iteration stops
after the first error. The stream and producer hold working admission until
their resources drain, including SQL LIMIT and canceled consumers. A checked
reader returning a bare `RecordBatch` must separately retain its covering batch
lease and, when needed, `SourceWorkingOwner` until the returned arrays and all
downstream clones actually quiesce. EOF does not release that obligation. All
overlapping source allocations must fit the original declared allowance; caller
adaptations and lease containers also need admission. These owners belong to
the current Query, never the Inspection Session.

The returned `SourceDrain` closes registration and waits for every scheduled
or running producer's actual Drop. A plugin using either helper must await it
in its `QueryTableGuard` before the final source Revision fence; retaining
the physical plan alone does not establish that its reader has stopped.
Producer drain does not establish that downstream consumers released their
arrays or their separate leases. The owned Parquet helper's finite profile and
the P4b excluded FileSource proof are described in its
[guide](../crates/prisena-parquet-admission/README.md#owned-captured-source-reader-p4b-excluded-proof);
these SDK interfaces grant no application Delta row, range-read or large-table
admission.

The SDK also exposes opt-in `funded_blocking_batch_source` and
`query_funding::{QueryPlanningOwner, QueryWorkingOwner, PlanningLease, WorkingLease}`
([ADR-0198](decisions/0198-fund-current-query-source-planning-and-execution.md)).
A current Query first admits actual planning P before metadata construction;
its read context must share that one P. Each execution admits its own W on the
actual execution pool. W retains P, and all clones share one fixed atomic
subdivision per original prepayment. The pool counts P+sum(live W); no clone
creates another allowance. Move-only leases keep their original owners through
last Bytes/array/error alias release. Source declaration/drain and per-execution
SDK controls are prepaid before construction, including the selected native
lock and real channel block storage. A retained checkpoint/error keeps the
same charge. SourceDrain remains a producer fence, not consumer quiescence.

The local DuckDB exception in ADR-0218 applies only to its exact native C++
configuration/catalog/decoder/execution/error/chunk boundary. The helper still
funds actual managed Rust marshalling, copied Arrow buffers/arrays/fields/timezone
controls and errors, SDK task/channel/drain controls and surviving raw aliases
from original P/W. Native ownership is not native admission; a buffer-manager
setting is not a Query debit. Opaque framework container/Arc-shell epilogue
limits retain their already documented scope, excluding controlled source value
payloads. Source quiescence, complete retained-owner Drop and actual Job zero
remain separate fences. No other caller or source receives this exception.

The pure SDK `funded_source_declaration_bytes<F>()` quotes the exact factory
capture type without constructing or invoking it; the original planning P must
cover declaration/drain storage before construction. Its public result retains
allocation-free `FundingError` refusals. Quote and actual reservation share the
same pure layout components; framework-error conversion stays at the funded
execution boundary. The existing pure
`QueryPlanningOwner::control_bytes()` getter is unchanged and grants no credit.
A private locked-source selector admits `(Notify, Semaphore)` requested sizes
`(40, 48)` with 64 native bytes per selected lock, or `(32, 40)` with 0; unknown
shapes refuse Platform. Drain/read controls pay their original 64-byte native
std lock plus two selected Notify locks; channel controls pay their two selected
native locks. Existing macOS 64-bit, native-Mutex, message-alignment and channel-
block gates remain. These are selected-source Layout terms, not a general ABI
or RSS bound. Both actual Tokio feature/artifact units and exact/one-less
SDK control allocator witnesses pass at their recorded repaired sources;
[verification](research/delta-provider-dependency-adoption-verification-20261024.md)
keeps those units separate from later standard/Complete/core checks and fresh
existing-caller/table-metadata native compatibility at46d4f28a. The actual release
SDK features are `[remote]`; its feature identity is not a native allocator/Layout
measurement, and the earlier `[]`/`[test-support]` witnesses retain their test-unit
scope. Final review/publication are tracked in [#724](https://github.com/prisena/prisena/pull/724).
Original P/W and last-alias ownership are unchanged
(ADR-0209/0211); these component results supply no total provider budget or rows.

The source-only `query_funding::QueryEncodingScope` is a separate one-use
output-encoding W entrance: a native ordinary/Local witness first authenticates
the real Job/Task/source, then `bind(original_P, &actual_Task_Arc, derived_W)`
validates original resources and records that exact Task allocation. `enter`
requires the same P and exact Task and consumes its attempt even on refusal.
It reuses the same actual pool/account W admission with zero source-driver bytes;
it adds no producer, runtime, thread, account or authority. Old P remains a
resource-only identity contract. All W leases still keep their original P.

The companion `rows_frame_funding::flat_rows_frame_quote(&schema, &RowsWindow)`
borrows the actual flat schema/metadata and <=100-row window; its derived W
includes SDK controls and the named existing retainer, UTF8/Binary truncation,
header, IPC/FlatBuffers and temporary error requests. UTF8 uses up to four bytes
per character; Binary retains the original byte rule. A window's scope and
annotations, with their targets, are priced by their actual lengths and counts
within the model's caps, in a shared `rows_annotation_funding` module that the
nested quote uses too. The header rebuilds each kept target's request entry by
entry, so it never copies spare map capacity no quote can see. An unavailable
record still refuses. The funded direct encoder
reserves that source sum before asking its iterator for a batch, and drops its
temporary Arrow/model/encoding values before refund on return or unwind. Final
bytes require the independent actual LiveRead result receiver; they carry no
source P/W. Native input/source buffers, stop/drain/final Required and work before
this entrance keep their separate original payments. This closed <=16-column
encoder source implementation and its tests are uncompiled/unrun; it supplies no
normal plugin capability, whole P/W, allocator/cohort or native qualification.

The additive `funded_task_table_blocking_batch_source` passes its four-argument
factory `(batch_size, checkpoint, original_W, &actual_TaskContext_Arc)` only
inside the actual funded blocking execution. Its pure
`funded_task_source_declaration_bytes<F>()` uses that concrete factory's Layout.
The pure `funded_source_execution_control_bytes()` quotes the same actual
SDK driver plus fixed W controls used by admission, returning typed
`FundingError` before any registration. Native W bills add their separately
proved decoder/alias/error storage; this getter supplies no total W policy.
The one producer keeps the actual Arc while queued/running and drops it before
its working owner and source registrations. Driver controls use the actual
`SourceProducer` Layout, including this hold; no fixed extra scratch amount is
substituted. Existing Fn3/legacy factories keep their interfaces. Native code
may bind a Weak exact-task identity per execution, but must still validate
Session/Job/source compatibility; neither task nor old scope enters a retained
Session. New tests cover exact P/W and one-less refusal, real Arc forwarding and
queued cleanup. The unchanged SDK source passes 133 standalone units at
`c387b85a` and 135 units in the actual five-format Worker graph at `a39b1b22`;
the compiled Tokio units respectively exclude/include `parking_lot`. These are
scoped execution-interface results. Full source/allocator/native qualification
and each format’s complete P/W and row admission remain required.

Funding validates only Weak runtime/pool/exact immutable-options identity.
Different Session IDs sharing those resources are not distinguished; the
separate official Delta Session/execution contract remains required. There is
no strong runtime/store/cache/output-registry back-reference in these owners.
Legacy factories receive no new subdivision. The funded driver's owned-control
profile is checked for the pinned macOS64 cohort. Ordinary opaque DF/Tokio task/
JoinSet/stream/tracer and global scheduler/thread bookkeeping remains the engine's
runtime responsibility, outside this source/RSS account. Source/Arrow/error
payloads still require real covering leases. Pool registration and admission
errors have existing framework bootstrap costs; a refused admission does not
mean zero global allocations. The funding primitive adds no held-member read authority,
classified I/O, checked metadata/DV engine or native Delta/Iceberg rows.

This source subdivision does not acquire the central Query service's SQL parser,
ordinary Analyzer/optimizer or Run-evidence allocations merely because they
reference a native table. Those retain their existing engine ownership and
checks. Native source/schema/value/error payloads and explicit source controls
remain covered by original P/W through their last aliases. This includes
format-specific future boxes, factory captures and adapter wrappers owning
source work or payloads; opaque engine/runtime treatment does not exempt them.
The historical
fixed-Preview `logical_quote` experiment does not supply a production P quote or
add its nine whole-logical diagnostic families to this source-account contract;
see the [current scope mapping](TABLE_FORMAT_PLUGIN_PLAN.md#source-account-scope-clarified-2026-10-26).
A plugin still receives no SQL: it admits original P while binding its provider
from the borrowed actual Task, before source constructors, and fresh execution W
comes from the actual source factory.

The optional `local_table::query_reads` primitive
([ADR-0200](decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md))
uses that same original P/W through one shared held-descriptor loop. It borrows
the original covered input and current Job per read; the scope stores input
identity, not naked input ownership or an Open Job/deadline. Metadata/Data/total
requested/delivered counters are shared across view clones, separately from
last-alias buffer/error memory. Planning accepts Metadata; an actual execution
view also requires W from the same original P. Callback storage/error controls
are prepaid before construction, and returned Bytes retain their original lease.
Full Session/source binding and funded native table-provider adoption remain
required in [the table plan](TABLE_FORMAT_PLUGIN_PLAN.md). The optional
Required verification/activity layer below is a separate SDK mechanism.

For a current table Query delegation, `FrozenTableInput::bind_current_source`
borrows the original native authority and the fresh grant. The runtime first
checks current liveness, then exact opaque Source Reference, local form and
selected metadata, and compares device/inode from both already-held root FDs.
It opens no display path/member and creates no descriptor or grant; a renamed
path that now names a different directory is refused. Synthetic access grants
no native binding; the native-listing observer forwards the same matcher.
Actual current Query account/task, Session/window ownership, Job gates and final
Required revisions remain independent. The matcher supplies no table-factory
or row capability by itself. `native_table_root_label` only borrows the original
native grant's provenance label for pure URL geometry; it clones no path/grant,
opens no member and supplies no read authority. Synthetic inputs return None.

[ADR-0201](decisions/0201-fence-query-table-source-activity-before-final-verification.md)
adds `verify_required` on original P and the same private verifier as legacy
capture. Every original input has one inline CAS verification slot; independent
Query scopes and legacy calls cannot multiply its four-temporary-FD headroom.
Busy refuses before another listing. A bounded whole listing/member witness
pair is one current-Job dispatched request: attempt before it, completion gates
inside/after it, including after stop. No per-syscall expiry or payload-byte
count is invented. Original typed errors retain their prepaid overlap.
`required_verification_attempt_bytes` borrows the original sealed input and
prices one sequential Required attempt: its existing first-error grant plus
the largest original Required directory-listing/scratch grant. Discovery-only
namespaces contribute no published verification listing. This excludes read
controls, concurrent attempts, prior independently retained failures and Bytes;
callers pay those separately. It creates no source/Job/admission authority.


Move-only activity registers before scheduling and drops after actual queued/
running cleanup. `funded_table_blocking_batch_source` registers in real execute
before the existing blocking queue; its declaration holds no active guard.
Idempotent synchronous `QueryTableReads::request_close` and
`SourceDrain::request_close` stop/wake before error/panic/runtime cleanup; they
join nothing. The unique close/wait/final path waits actual activity exits and
settled tickets, refuses faults/original failures, then verifies Required input
with the current Job. Escaped views cannot start late work. Success evidence
contains identity/observations, no read-capable scope or bare input.

Safe original buffer/error aliases may remain paid after source quiescence;
the actual Job still requires all Query registrations/reservations zero before
adapter return/terminal. Retain covering original Session/Open admission through
all read-capable holds, not a naked Arc of input. Covered publication above
supplies the optional original admission hold. Complete metadata/DV/provider
admission, Preview resource policy and table rows remain required. These primitives and
native mechanism probes select no new production ceiling or row capability.

The shared executor uses the leaf's preparation/drain interface: preparation
returns a `PlannedRun` holding the actual root and the first three plan
artifacts; its single drain attempt borrows the owner and only drains. A
consumed attempt cannot be retried. Planning that fails or is canceled leaves
no owner and no Capture Outcome. However the drain ends — success, execution
failure, cancel or panic — the owner leaves the Query runtime and the Worker
settles it outside the runtime (ADR-0180 decisions 10–12,
`prisena-query::terminal_capture`):

1. The Run's state is decided first. Its Results stand once the drain
   completed and the source Revision was confirmed; a cancel before that
   cancels the Run.
2. With `collect`, the terminal barrier: the Query runtime is shut down on a
   thread of its own, which drops every task the execution spawned (their
   cleanup writes run) and joins its workers and blocking work. The capture
   waits for that until the bound passes — 2 s after the root stream ended,
   and never more than half the Job's cancel drain.
3. The owner draws the Executed phase and takes the inventory of its metric
   handles with the plan alive, so membership is final, then releases the
   plan, its context and its providers; only then are values frozen.
4. The Capture Outcome follows: `complete` for a succeeded Run past a proven
   barrier, `incomplete` (producers still running) when the bound passed
   first, `partial` for a canceled or failed Run, `notKept` when the
   frozen `runMetricsMib` is exceeded, freezing fails, or the reader
   canceled a succeeded Run while it was being kept, and `notCollected`
   with `off`. An ended Run's capture also stops at three quarters of the
   cancel drain. A panic in an operator's metrics or display is `notKept`,
   never a Run failure.

A cancel after step 1 stops only the capture, wherever it lands until the
capture is kept: during the barrier, during the wait for the runtime's last
cleanup once the bound passed (which can outlast it), or while the capture
is frozen and its segment written. The Run stays Succeeded with its Results
and plan phases, and its capture is `notKept` (canceled while keeping). A
succeeded Run keeps its capture at one Worker-local claim that the reader's
cancel races (`JobExecutionContext::keep_run_capture`), as a Generation's
publication races its cancel. Every succeeded Run takes that claim once its
segment is sealed or found absent, whether its capture kept metrics, kept
none or collected none, so a late cancel is answered alike: one that
arrives after the claim has nothing left to stop and is answered
`AlreadyApplied` (`kept`), the Run succeeding as it was kept and the WebView
reading the cancel as too late. The runtime keeps a Query Succeeded when the reader's own cancel
arrived after its adapter had its Results (closing the owner, revocation and
shutdown still cancel it). With `off` nothing traverses or freezes runtime
metrics and the Query runtime is dropped after the plan and providers, as
before. The runtime's shutdown is always joined before the adapter returns.

Every started Run then writes its Run Evidence segment through its Job
context's writer (ADR-0181 decision 3, held to its bounds by
[ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)), a
succeeded Run's after its Results frame is encoded: the head, the plan phases
it keeps as operator graph v2 (`prisena-query::segment_plan`; the Executed
phase's nodes name the operator instances they draw), the operator,
observation and summary records its capture kept, and the end record with the
counts. The writer seals a segment whole or not at all. The frozen
`runMetricsMib` bounds the head, metric section and end; the freeze leaves
room for the head and end. The plan phases are held together to 16 MiB
besides each phase's own limits: each is kept in the executor's order while
it fits, one that would pass the bound is not kept, and a later one that fits
still is. The Worker's staged evidence (`stagedEvidenceMib`) counts every
byte of every pending segment — head, plan phases, metric section and end —
and no segment is staged past it: when it cannot admit the metric section
beside the plan phases, the capture is `notKept` (exceeds budget,
`stagedEvidence`, never a subset) and the segment holds the plan phases
alone, naming no instance; when it cannot admit every phase either, each is
kept in order while it fits; and when it admits not even the head and the
end, the Run has no segment. The pool stays at least 16 MiB above the per-Run
budget (`runMetricsMib + 16 ≤ stagedEvidenceMib`), so an empty pool always
holds a Run at its full budget beside its plan phases, unless the pool was
lowered after the Run's Job froze that budget. Evidence never decides a Run's
state: each phase not kept is named in the envelope's
`evidenceSegment.planPhasesNotKept` with the bound it did not fit
(`planPhases`, 16 MiB, or `stagedEvidence` and its limit); the Results'
coverage counts it among the Run's phases (`totalPlanArtifacts`) but not
among those kept (`retainedPlanArtifacts`); and a Run that kept no phase
states its plan evidence kinds `notRetained` (`planPhasesNotKept`). A
succeeded Run stages the segment beside its Results, or — with none — states
it absent (no byte, no chunk); a failed or canceled one stages it with an
envelope that has no `resultCoverage`, as an evidence-only result, or with
none ends with its failure alone. The Run envelope
(`prisena-query-run-envelope-v3`) states the Capture Outcome (`capture`) and
the segment's byte length, chunk count and record counts (`evidenceSegment`);
Metrics and Profile are available exactly when the capture keeps
observations. The Results frame (`prisena-query-run-result-v3`) carries no
plan evidence: the WebView reads every plan phase and metric of a Run from
its segment, a failed or canceled Run's evidence-only result included
([Results and acknowledgement](#results-and-acknowledgement)).

Each Query owns a Tokio runtime for the complete adapter execute call.
`queryEngine.executorThreads` is frozen in its settings profile
(`settings.datafusion.<format>.v2`) and Run: 1 preserves the current-thread
builder; 2–16 creates that many async worker threads. The calling thread is
additional, as are nested blocking tasks (the existing maximum of 512 per
runtime) and result finalization on the main runtime. Dropping the Query
runtime waits for workers and blocking tasks before returning on every exit,
so capacity and terminal events still follow drain; a collected Run's
barrier drops it on a thread of its own and joins that thread before the
adapter returns, so there is no background shutdown either. `targetPartitions` separately configures DataFusion's partitions;
0 keeps its CPU-count default, even on the current-thread executor. Neither
setting is a process CPU or thread budget.

A `QueryTable` may also carry `metadata`: at most 16 more tables, registered
beside `data` in the order given, each a `MetadataTable` of a name and a
provider. A name is a lowercase SQL identifier (`[a-z][a-z0-9_]*`, at most 64
bytes) other than `data`, listed once; otherwise the executor refuses the
Query with `queryTableInvalid` before planning. These tables hold what the
Session retained and read no source: the SDK's `RetainedTable` takes a schema
and a closure, builds its one batch only when a plan scans the table, and
reads it in slices of the Query's batch size. `RetainedTable::projected`
builds only the columns the scan projects, in its order; a projection of no
column keeps the table's row count, so a `COUNT(*)` is still answered from
it. `RetainedTable::new` builds every column and lets the plan project them.
Both plan a `MemorySourceConfig`: nothing is streamed, cached across scans
or filtered and limited at the table. The Job's source binding and
the guard's final Revision check are unchanged, so a statement that reads
only metadata still fails when the file changed after Open. Parquet registers
`row_groups`, `column_chunks` and `pages` (`prisena_parquet::metadata_tables`),
each built column by column for the scan's projection:
one row per retained Row Group, Column Chunk and Page, with the readings the
Inspection pages state under SQL names, and `NULL` where the footer or a Page
header declares none. A plugin states the same tables at Open with
`document_support::query_tables(&tables)` in `DocumentOverviewV1::query_tables`:
each name with its columns, as `query_columns` names `data`'s. The Run header's
`tables` names the Session tables the statement's plan read, subqueries
included: `data` first, then the others in registration order. A read of
`information_schema` alone names none. Planning refusals fail `queryPlanningFailed`,
engine failures `queryExecutionFailed` or the recorded source failure. Typed
SQL-parser and schema planning errors may include the bounded public detail
described below; other engine failures retain their fixed code. Plugins never
see SQL and define no Run type.

A table plugin whose Query is funded from original P/W (ADR-0198,
ADR-0200–0203) never registers a `RetainedTable`: its batch would be the one
unpaid payload in the Query. It uses `prisena_plugin_sdk::metadata_table`
instead (ADR-0234):
- The plugin lends its retained rows through `RetainedRows`: fixed
  `MetadataColumn`s (a SQL name; `Utf8`, `UInt64`, `Int64`, `Boolean` or
  `TimestampMillis` in UTC; nullability) and `MetadataCell`s borrowed in
  place. A cell of another type, or `NULL` in a column that is not nullable,
  refuses the scan.
- `funded_metadata_table(name, rows, &planning)` makes the provider on the
  Query's original P after the binder admits it, paying the provider and its
  schema first (`funded_metadata_table_bytes`). The schema's hold,
  `FundedMetadataTable::values`, joins `data`'s through `combined_value_owner`,
  and the guard returns that one owner from `retained_value_owner`, so a result
  can keep the schema through Results encoding (ADR-0222).
- A scan prices its whole batch exactly before it builds anything: every
  buffer's storage, its custom owner and Arrow's buffer control, the arrays,
  the column and slice vectors, and the copied projection. It reserves that
  from the same P, then builds every column. Each buffer owns the payment, so
  the batch stays paid until its last alias drops, wherever that alias lives.
  A scan that P cannot cover fails with the funding refusal and builds
  nothing. DataFusion applies the projection; its plan bookkeeping stays its
  own framework boundary.
- Open states the same tables with `metadata_table::describe`, at the price
  `describe_bytes` names.

Delta registers `files`, `tombstones` and `history` this way beside an
admitted `data`: one row per active Add, Remove tombstone and captured JSON
commit, with the readings the Files, Tombstones and History pages state.
Paimon registers `snapshots`, `schemas`, `manifests` and `files`: the
selected Snapshot, each captured schema, each manifest-list record and each
active data-file declaration. Hudi registers `timeline`, `properties` and
`files`: each active timeline member, each `hoodie.properties` occurrence and
each held base (or MOR log) file; a timeline row re-reads its name's
declaration without allocating. A Session with refused rows has no Query and
states none.

A binder whose P is a policy ceiling, like Delta's, pays the tables from its
headroom. A binder whose P is exact or composed, like Paimon's and Hudi's,
adds the tables' bill before admitting it: `funded_metadata_table_bytes` for each table,
`metadata_scan_bytes` times the scans it admits (Paimon admits four of each
table at the Query's batch size), `combined_value_owner_bytes`, and the
guard that returns the combined owner. Hudi's Open also states `data`'s
column hints from its declared schema when the `_hoodie_` meta columns are
stored: those five, then the declared top-level fields.

A table plugin's landing Rows block names the columns its whole-table
Preview reads, before the read, as Parquet's names its file's top-level
columns: Delta's top-level fields, Paimon's bound columns and Hudi's stated
`data` columns, each kind a number, a boolean or text by its declared type
(`document_support::columns_hint`, `hint_kind`). A name that could not be a
label, or that repeats, leaves the block with no hint rather than a misstated
one. A file's or slice's Rows block, like a Parquet Row Group's, states none.

Database producers opt into `queryTableLayout: "schemaQualified"`. The generated
Query callback then returns `QueryBinding::Schemas(QueryCatalog)` through
`DefaultFormatAdapter::query_binding`; the default hook wraps existing
`table_provider` results as `QueryBinding::Data`. The declaration's closed
`QueryTableLayoutV1` is frozen before the actual SessionContext/TaskContext is
created and must match the returned binding. A schema-qualified Query has no
injected `data` table or engine `information_schema`: source schemas named
`public`, `datafusion`, `system` or `information_schema`, and a source table
named `data`, retain their ordinary source identities.
The layout-owned `datafusion.catalog.information_schema` option cannot be a
plugin switch: the generator, native catalog admission and settings decoder
refuse it. The context constructor reapplies the layout policy after all
declared engine assignments, before the actual TaskContext is created.

`QueryCatalog` carries at most 256 `SchemaQueryTable` providers, the common
Revision/profile facts and one aggregate `QueryTableGuard`. Each raw schema
and table component is 1–1,024 UTF-8 bytes without control characters. Exact
duplicate pairs, oversized names/counts and layout mismatches refuse the whole
binding; an empty set is valid. `query_registration.rs` admits one common
facts/guard owner and registers components programmatically, without parsing,
splitting or normalizing SQL strings. Only the fresh context's known-empty
default schema may be merged; an existing provider is never accepted as a
replacement. All providers keep the same actual Query resources and existing
stop, drain, final-source and account-zero duties. Registration itself does
not authorize source reads, qualify a native reader or create P/W credit.
SQL identifiers follow DataFusion semantics; quoting preserves source spelling.
This layout does not promise another database engine's case-folding dialect.

Run `tables` remains a bounded list of opaque evidence labels: legacy names
remain unchanged; catalog labels quote and escape each component separately
as `"schema"."table"` (at most 4,101 UTF-8 bytes, at most 256 labels). The
actual logical plan, including subqueries, is intersected with full resolved
catalog/schema/table registration keys. Aliases and self-joins are deduplicated
in registration order; `SELECT 1` reports no source relation. Reading a real
source `information_schema.tables` reports that source relation.

The Open overview's optional Rust-owned `queryCatalog` states the same callable
relations, raw column-path components and an optional explicit default relation.
It is mutually exclusive with legacy `queryColumns`/`queryTables`; a present
empty catalog means zero tables. Unknown defaults, duplicate relations/paths,
more than 4,096 column paths in total or paths deeper than 16 components refuse
the Document. Raw hint text and canonical encoded catalog JSON each have a
1 MiB ceiling, independent of the Open result's existing transport bound.
`document_support::query_catalog` derives hints from provider schemas and fails
rather than truncating a callable catalog. Lists/maps create no invented member
path. Catalog completion quotes components without guessing a default table
from SQL text or merging unrelated page/window hints. An explicit default
starts `SELECT * FROM "schema"."table" LIMIT 100`; absent defaults, including
empty catalogs, start `SELECT 1`. These neutral interfaces select no DuckDB
dependency, provider or native row authority.
Catalog help pages 32 relation labels at a time. Its caption and pager remain
visible while the names alone scroll, including the focused paging control
after keyboard opening; Escape returns focus to its trigger.

To write such a table, keep each column's SQL name, Arrow type, nullability
and the function that builds it from the retained rows in one list, and derive
the schema from that list, as `prisena_parquet::metadata_tables` does. A field
list kept apart from a builder chosen by schema index can put one reading
under another column's name with no error. Arrow checks a batch's structure
against its schema (column count, lengths and row count, types) and a
non-null field's nulls, but it cannot tell whether a column of the right type
and nullability holds the reading its name states. The closure given to
`RetainedTable::projected` builds only the columns it is asked for, in that
order, a repeated column once; for no column it returns a batch of zero
columns that keeps the row count (`RecordBatchOptions::with_row_count`), from
which DataFusion answers `COUNT(*)` by statistics (`PlaceholderRowExec`) and
builds no array. Tests to start from: the `metadata_tables` tests in
`prisena-parquet` compare every projection (reordered, repeated, empty, past
the schema) with the whole table, show a column is built once and only when
named, and read each column by its name against the footer and offset index
as parquet-rs reads them apart from the Open, on the tracked fixture and on a
file written at test time whose Row Groups and columns differ; the Parquet
native crate's `projected_metadata_tables_read_what_whole_tables_read` runs a
SQL corpus over projected and whole tables; the SDK's
`a_projected_table_builds_only_what_a_scan_projects` and
`a_projected_table_keeps_the_projection_semantics_of_a_whole_one` hold the
provider. The Parquet metadata Query test checks the plan and `sourceChanged`
through the Host. [Parquet metadata Query test](../plugins/formats/parquet/native/host_tests/metadata_query.rs)
The SDK has no column-list type: one plugin has such tables.

A build configuration with `testControls: true` that compiles Query also
compiles the Worker feature `query-test-controls`: a statement beginning with
`/* prisena-test:hold */` holds until canceled (at most 120 s, then
`queryHoldExpired`), one beginning with `/* prisena-test:fail */` fails with
`queryInjectedFailure`. The development configurations set it; `default.json`
never does.

### Generation

A Generate operation receives `DelegatedOutputAuthority`: one normal child
name under a parent the Host authorized for that Window, delivered as the
directory descriptor the Host holds; its canonical path is display text
([ADR-0166](decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)).
The Worker checks the descriptor's identity, creates an exclusive hidden
mode-0700 staging directory relative to it, validates the complete output set
by walking from the staging descriptor and publishes once by a same-parent
no-replace rename. A plugin's `GenerationExecutor` receives the staging
directory as a `GenerationStaging`, never a path: `directory()` for a writer
that creates relative to it, `create_file(relative)` to create a new file
(missing parents created, never through a link) and `open_file(relative)` to
read one back. Parquet's writer creates its files with `mkdirat`/`openat`
and reads each back through `open_file`. The confined Worker may write there
only under the sandbox extension the Host issued for the Job
(`DelegatedOutputAuthority.sandbox_extension`, ADR-0167); without one it
refuses the grant, and if the directory moves during the Job its writes fail.
Every fallible step precedes the publication claim. That includes the result
envelope the Job will report (its outputs, totals and binding): the Worker
builds and validates it, as JSON of at most the result envelope budget of
60 KiB (`MAX_GENERATION_RESULT_ENVELOPE_BYTES`, see
[the Job channel](#the-job-channel)), before it claims. An envelope past the
budget fails the Job `resultTooLarge` (`result-envelope`) with nothing
published and the staging removed. The 64 outputs and 512-byte paths a plan
may state can exceed the budget, so it is the bound that binds first. After
the rename nothing fails the Job.
Cancellation and publication race at one
Worker-local claim; the disposition is `notPublished`, `published` or
`unknown`, and nothing retries, adopts, overwrites or deletes after a lost
race. A forced exit can leave an unpublished staging directory, which no later
epoch scans for. See [Data Generator](DATA_GENERATOR.md).

## Payloads across the boundary

Every payload the WebView receives is a Rust type with a `schemars` schema,
generated into `src/generated/wire/` (`bun run wire:write`; see
[Architecture](ARCHITECTURE.md#types-across-the-webview-boundary)). A plugin
that gives a private payload a Rust type defines it in its wire crate,
`plugins/formats/<id>/wire` (package `prisena-plugin-<id>-wire`), and
registers it in `crates/prisena-schemas/src/registry.rs` so its renderer can
decode it with the generated validator, as Parquet's Quick Look does with
`QuickLookSeedV1`, `QuickLookRequest` and `QuickLookAccount`
(`plugins/formats/parquet/wire/src/quick_look.rs`). The wire crate is not part
of the native crate because the schema export compiles it and compiles no
engine or format: it may depend on `prisena-model` and the plugin contract,
and `bun run format-host:check` refuses any path from the export to an engine,
a format leaf or a native crate. The Host passes private payloads through
without decoding them (it checks only that a JSON payload is JSON).

The Worker reports each plugin's private payload compatibility fingerprint in
its description and startup Hello. The fingerprint covers the plugin's
`native.privatePayloadRevision`, shared `prisena-model` sources and the
plugin's `wire/` crate when present. Both crates contribute `Cargo.toml` and
their regular, non-hidden files under `src/`. Update the revision for an
incompatible shape authored outside those crates, such as a JSON field
written directly by a native adapter. Changes to the wire source require a
matching frontend and Worker build, including regenerating the WebView types.

| Payload | Produced by | Contract |
| --- | --- | --- |
| Open result | the plugin's `open` operation | JSON `prisena-open-document-v1`: `overview` (Session id, source name, path and Revision, size, modification time, warnings, and optional `queryColumns`: the Query table's column names as SQL reads them, a struct's members as `parent.member`, at most 4,096 labels listed once; `document_support::query_columns` derives them from an Arrow schema) and `document` |
| Page | the operation a page's `load`, a descriptor or a table's `more`/`previous` names: a retained projection, or a live read the reader opened; or a page's `detail` read, which the Workbench runs when it shows the page | JSON `prisena-document-page-v1`: the whole page, under the id asked for |
| Outline listing | the retained projection an outline node's `more` names | JSON `prisena-document-outline-v1`: at most 1,024 child nodes and an optional `more` |
| Custom block account | a retained projection the producer's renderer names | the plugin's private JSON, decoded only by that renderer |
| Rows window | the live read a `rows` block or link names, requested as `{request, offset, limit}` (limit 1–100) | tabular frame with header `prisena-document-rows-v1` |
| Byte window | the producer's retained projection or live read a `bytes` block's view names, requested as `{request, window}`: the view's own request object and a window ordinal of the fixed 16 KiB grid, never an offset ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)) | JSON `prisena-document-bytes-v1`: the window, the view's length as the read found it, and exactly that window's bytes in hexadecimal |
| Query Run | the shared executor | tabular frame with header `prisena-query-run-result-v3` |
| Run Evidence segment | a Query adapter, through its Job context's evidence writer: every started Query stages one, unless the Worker's staged evidence admits nothing of it | NDJSON records `prisena-run-evidence-v1` ([the record contract](#query-plan-evidence-and-shortfalls)), fetched in 1 MiB chunks after the Results ([Results and acknowledgement](#results-and-acknowledgement)) |

A tabular frame is `[u32 big-endian header length][UTF-8 JSON header][Arrow
IPC stream]`: the header at most 16 MiB, header and stream together within the
Job's result allowance, the stream written by Arrow's `StreamWriter` with its
end marker even for zero rows (the SDK's `tabular_frame.rs`; decoded by
`src/api/tabularPayload.ts`). A Query header restates `runId`, `sql` and
`targetRevision` and carries the engine version, columns (name,
exact type label and family per Arrow field), batch summaries, observed engine
options and coverage (`totalRows`, `retainedRows`, `totalBatches`,
`retainedBatchSummaries`, `rowLimit` (default 500), `cellCharacterLimit`
(default 4,096), `truncatedCells`, `payloadLimitBytes`, `rowLimited`,
`byteLimited`). A rows header carries `offset`, `limit`, the
exact `total` or null, its `scope` (what the rows are rows of: at most 8
crumbs, outermost first, each a label and the icon of its level; empty for
the whole source), columns, captured and total columns, `retainedRows`,
`byteLimited`, `cellCharacterLimit`, `truncatedCells`, per-row `annotations`
(at most 8, one value per retained row, each with an optional `icon` naming
the level its values count in and at most 100 `targets`, each a value the
window holds and the `PageDescriptor` of the page it names, such as a Row
Group ordinal and its Row Group's page), `notes` (at most 16), warnings and,
for a scope that cannot be read as rows, `unavailable` (`code` and `message`;
it then retains no rows).
Top-level string and binary cells longer than the limit are cut in the Worker
and counted; nested values are not cut. Rows beyond the row bound are counted,
not retained, and trailing rows are trimmed to the longest prefix whose
measured encoding fits (`byteLimited`); only a header that, with the Arrow
schema and end marker, alone exceeds the allowance fails the Job
(`resultTooLarge`).

### Query Plan evidence and shortfalls

`prisena-query` captures four immutable native artifacts from typed DataFusion
objects; terminal metrics still use the exact physical-plan `Arc` that executed
and drained. They travel as the segment's four `planPhase` records. Raw text
remains authoritative; operator graph v2 is a derived, artifact-local
projection, with no cross-phase node correspondence (ADR-0007/0008); only the
Executed phase's nodes name the Operator Instance they draw. The plan limits
(`RunPlanEvidenceLimitsV1`, in the segment's head) are four artifacts; 1 MiB
Raw UTF-8 per artifact; 2,048 nodes and 4,096 edges per projection; 256-byte
kinds and 4,096-byte labels; 16 attributes per node (128-byte names,
4,096-byte values); and 16 warnings per evidence/artifact/projection scope.
These are capture/transport bounds, never execution or complete-query bounds.
No plan limit bounds a metric: every observation the engine exposed is in the
segment's metric records, bounded by the per-Run budget alone (ADR-0180
decision 14).

A captured node may additionally carry `shortfalls`: at most **8** facts, one
per closed `RunPlanNodeShortfallKindV1` (nodes, edges, attributes, kind and
label bytes, attribute name and value bytes, embedded subqueries), each of
the projection's own graph or text. Each states `limit`, positive `omitted`,
`atLeast`, and at most **16** `warningIndices` into its own projection's
retained verbatim warnings. Thus a projection carries at most 16,384 node
facts; indices never name another artifact or projection. Empty facts are
omitted from the wire. Counts come from rejected attributes and actual UTF-8
cuts. Bytes are summed by field kind and the limit still applies per
individual field. Omitted graph roots are located on their captured parent
and marked **at least**, counting
only observed pending roots (at most `maxNodes` frontier entries inspected),
never their unvisited descendants; omitted input
edges are located on the captured child. Embedded expression subqueries count
measured omitted roots, with a projection inclusion limit of zero. Arithmetic
saturation is also marked `atLeast`. A scope warning cap can leave a fact's
indices empty; it never erases that node's shortfall. Raw truncation is scoped
to the artifact, and warnings without located facts stay unlocated.

Map, its quick look and Profile present producer facts without parsing engine
text; Show in Raw, and a cut Raw text naming the operator it was cut in, only
locate an operator's line by its own label (ADR-0182, #655 Q3).
The capture summary groups exact retained warning strings across Run, Artifact
and Projection, states their occurrence count and contributing scopes, links
the actual affected operators in windows of eight, and keeps the original strings in disclosures.
The total counts retained warning entries, including copies across scopes; it
is not a unique-warning count. Compact Map
and sequence rows use their secondary line for a shortfall; the full native
label stays in title/ARIA and the quick look.

In the fill layout, the artifact is a keyboard-focusable scroll region; Map
and Raw retain at least 240 CSS pixels of surface height. The labeled
capture-warning region independently scrolls at its existing 128-pixel cap,
so original strings remain reachable without shrinking or hiding the Panel.

Profile (#655) reads every Operator Instance of the segment, whatever any
projection drew, in two views. **Operators** is the executed tree in the
segment's pre-order, children by input, an instance with two parents listed
under each; each operator carries its share of the Run's summed engine
`elapsed_compute` summaries (none without such a summary, never a 0 the
engine did not report) and its `output_rows` summary. It opens on the
operator with the highest engine Σ `elapsed_compute`, orders by that share on
request, and a search marks the operators with a match and dims the rest.
Its inspector reads the chosen operator one line per metric: the Worker's
engine summary with the rule it names (Σ, min, max, Σ each, or a ratio's own
merge strategy — Σ/Σ, Σ/set or set/Σ, where "set" is the last merged
source's value DataFusion keeps), "recorded M of N" for a time or timestamp
some of whose sources recorded none, and, for a count, gauge or time over
several partitions, a strip of one cell per partition, each a real
observation — a labelled metric's highest of that partition — with the
highest marked and named by its partition and labels, and every partition
reporting 0 said in words. Its one toggle lists all of the operator's
observations instead; a metric's name lists only that metric's, under a
chip that also reads its summary, and a labelled metric — one with more than
one label value in some partition, on one partition or many — as heat cells
(partition × label value) above them, the active cell kept in view.
**Observations** is one table of every observation: one row per metric, its
engine summary and how many of its observations are listed (`2 / 4`), or
every observation after its one toggle, virtualized, `a–b of N`, never paged
or capped: rows are laid out in at most 15 million pixels, past which a
scroll position stands for its share of them, so every row stays reachable
where an engine stops laying out (Chrome near 33.5 million pixels). A search
covers the operator's number, kind and label, the metric name, the labels
and the engine's display of the value; facets count the observations it and
the three toggles (not recorded, repeated, native only) admit, by operator,
metric, partition and label; filters change what is listed, never what a
summary covers. Orders are plan order, value (counts, gauges and times
exactly, then instants, ratios and pruning parts; what has no order last),
metric and partition; one row per metric has no partition, so it reads a
partition order as plan order and its Operator header says so. A value
reads by its type through the i18n formatters, its exact digits in its
hover, its details and the Exact column; a Time of zero and a `null`
timestamp read as not recorded, muted, with their exact value; a Custom
metric reads only as its native display and is never summed; observations
that repeat a name, partition and labels each keep their row, `1 of 2`. An
observation's details name its operator instance, its position in that
instance's MetricsSet, its ordered labels, variant, MetricType and category
and the summary it belongs to, which reads back to every observation it
merged. Each view's toggle is the Run Tab's
own state. Nothing is combined, renamed or derived beyond the share and a
cell's shade; no missing metric, ratio or timing is filled in.

Plan's quick look on the Executed phase reads only the instance's
`summary`-type engine summaries, every one, then "See all N in Profile" and
"Show in Raw". Profile's Show in Plan selects the node that draws the same
instance; an instance past the Map's node limit still reaches Plan, which
says it did not draw it. The Executed Map states how many of the Run's
operators it did not draw, and a cut Raw text states where it ends its byte
limit, its full length and, where its lines locate it, the operator it was
cut in; both point to Profile, where every operator and metric is.

The additive ADR-0181 record contract is defined in
`prisena-model/src/run_evidence.rs` and exported as
`schemas/run-evidence-record-v1.schema.json`, with generated TypeScript types
and a validator. It defines `head`, `planPhase`, `operator`, `observation`,
`summary` and `end` records, exact decimal-string values for all 17 native
metric variants, nanosecond UTC timestamps or explicit `null`, native displays,
ordered labels and Run-local identities. Every engine metric value (counts,
gauges, nanoseconds, the three pruning parts, ratio parts and totals) and
every operator's partition count is a decimal string (ADR-0181 decision 7).
Partition IDs and in-Run ordinals (instances, positions, input slots and
counts) are small integers and stay JSON numbers (#654 resolution Q7): the
schema admits them up to 2^53 − 1, and the freezer refuses a capture rather
than emit a larger partition ID. A segment holds the plan phases
`logical.unoptimized`, `logical.optimized`, `physical.planned` and
`physical.executed`, in that order (`RUN_PLAN_PHASES_V1`) — all four unless
its Run's envelope names one its Worker could not keep
(`planPhasesNotKept`) — and its `end` states how many it holds. Its
plan-only types use `prisena.operator-graph` version 2, one projection per
phase, and retain plan bounds and up to eight plan-shortfall
facts per node, without metric fields or metric shortfalls. The head and plan
phases sit outside the per-Run budget, so each of their strings and
collections has a static cap: the Results header's 256-character identities,
1 MiB SQL and 96-character engine version, 512
characters for an artifact, node or edge identity, 4,096 characters per
warning, and the plan maxima above stated as lengths. Summaries exclude
Custom values and name their engine rule and source observations.

Summaries follow DataFusion's own `MetricValue::aggregate` exactly, which is
what its EXPLAIN ANALYZE prints: counters and gauges add as the engine adds
them, and `Time::add` counts each source as at least 1 ns, so Times
[0, 0, 5] summarize to 7 ns. A time or timestamp summary states how many of
its sources recorded a value (`recorded`); the presentation reads a time
summary whose `recorded` is 0 as not recorded.

The native prerequisite `prisena-query::run_evidence` retains the actual
execution root, with every wrapper DataFusion would otherwise build and drop
during execution: the implicit coalescer of a multi-partition root and, since
DataFusion 55.1.0's `ScalarSubqueryExec` merges a multi-partition subquery
input through a temporary `CoalescePartitionsExec` that no plan reaches, one
`CoalescePartitionsExec` that preparation places over each such input before
the Planned phase is drawn. That wrapper is what executes, so both physical
phases draw it, it is the same instance in both, and its operator record is
`implicit`; a Run's Planned and Executed phases both draw it. The inventory step reads each instance's `MetricsSet` membership
as its walk reaches it, copies native operator metadata and every parent
edge and keeps the exposed handles, without directly retaining a strong plan
reference. Membership is fixed at inventory: an inventory is a registration
snapshot, not a live registry, and registrations made afterward are absent.
The caller can release the real plan and context before consuming the
inventory to read final values, including updates to existing handles during
final destruction. Releasing stops nothing by itself: dropping a plan-held
`SpawnedTask` only requests its abort, so the caller must still wait for the
producers it started (such as the Query runtime's shutdown) after release and
before freezing. Custom metric implementations may themselves own resources.
The caller must therefore establish a producer-stop proof and collection
window separately; neither inventory nor freezing establishes a Capture
Outcome. Native labels and any values synthesized by `metrics()` are taken at
inventory time; final freezing never calls the released plan again.

The freezer reads native values into detached copies once, preserves
duplicates and ordered labels, and delegates summaries to
`MetricValue::aggregate` over those frozen values. Its remaining-byte
allowance counts encoded runtime records and line endings; the future segment
owner must also account for the head and end as non-plan bytes. Its buffers
grow geometrically but never reserve past that allowance and are shrunk when
each step ends, so the frozen records' allocation is their encoded length and
the staged-evidence ledger will count `encoded_records().len()`. Any failure
discards the runtime records, without a truncated subset, and reports at
least the observations whose membership the walk had read.
`freeze_runtime_evidence` remains the combined compatibility entry point.

The standalone frontend `src/api/runEvidence.ts` accepts arbitrary UTF-8 and
record chunk boundaries under a trusted total-byte allowance, uses the
generated validator and checks request echoes, plan bounds, the identities,
order and bindings of the phases the segment keeps (every phase but those its
envelope names not kept, each in its executor place), references,
engine-summary sources and terminal counts. When the segment holds operator
records, every Executed node names an existing instance of its kind (a prefix of that kind when the
projection cut it), the projection's root draws instance 0 and each of its
edges is a parent edge of the executed graph; when it holds none (metrics off
or not kept), no node names one; Planned and logical nodes never do. The
Rust test `golden_run_evidence_segment_matches_the_tracked_fixture` compares
a synthetic Run's segment byte for byte with the tracked
`tests/fixtures/run-evidence-golden.ndjson`, which
`tests/run-evidence-golden.test.ts` decodes at 1-byte and 1 MiB chunk
boundaries; the ignored `write_golden_run_evidence_segment` test regenerates
it on purpose. The reader keeps every plan phase that arrived complete when
delivery stops before the last, and the phases its envelope names not kept
with their bounds; an envelope that states no segment leaves it nothing to
fetch. It publishes runtime collections only after full validation;
complete plan phases remain available after interruption with runtime links
unavailable.
The Worker's terminal capture (above) takes this inventory after its
barrier, freezes it once the plan is released, and writes the records into
every Query's segment. A claim feeds the segment to `RunEvidenceReader` one
chunk at a time and checks its end record's counts, and its Capture Outcome
against its capture profile, with the Run envelope. The Workbench keeps the
result as the Run Tab's one Run Evidence and reads its metrics through
`src/workbench/runMetrics.ts`: an index per Run (each Operator Instance's
observations in MetricsSet order and its engine summaries, the summary an
observation merged into, the nodes an Executed projection draws an instance
by) and readers of one value (its exact text, its unit by variant, whether it
was recorded, and a BigInt quantity for counts, gauges and times only), pure
and cached by the immutable evidence.

The SDK's `document_support.rs` holds the adapter helpers: `encode_open_document`,
`encode_document_page` and `encode_outline_children` validate and encode,
`operation_of` names one of the plugin's own Functions, `decode_rows_request`
reads a window request, and `encode_rows_frame` retains at most `limit` rows,
cuts cells to 4,096 characters and trims to the smaller of the allowance and
2 MiB. `decode_bytes_request` reads a byte view's window request and
`encode_bytes_window` validates and encodes the window it returns. The Worker validates every document, page and listing before encoding
and fails the Job rather than emit an invalid payload.

## The Inspection Document

`crates/prisena-model/src/document.rs` is the only definition.
`src/formats/frontend/documentModel.ts` decodes with the generated validators
plus what a schema cannot state: UTF-8 byte bounds, whole-tree node and depth
totals, table shape, a tree-table's row identity, parent order and depth, a
list or a page's tags holding only scalar values, a page's actions holding
only links, a compression ratio that is not negative, a `flow`'s stage bound,
a byte view's ranges (in order, apart and inside it) and their facts (each
a scalar or an absent value), its fields (in order, apart, each inside one
range, depth 1–8, each value a scalar), its first window and its read, one
`bytes` block to a page (a custom block's fallbacks counted), Tool
admission and links to listed pages.

| Element | Shape |
| --- | --- |
| `InspectionDocumentV1` | `schemaVersion` `prisena-inspection-document-v1`, `title`, `outline`, `pages`; the first page is the landing page |
| `OutlineNode` | `id`, `label`, optional `icon`, then `pageId` (a listed page) or `deferredPage` (a `PageDescriptor`), never both, or neither for a grouping node (a lazily listed node never names `pageId`); optional `count`, `children` and `more` (a retained projection listing further children) |
| `Page` | `id`, `title`, optional `icon`, `breadcrumbs` (outermost first, ending with its own crumb; each a `label` and an optional `icon` naming its level, so a crumb whose page the Session has not opened still draws that level), optional `tags` (at most 4 scalar values drawn on the page's subject bar beside its title, such as a physical Page's marked kind), optional `kind` (what the page is about, the subject bar's eyebrow, such as `Row group`), optional `actions` (at most 4 `link` values, the reads the page offers from its subject bar, such as Preview data), then `blocks` or a `load` operation that projects the whole page later; a page with `blocks` may name a `detail` operation, its detail read ([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)): a live read returning the same page whole, completed with what only the source holds, which names no `detail` of its own |
| `PageDescriptor` | A page the document does not list: `id`, `title`, optional `icon` and `kind`, `breadcrumbs` (as a page's) and its `load` operation (retained projection or live read) |
| `Block`, tagged `type` | `keyValues` (rows of `label`, `value`, optional `icon`, optional `rank` — `lead`, the reading a reader reaches for first, or `trace`, one reached for only when something looks wrong — and a detail line: `detail`, words as written, or `detailParts`, never both: parts tagged `kind` — `text` words, `number`, `bytes`, `duration` or `compressionRatio` readings the Workbench formats — joined with nothing between them, such as Parquet's `of <bytes> uncompressed · <compressionRatio>`, the ratio drawn beside its band; optional `layout`: `facts`, the default, `metrics`, `flow`: at most 16 rows as the stages of one path, each label a caption over its value, arrows between them, each `detail` a line under the path, or `bars` and `series`, the page's picture ([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)): at least one row, each value a `number` or `bytes` count of one kind that is never negative, or `absent`, its `of` the whole its bar is drawn against, drawn on the page and never by a Tool; only a row of these two layouts may name a `link`, its bar's way in); `table` (typed columns, each with an optional `tone` — `metadata`, `encoded` or `derived` — tinting it as metadata, encoded or derived, or instead an optional `level`, the id of one of the plugin's declared `levels`, tinting it in that level's palette slot; rows, and optional `offset`/`total`, `more`/`previous` operations for the next or previous window; each column is its own cell, in the order `columns` lists them, the row's way in first ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)), and a table that names column `groups` is refused); `treeTable` (a table whose rows nest: typed columns, rows of `id`, optional `parentId`, `depth`, one cell per column, optional `link` and `icon`, listed in tree order — a parent before its children, a root at depth 1, a child at its parent's depth plus one, ids unique; `expanded`: `{kind: "all"}`, `{kind: "depth", depth}` or `{kind: "none"}`; `filterable`; optional `total` and `more`); `tree` (nodes of `label`, optional `icon` and `value`, `children`); `code` (`language`, text); `bytes` (a subject's bytes, browsed whole ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)), at most one to a page: 1–4 `views` of the same subject, such as as stored and decompressed, each its `label`, `offsetLabel` (what its own offsets count, such as `Page offset`), `length`, optional `fileOffset` (the source position of its first byte, only for the source's own bytes in order), at most 16 `ranges` — each a `label`, `offset`, `length` and `tone`: `header`, `structure`, `presence`, `values`, `dictionary` or `opaque`, and at most 8 `facts`, each a `label` and a scalar or absent `value` stating what the producer decoded the whole range to — in order, apart and inside it, optional `fields` — at most 64 fields of a structure the producer's decoder read from the view, each a `label`, `depth` (1–8), `offset`, `length` (at least one byte) and, when it holds one, a scalar `value`, at exactly the bytes the decoder consumed, in order, apart and each inside one range, never a decoded value's share of a stream — and then either its `firstWindow` (hexadecimal of its first window of the fixed 16 KiB grid, exactly that window) beside a `read`, the producer's declared retained projection or live read returning any other window, or all of itself in `firstWindow`, or an `unavailable` reason with no bytes and no read); `badges` (tone `neutral`, `info`, `success`, `warning`, `danger`); `warnings` (with an optional `scope`, the read that produced them, which makes them the page's boundary account); `rows` (an operation and optional `columnsHint`); `custom` (`kind`, bounded payload, and an optional `fallback` of at most 8 `keyValues`, `table`, `tree`, `code`, `bytes`, `badges` or `warnings` blocks that name no Tool, drawn in its place when no renderer draws it or the renderer fails; their links follow the page's link rules). Every block may name the `icon` of its card, its `tone` when not its icon's level's (`file`, `data`, `schema`) and its `provenance` when not its kind's default (`decoderNative`, `observedRead`, `sourceArtifact`) |
| Block `tool` | Where it appears instead of its page ([ADR-0156](decisions/0156-draw-inspection-documents-as-a-spec-sheet.md), [ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)): `properties` (the Properties Tool, which states the page's own facts about its subject — the landing page's are the target's; any page's `keyValues`, `badges` and `warnings` blocks may name it, no other kind), `preview` (the Preview Tool; default for `rows`), `physical` (the Physical entries Tool) or `none` (the page; default for every other block). Only `rows` blocks admit `preview`, and they admit only `preview` and `none`; a page holds at most one `preview` block |
| `Value`, tagged `kind` | `text` (optional `mark`), `number` and `bytes` (each with an optional `of`, the whole it is a part of, which the Workbench draws as a share), `duration`, `timestamp`, `boolean`, `path`, `revision`; `coverage` (a share from 0 to 1, a bar and its percentage); `status` (a `label` and `tone`: `positive` or `warning` draw a tag, `neutral` the plain words); `code` (a literal of the source, verbatim in the monospace face, with an optional `note` saying where it comes from); `hex` (stored bytes, at most 1,024, with an optional byte `tone`); `type` (a data type label, its `family` and its `layer`, `physical` or `logical`, which the tag's shape tells apart); `link` (label, a target: `page` by id, `deferredPage` by descriptor, `rows` by operation, and an optional `icon` or `mark`, never both); `compressionRatio` (uncompressed over stored bytes, finite and not negative, read as a factor, `3.21×`, beside its observational band: below one, low, moderate, elevated, high); `sortOrder` (1–16 `keys`, most significant first, each a `column` label, a `direction` — `ascending` or `descending` — and an optional `nulls` — `first` or `last` — drawn as the column beside its direction and null-placement marks, the SQL notation its accessible name); `list` (1–16 scalar `items`, each drawn as itself — a text beside its own mark — and never a list, link, sort order or absent value; an optional `joint`: `flow`, each item becoming the next with an arrow between them, or `dot`, one summary); `absent` with the reason it is not stated |
| `OperationRef` | `functionId`, one of the plugin's own `<formatId>.<name>` Functions, and a private `request` object |
| Drawn slots | An `icon` is a Workbench icon name (`ICON_NAME_PATTERN`, camelCase) that `design/icon-system/bindings/workbench.json` binds, such as `rowGroup`; a `mark` is a Semantic Mark ID (`MARK_ID_PATTERN`) of the registry, such as `storage.data-type.number`, `storage.value-encoding.dictionary`, `storage.compression-codec.lz77`, `structure.data-page-v1` or `workbench.field-optional`, which the adapter classified the value into ([Semantic Mark System](SEMANTIC_MARK_SYSTEM.md)). Both are presentation: the decoder checks only their pattern and length, and a name or id this build does not bind draws the kind's default |

| Bound | Limit |
| --- | --- |
| Pages; blocks per page | 256; 64 |
| Table and tree-table rows; their columns; key-value rows; parts of one composed detail | 4,096; 64; 256; 8 |
| Outline nodes (per document and per listing) and depth; tree nodes and depth; tree-table depth | 1,024 and 8; 4,096 and 32; 32 |
| Items of one `list` value; keys of one `sortOrder` value; tags and actions of one page; stages of one `flow` | 16; 16; 4 each; 16 |
| A `hex` value; named ranges of one byte view; views of one `bytes` block; one byte-view window | 1,024 bytes; 16; 4; 16 KiB |
| Fields of one byte view and their depth; facts of one byte range | 64 and 8; 8 |
| Badges; warnings; breadcrumbs; `columnsHint` | 32; 64; 8; 4,096 |
| Identifier; label (and `detail`, and the words of `detailParts` together); text; code (UTF-8 bytes) | 128; 256; 4,096; 16,384 |
| Icon name; mark id (bytes) | 64; 128 |
| Operation request; custom payload (encoded JSON); fallback blocks of one custom block | 4 KiB; 64 KiB; 8 |
| A `rows` window | 100 rows, 1,024 columns, 8 annotations (each naming at most 100 target pages), 16 notes |
| Integers | exact, up to 2^53 − 1 |

A new field or bound is a change to the Rust type followed by
`bun run wire:write`. The frontend mirrors every bound in `DOCUMENT_BOUNDS`
(`documentModel.ts`), which `tests/inspection-document.test.tsx` holds equal to
the Rust constants, so a new bound or a rule a schema cannot state is also
added there. The `csv` adapter (`plugins/formats/csv/native/src/lib.rs`) is
the smallest worked example; its Schema page is a flat `treeTable` of the
inferred columns. The Parquet adapter (`plugins/formats/parquet/native`,
whose Functions return the pages its `document.rs` builds) is the complete one: an
Overview with the file's metric strip (its Compressed tile's `detailParts`
state the uncompressed size and ratio) and the Quick Look `custom` block
(titled "Structure overview", which draws the file's layout above the
target's matrix: at most 512 byte regions derived from the retained footer,
a longer file's Row Groups folded into ranges, and a footer whose
declarations overlap or pass the end of the file drawing no layout and
saying why; above the matrix the reader chooses what colours it (Colour
by), how far the ramp reaches (Range) and whether every cell prints its
number (Numbers), which widens every column to the number's width so a
picture of many columns scrolls sideways; the card has no footer, ADR-0157),
whose Source, Format, Storage, Encoding and
indexes, Open account (the structure it retained) and any Open Attempt
caveats (what this file's footer leaves unsettled: no Bloom filter declared,
external Column Chunk files) are `properties` blocks, a
Schema column catalog with field pages (below),
Row Groups → Row Group → Column Chunk → Page, each physical Page completed
by its Page detail read (below), every layer page opening with its figures
and one picture of its parts before its details (below), lazily listed
outline children, and rows
windows that state their scope (a Row Group, its Column Chunk by path and its
Page, or a schema field) and
whose annotations name what their scope does not fix (a row's Row Group
`rowGroup`, each ordinal a target naming its Row Group's page; a Column
Chunk's Page `page`, the row's position in the chunk `columnChunkRow` and its
Page row `range`); an absent annotation means no trustworthy Page-to-row
mapping, never a guessed one, and a Page that holds no rows (a Dictionary
Page) is `unavailable`, never an empty window. Each page states its `kind` and
offers its reads from its subject bar (Preview data); facts carry their `lead`/`trace` ranks, stored bytes their share
of the uncompressed bytes, index and Bloom filter coverage its bar, an index
the Session holds a positive `Loaded` tag, and the Column Chunks table each
chunk's physical type flowing into its logical type. A physical Page's
retained projection names its detail read, the live read
`parquet.page-introspect`
([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)), which
returns the Page's page completed with its Page detail: the header's and
storage's facts join the Page's properties, each stated once (the physical
type, the levels and their encodings, a dictionary's sort flag, the declared
CRC and the codec); the page gains the Page's bytes whole as its **Bytes**
`bytes` block ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)),
each section's first bytes as tinted `hex`, the value's decoding path as a
`flow` (level streams, the value stream, the physical type it decodes to), and
its decoded entries' capture with a warning for each bound reached, in the
Physical entries Tool. There is no Page detail page and no Introspect action.
The block's **On disk** view runs from the Page header's first byte through
the stored payload's last, in Page offsets and file offsets: the header one
range, a payload stored as it decodes tinted by the codec-decoded section each
byte belongs to, and a payload a codec compressed one opaque range under its
codec (a Data Page V2's level streams, which the format stores uncompressed,
keep their tints). Where a codec was applied a **Decompressed** view holds the
codec-decoded payload in payload offsets, with no file offset, tinted by its
sections, or states why Page Detail did not decode it (past the 8 MiB limit,
an Index or unknown Page, a decoding failure). Each range states what Page
Detail decoded it to: the header its Page kind, length and field count, a
compressed payload its codec, stored bytes and compression ratio, a level
stream its encoding and maximum level, a value stream its encoding, physical
type and declared values (and a Data Page V2's declared nulls), a dictionary
its encoding, physical type, entries and sort flag, and payload bytes no
section covers that they are in none. The On disk view's fields are the Page
header's, where the decoder read them: `page_header.rs` decodes the header
bytes the first window holds a second time, counting what each field
consumes, and names each by its Thrift name (an enum by name and number, a
binary by its length, a field the format does not define as
`Unknown field {id} ({wire type})`, each structure's stop byte as its end).
The fields are not stated, and the header's `Fields` fact says why, when the
header runs past the first window, the decoder's reads were not the ones
followed, a wire type is not its field's or there are more than 64; window
bytes that are not the header the read checked fail the read as a changed
Page. The detail read returns each
view's first 16 KiB window; the live read `parquet.page-bytes`
(`{rowGroup, column, page, view}` beside a window ordinal) returns any other,
refusing a window the view does not have (`invalidByteWindow`) before it
reads. A decoded window decodes the payload again within the limit and keeps
nothing; a Page past the limit is read only as its header and first window by
Page Detail, never whole.
Both draw in the registry's grammar: each level's icon on its pages, crumbs,
Outline rows, cards and the links that open it (the Parquet file `parquet`,
`schema`, `rowGroup`, `columnChunk`, `page`, a Page's payload `pageData`;
the CSV file `csvFile`), a type label marked with its Data Type family
(`DataTypeFamily::mark_id`), a codec or encoding token with its storage mark
(`prisena_model::storage_mark`), a Page kind with its Structure mark (and as
the physical Page's subject-bar tag) and a repetition with
its cardinality companion. Its Row Groups, Column Chunks, Physical Pages, Storage across Row Groups
and payload layout tables list one reading per column in the order a row is
read: the row's way in, then what it holds, its stored size beside its
uncompressed size and ratio, its range, indexes and offsets (Column Chunks:
column, ordinal, types, values, sizes, ratio, codec, range, index, data
offset). Its figures caption only what their label and number do not
(a stored size's whole and ratio, the schema's declared nodes, a field's share
of nulls), and no page draws a Location the breadcrumb states
([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
Every compression ratio is a `compressionRatio`
value, and a Row Group's declared `sorting_columns` a `sortOrder` (the Row
Groups table and the Row Group's Structure facts); an order longer than 16
keys is stated as its SQL notation text.

The Parquet Schema page (`parquet.schema {}`, a retained projection) is the
worked example of a `treeTable`. Its metric strip states the schema's shape
(top-level fields of its declared nodes, leaf columns, nested groups, maximum
depth); the file's stored bytes are the Overview's figure. Its Columns table has one row per schema node, every group
expanded and a filter: the name after its group (`workbench.schema`) or leaf
(`structure.symbol-field`) mark with its repetition's companion as the row
icon; logical and physical type beside their Data Type family marks
(`GROUP` for a group), repetition, field id, a leaf's maximum
definition / repetition levels and column ordinal (`#n`, a group its run
`#a–#b`); then what the leaves store across every Row Group — codec (`mixed`
when the Row Groups disagree), every encoding as a `list` of marked tokens,
compressed, uncompressed, ratio, values, nulls (summed only when every
Column Chunk reports a null count, else `absent`), Row Groups, and whether
all, some or none of the chunks declare a Column Index, Offset Index and
Bloom filter. A group rolls up its leaves. Every row opens its field page.
The storage comes from `prisena_parquet::leaf_column_storage`, which folds
the retained footer's Column Chunk facts once per Session (O(Row Groups ×
columns), no source read; page counts are not folded, they need a Page
scan). A field page (`parquet.schema {fieldPath}`) opens with the field's
Compressed, Values, Nulls (with its share when known) and Row Groups tiles,
states its Declaration (types, repetition, field id, levels, ordinal, parent
group) and a storage summary, then for a leaf a **Storage across Row Groups**
table — one row per Row Group, windowed by `offset`/`limit` with
`more`/`previous`, linking the Row Group and the Column Chunk page — and for a
group its **Members** (its subtree as a `treeTable` with the same columns),
with warnings for missing statistics and the field's rows. The rows of one
table stop at the table bound and at 1.5 MiB of encoded rows, with a warning,
so a page stays inside a retained projection's 2 MiB response.

Every Parquet layer page reads as the Overview does
([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)):
its figures, then one picture of its subject's parts, then its details, each
projected from the retained structure with no source read. The Row Groups
listing states how its Row Groups are sized — the median rows and median
stored bytes of a Row Group, each captioned with the least and the most, the
share of the file's Column Chunks its page indexes cover and how many Row
Groups declare a sort order — and draws every Row Group's stored bytes in
file order as a `series`, each against its decoded size and opening its page.
A Row Group states its rows, Column Chunks, retained physical Pages (with its
dictionaries) and stored bytes, and a Column Chunk its values, nulls,
physical Pages (and its dictionary) and stored bytes; their picture is their
Structure overview. A physical Page states its rows over its logical row
range, its values, nulls and stored bytes, and its `bars` picture is where
its bytes go: its header and stored payload, then its decoded payload — one
bar until the detail read lays the payload out, then one per codec-decoded
section, each against the whole decoded payload. The Schema page draws each
leaf's stored bytes largest first, a leaf field page its Column Chunk in
every Row Group as a `series` and a group's page its member leaves largest
first, each bar opening the field or Column Chunk it stands for. A ranked
picture names its 23 largest parts and folds the rest into one bar that says
how many it stands for; a series past 256 Row Groups draws runs of consecutive
Row Groups, each the mean of the members it states.

### How the Workbench presents a Document

The Document path is `src/formats/frontend/documentPlugin.ts`,
`src/components/document/`, `src/workbench/documentState.ts` and
`src/workbench/useInspectionSessionIO.ts`. The Workbench knows Sessions, Tabs,
Runs, Documents and Arrow tables, never a format's pages:

- The landing page is the target's `overview` route; every other page is the
  File Route `document/<pageId>`. An unknown page id lands on the overview.
- A Document's `title` names its source, as a file's name does: the table
  plugins title theirs by the table directory's name through
  `document_support::source_title`, which keeps a valid label. Its Open's
  caveats (`overview.warnings`) appear only as the landing page's `warnings`
  block, scoped "Open Attempt" and routed to the Properties Tool
  (`document_support::open_caveats`); the Workbench draws no other surface
  for them. A table plugin that withholds Preview or Query states why first
  (`withheld_caveat`), and its landing page's Rows card states the same
  reason as its absent value.
- The Outline follows `outline` (`label · count` when a count is stated) and
  lists a node's `more` children on expansion, with "load more" while a
  listing continues; a Session keeps at most 4,096 listed nodes and 128
  opened deferred-page descriptors (the oldest a Tab is not showing goes
  first). Breadcrumbs, Quick Navigation and the Outline read the same pages.
  Following a page reached directly also opens its collapsed ancestors and
  lists the missing path. The page's delivered breadcrumb trail identifies
  the unique deepest known ancestor; only that branch's retained listings
  are followed, one at a time and within the Session bound, until its current
  row can be selected and scrolled into view. Failed, truncated, ambiguous
  or repeated listing steps and reader input in the tree stop the reveal.
  Breadcrumb targets include retained Outline descriptors even when their
  pages have never been opened. A delivered page's trail takes precedence,
  then the document or Outline's real descriptor before an opening
  placeholder; a full breadcrumb prefix must identify exactly one page.
  Clicking an Outline-only parent opens its real deferred descriptor through
  the normal document-link action. Missing ancestors use the same bounded
  path-listing helper even when the Outline is hidden, stopping once all
  intermediate targets are known. Ambiguous or unavailable targets remain
  inert, and no format-specific id or operation is fabricated.
- Each block is one account on the page's spec sheet
  ([ADR-0156](decisions/0156-draw-inspection-documents-as-a-spec-sheet.md)),
  ordered by the depth of what it states.
  - A facts account is one spec line: its head (icon, title, coverage), its
    facts as name–value pairs across the width, then any exceptional provenance.
    The default `decoderNative` origin is stated nowhere, on a page or in the
    Properties Tool (ADR-0175). Below 820px of page
    width the head and exceptional provenance sit over the facts.
  - An account's coverage is a chip only where it falls short of the whole —
    a window, a sample, a reason, a wait, or a complete account drawn from a
    larger population; a plain complete account draws none, on a page or in
    the Properties Tool
    ([ADR-0157](decisions/0157-state-coverage-only-where-it-falls-short.md)).
  - A picture, listing, byte view or pointer takes the width under a slim
    head.
  - One rule opens each section and each run of lines, above its head, and
    lines alternate a faint band; nothing underlines a head. The rule is the
    section hairline (`--border-section`), and every section ends in the
    same 16px of space before the next one.

  Numbers, bytes, durations and timestamps go through the i18n formatters;
  text, paths and revisions appear as the plugin wrote them.
- A `bars` or `series` block is the page's picture
  ([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)),
  drawn wide under a slim head between the figures and the page's other
  accounts, its bars in the tone of its icon's level on the scale of the
  largest bar or whole. `bars` draws a line a row in the order the rows list
  them: the row's icon and label (one line, an ellipsis with the whole label
  as its tooltip), its bar over a lighter track for its value's `of`, its
  reading through the formatters and its detail, a compression ratio that
  closes it drawn beside its band. `series` draws a column a row along the
  subject's own order, at most 40px wide and closer together past 64, under
  the scale its top line stands for, its first and last row's labels on its
  axis and the pointed or focused column's readings on the scale's line. A
  row's `link` makes its bar a button named by its readings and described by
  where it leads; it waits with the page's other links while the Session's
  Query holds its lane, and a lost Session draws the bars inert. The bars are
  one stop of the Tab order, walked with the arrow keys along the picture's
  axis, Home and End. An absent value draws no bar and states its reason.
- A card draws the icon its block names, in the tone of the level that icon
  stands for (the file, its data, schema, Row Group, Column Chunk, Page), else
  its kind's own. A `keyValues` block in the `metrics` layout is the page's
  figures, above its accounts. Each row becomes one figure:
  - its label under the row's icon (else the block's);
  - its value through the formatters, at figure size;
  - a supporting caption on every figure: its scope, meaning, range or
    stated whole, authored by the producer as `detail` or `detailParts`
    (each reading through the formatters). Existing ranges, percentages and
    compression evidence take precedence over a general scope description;
    the shared renderer never manufactures a denominator or source fact;
  - a 2px edge in its level's colour behind it.

  A link value is the figure's way in, its number underlined in that colour
  (the Physical entries Tool draws a physical strip inside its card).
  Figures share the width in columns of at least 140px: four to a row beside
  both side bars, fewer as the Pane narrows. A figure is at most three
  one-line rows (label, value and its caption), with the bottom caption line
  reserved on every page, including wrapped rows. Figures keep one height
  at any width: a caption's words give way to an
  ellipsis, with the whole caption as its tooltip and accessible name. A compression ratio that closes
  the caption stays as a badge at the end of that bottom line at every
  width, and the ` · ` that only joined it to the words is left out.
- A text value's mark and a link's icon or mark draw before the words, a
  key-value row's or tree node's icon beside its label; a crumb draws the icon
  of the page it leads to, the subject bar the page's own, and an Outline row
  its node's icon, else the icon of the page it opens. Every glyph is
  `aria-hidden` and the words stay the accessible name; a name or id this
  build does not bind draws the kind's default and never fails.
- The evidence grammar: a `lead` row reads first and a `trace` row subdued; a
  number or byte count that names its whole draws its share (a bar against
  the whole), a `coverage` its bar and percentage, a judged `status` a tag in
  its tone, a `code` literal the monospace face with its note as tooltip, a
  `type` a tag after its family's mark, square for a physical type and
  rounded for a logical one, a `flow` list an arrow between its items and a
  `dot` list pills; a link into another page ends in the drill chevron. An
  account's provenance other than the default `decoderNative` is its chip; a scoped
  `warnings` block is the page's boundary account at its foot; a page's
  `kind` is its subject bar's eyebrow (else the descriptor's), left out when
  the title already says it — the whole title, or the kind and its ordinal
  ("Row group" over "Row Group #0") — its `tags` sit on the title's line, and its
  `actions` are the `link` values the bar offers as its reads. After the
  page's own data reads the bar
  offers the Workbench's reads, which no document states: **Physical entries**,
  while the page has `physical` blocks (it reveals their Tool and reads no
  source), **Query**, where
  the build includes Query and the producer's Query Function is requestable
  now (it opens the Tab's Query page), and **Properties**, which shows the
  Properties Tool wherever the reader docked it through the Tool Dock's
  `view.reveal`
  ([ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)).
  The pages the page opens come last, so a physical Page reads Preview
  data, Physical entries, Query, Properties. The
  landing page's bar names the file itself, under the page's `kind`
  (`Parquet file`), with its remote-access tags; its path and Revision are
  the Properties Tool's. A read the producer
  cannot serve now is drawn disabled with the reason rather than offered, as
  one that waits for the running Query is. A `preview` rows block leaves no
  pointer on any page: the subject bar and Preview Tool offer its read, and
  the block still names what the Preview Tool
  reads and the columns Query completion knows. Each is named by the verb it shows,
  described by where it leads, and drawn as the page's actions are on every
  page (the Query page's Run, a generation's controls): one row at the bar's
  end of separate control buttons (`.control-row`), each apart from the next
  and every one the width of the widest, its icon in the colour of what it
  reads — the data tone for rows, the level's tone for a page — and its words
  neutral, with no edge of its own, so the reads never pass for a row of
  figures. Where the bar cannot hold the name beside them, they wrap under
  the name and start on the page's text edge. A row wider than the bar then
  shrinks to it, still one row of one width, and a label that no longer fits
  elides; under a 500px Pane each keeps its icon and clips its words, which
  stay its accessible name. A read inside
  a section (a pointer's, or a rows account's) stays a link behind a 2px edge
  in the colour of what it reads. The crumbs above
  the bar are the page's address; the bar does not repeat them, and no page
  draws a Location pointer. Nothing on a page explains itself: a page states
  readings and offers its reads, and a reason stays only where something is
  unavailable, partial or refused
  ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
  A spec line's facts wrap between pairs, never inside a reading: a reading
  longer than a readable measure ends in an ellipsis, its words its tooltip.
  On a page a listing is drawn in its level's colour: a tinted head, rows in
  alternating bands with no rule between them, a hairline between columns,
  head and body, each cell's words 11px from it, and the row's identity link
  in that colour. Each column is its own one-line cell, under its own head
  and sorted by its own values, the leading column frozen while the table
  scrolls sideways; rows are one fixed height, so the table stays
  virtualised, and a reading too long for its column ends in an ellipsis with
  its whole words as its tooltip (a selection copies all of it). A path gives
  way in its middle (`PathText`): its directories shrink to an ellipsis while
  its last segment keeps its width. A
  column set against the end edge ends its head's words on the same edge, its
  sort mark leading them; every other head's sort mark follows its words. A
  toned column keeps its tone in its head's words; in a Tool, only an Arrow
  window's metadata columns tint their cells too. Every table scrolls in one
  body that owns both axes, so its vertical scrollbar stays on the visible
  edge however wide the columns run; the head is sticky inside it. A `bytes` block
  ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md))
  is a **preview** on its page: a line naming each part of its first view
  by its mark, with its size and marked facts, a line for each other view,
  and the first view's first 64 bytes under the Bytes page's head, sixteen
  to a row (eight when narrow), hexadecimal and ASCII, each byte flat in its
  part's tone, a header's fields in alternate shades, its chip
  `First 64 B of n` when the view is longer. It reads nothing. In a
  Tab its chevron, a part and a byte open the page's **Bytes page** — with
  the part or the byte selected — as does the Workbench's
  Bytes read on the page's subject bar. The Bytes page is the page's route
  with one level more (`view: "bytes"`, `… › Bytes` in the breadcrumb), an
  instrument that fills its pane as the Query editor does, drawn as every
  page is, with no frame of its own: the page's own identity bar (the bytes
  mark in the page's tone, `Bytes · On disk` as its eyebrow, the page's name
  and kind) with a Selected bytes read after it, then one section opening on
  the section rule — a toolbar of
  captioned choices (the view, Hex or Binary, the view's or the file's
  offsets) and an offset field taking a decimal offset or a hexadecimal one
  after `0x`, a strip and legend of the view's parts — each entry the part's
  mark in its tone (`byteHeader`, `fieldRepeated`, `fieldOptional`,
  `byteValues`, `byteDictionary`, or `bytes` for bytes no decoder tells
  apart), its words and extent, and the range's facts that carry a Storage
  mark as tags, each entry selecting its part whole — the grid in the rest
  of the pane, drawn as a listing under a head band in the page's tone —
  one offset column, the bytes, ASCII, as many bytes to a row as the width
  allows (hexadecimal 16, 8 or 4 in groups of eight, binary 8 or 4 in groups
  of four), each byte a flat tint of its part's tone, hovering a field
  outlining it — and a status strip that ends in the view's coverage and
  provenance chips. The reader
  selects one byte or a span by pressing bytes: a click, then Shift or ⌘
  with a click for every byte from where the selection began (Control-click
  stays the secondary click); a press dragged past five pixels, sweeping
  every byte from where the selection began through the one the pointer
  reaches and scrolling the grid when held past its top or bottom, while a
  pointer moved with no button held selects nothing; Shift with a key to
  extend, Escape to keep one byte, the platform's modifier with A for the
  whole view. The Workbench's **Selected bytes** Tool, offered on that page
  and revealed when it opens, states the selection in the Properties
  grammar: its offsets, length and parts, one byte in each base or a span's
  hexadecimal and UTF-8 text, the little-endian numbers exactly its length
  holds (int8/uint8 for one byte; int16, uint16, float16 for two; int32,
  uint32, float32 for four; int64, uint64, float64 for eight; a ULEB128
  varint and its zigzag only when the selection is exactly one — the
  reader's readings, never structure; a reading of bytes not read yet is a
  dash that says why), and what decoded it — the path, value and bytes of
  the field that holds it with every field, each selecting its bytes whole,
  or its parts' facts and, for levels and values, a way to the page's
  Physical entries. A producer states none of it: the Tool reads only the
  page's own `bytes` block and the bytes the page holds.
  Arrow keys, Page Up and Down, Home and End move the byte the reader is at;
  with the platform's modifier Home and End reach the view's ends. Only the rows in
  sight are drawn, and a view past what a browser draws scrolls on a scale
  that still reaches every row. A byte not read yet is drawn as dots, never
  as a value. The block reads one window at a time through its view's read,
  the reader's byte's first, then a short selection's ends, then the rest in
  sight once scrolling rests,
  holds at most 32 windows (512 KiB) and lets go of the least recently read
  windows out of sight; its coverage chip reads `n of m loaded` while part of
  the view is held (exactly, in bytes, where rounding would hide the
  shortfall), and a view that cannot be read states its reason. A view the
  source stores in order keeps the block's provenance; a derived view is the
  decoder's. How bytes are drawn and whose offsets are remembered choices;
  where the reader was is kept per page for the Tab.
  A `hex` value is its bytes on one line in its range's tone. A `flow` card draws its stages, each a caption over its
  value, arrows between them, and the stages' details under the path.
  [ADR-0193](decisions/0193-allow-retained-byte-window-projections.md) permits
  a view's declared read to be a retained projection or live read. Retained
  windows use one framed projection with no source I/O; live windows keep
  the Job/result protocol. Both use the same fixed-window schema and
  coherence checks, owning Tab/Session and producing Worker epoch. Captured
  member bytes survive later source changes as retained evidence.

- Navigation projects a page only when its `load` is a retained projection. A
  live read runs only from an explicit reader action (the link that opens the
  page, its Read, a Read rows action, browsing a `bytes` block to a window),
  except a page's detail read and the Preview Tool's read of its page's rows,
  and does
  not start while the Session's own Query holds its Worker lane: every
  live-read action (Read rows, Read into Preview, a live page's Read, a
  detail read's Read, a table's paging when it is a live read, a `rows` link
  and a link to an undelivered live page) is then drawn
  disabled with "Waits for the running Query on this Session", on the page
  and in the Preview Tool, while retained projections still run; a `bytes`
  block with a live read reads no new window and says the same under rows it
  has not read; retained byte projections continue. A read that
  still arrives is refused without a native call and never dropped: its
  block, page or Preview window records the typed refusal (`queryRunning`)
  and says it was not read, and a custom renderer's `rows` read rejects with
  an error whose `refusal` is `queryRunning` (the Workbench's
  `DocumentReadRefusedError`, which a plugin module recognizes by that field,
  not by import). Once the Query ends a refusal is moot and the read is
  offered again. A failure keeps its reason and a Retry.
- A page's detail read
  ([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)) runs
  once a File Tab shows its projection: on its own when the Session reads a
  local source, and on the page's Read ("Read detail") when it reads a
  remote one, since structure navigation there performs no network I/O. A
  detail read that is a retained projection runs on its own on any source.
  One the Session's Query refused runs when the page is next shown; a failed
  one waits for its Retry; a page the reader left before its projection
  landed reads nothing until it is shown again. The projection stays drawn,
  and its facts stay in the Properties Tool, while the read runs and if it
  fails; one "Detail from the source" card says it is reading, failed, waits
  for the Query or runs on Read. The page the read returns replaces the
  projection. It returns one fixed page, so a page with a detail read keeps
  its tables whole rather than paged.
- The Preview Tool reads the page its File Tab shows
  ([ADR-0179](decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md))
  while the reader sees it — its region is open and it is the Panel's
  selected Tool or an expanded Side Bar View; a mounted, hidden Tool reads
  nothing — and the Tab holds no window of that page: the first window of
  the page's `preview` block, on its own when the Session reads a local
  source, and on the Tool's Read ("Read" and the block's title) when it reads
  a remote one. On its own the Tool goes straight to its loading state and
  draws no action. While the Session's Query runs it asks nothing and says
  the read waits, then reads once the Query ends; a window the Query refused
  before any row arrived is read again the same way, through the block or
  link the reader chose; a failed window waits for its Retry. The Tool has
  no Close: hiding it or leaving the page ends a window. The subject bar's
  Preview data, a `rows` link and paging still read on the reader's action.
- A `rows` block with `tool: "none"` reads windows of 50 rows on its card,
  held by the File Tab (at most eight). A `preview` block reads into the fixed
  Preview Tool, as a `rows` link does, and draws no pointer section on the
  page; the Preview window
  is page-local and its annotations are metadata columns, never data, each
  headed by its level's icon and tinted in its tone. Each data Tool names its
  subject in the Document's identity grammar: an emblem in the Tool's tone,
  the Tool's kind as an eyebrow ("Data preview", "Physical entries") and the
  name the page's subject bar gives (the file's name on its landing page,
  else the page's title), whichever read opened the Tool. The Preview Tool's rail states what the window's rows
  are: the page's own rows block names them (read from the block or from the
  subject bar's read of the same rows), and a read through a link to another
  subject names that subject by the window's `scope` trail, cut in its middle
  so its last level stays read. It states the window's range only where no
  Pager does (a loading, failed or unreadable window), its columns and, for a
  one-column window, the column and its type after its Data Type family mark,
  the pages an
  annotation's values name ("Row Groups in this window", each a way into its
  page), a byte-bounded window's Capture as a warning tag and its warnings
  behind their own disclosure; in the grid, an annotation value that names a
  page opens it. A scope the plugin marks `unavailable` is a tile stating its
  reason under its code. The Physical entries Tool draws no rail: its page is
  the Tool's name and the breadcrumb's last crumb, and its Revision the
  Properties Tool's. Its content uses the same spec-sheet accounts and depth
  order as the Document, and scrolls inside the Tool so the whole window stays
  reachable.
  Preview and Physical entries share one contained `ToolPage` inside the
  Dock's outer frame, continuing the selected Tab's workbench surface around
  its context and evidence. A loaded Preview's subject and controls head the
  context rail, leaving the right Arrow table the full work area height;
  Physical entries' subject heads its accounts. The metadata choices are one segmented
  strip whose toggles keep their names and state their choice with
  `aria-pressed`; in Preview, hiding metadata leaves a compact strip with
  the emblem, the Metadata toggle and Metadata columns, beside the data
  without a context separator. The rail's facts read as the Document's fact lines do:
  muted terms, one line a fact — a term or a reading too long for the rail
  ends in an ellipsis, its words its tooltip — one row rhythm and
  alternating faint bands. A capture that falls
  short says so in its facts; a complete one states no bound
  ([ADR-0157](decisions/0157-state-coverage-only-where-it-falls-short.md)).
  Empty and ready pages retain their full-width header; loading remains inside
  the same page, with no raised popup. In the Panel, Properties follows the
  same margins. Short pages scroll and narrow layouts stack a visible context
  rail above the content within the page
  ([presentation dimensions](ARCHITECTURE.md#panel-tool-tab-presentation));
  Tool ownership and Dock bounds remain unchanged. An empty Dock has no inner
  dashed frame, and its note fills the region rather than the Tab strip's
  track; keyboard focus remains visible. The tables share the
  Document's tinted headers, alternating bands and column hairlines; an Arrow
  value too long for its column ends in an ellipsis with its whole text as
  its tooltip; only an Arrow window's metadata columns keep their level tint,
  and the physical listings carry no column fills, as on the page.
  Arrow column headers keep the native type label after its family mark.
  `physical` blocks are drawn only by the Physical entries Tool, offered while
  the page has any, and leave no pointer section on the page. A page's
  `properties` blocks are drawn only by the
  Properties Tool (formerly the File Tool), which states the routed page's
  subject
  ([ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)).
  The Parquet adapter leaves each page's own facts about its subject to it:
  the file's on the landing page; a Row Group's structure, physical layout
  and auxiliary structures; a Column Chunk's identity and encoding,
  statistics and indexes and physical layout; a physical Page's identity,
  physical layout, row evidence and inline preview, joined once its detail
  read has run by its stored payload and levels (ADR-0160); a schema field's
  declaration and storage summary. Figures, flows, listings, pictures, byte
  samples and rows stay on the page.
  - **Subject.** A route whose page states no properties of its own (Schema,
    Row Groups, Revision, Query) states the file's, under the file's name and
    without a sentence saying so. While the routed page is still being read
    the Tool says that, rather than stating another level's properties. A
    page left with nothing of its own retains its subject bar and actions
    without adding an empty pointer account.
  - **Subject line.** The subject's emblem in a box tinted with its level's
    colour, its kind (left out when the name already says it, as on the
    page) and its name, then only what nothing else on screen says — a
    provenance every group shares when it is not the decoder's own default
    (said once rather than on each group) and a read in flight; a ready
    Session says nothing — and a remote source's access tag, a security
    reading it states even beside the landing page's bar. Where the tags would
    leave the name no room they wrap under it
    ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
    The file's path and Revision are its Source facts, where a subject sits
    is the breadcrumb's, and the Revision page is reached from its Outline
    leaf and breadcrumb. The page's Properties read takes the page's own
    colour.
  - **One balanced list.** A `keyValues` or `badges` block is a group, its
    own listing: its head, then its facts, a 22px row each. In a column a
    12px gap sets each group apart from the one above it. The list is packed
    into as many columns of at least 280px as the Tool's width holds, at
    most 1.6 times that wide (`propertiesLattice.ts`). The packing costs each
    candidate by its height, the blank under columns that end short of the
    tallest, its breaks, and any fact a break strands alone or group it
    breaks twice, so the columns end within a row or two of one another.
  - **Breaks.** A group breaks across columns only where it must, under a
    "continued" head. A head never ends a column, a break leaves at least
    two facts before it, and a group of two facts or fewer never breaks.
  - **Colour.** Each group is a listing in the colour of the level its icon
    names, or of its `tone`: a head tinted at 16% with its words in the
    colour, its rows alternating 7% bands as a page listing's do, and no
    rules.
  - **Readings.** A reading sits at its column's end, one row each: one too
    long for it ends in an ellipsis, its words the row's tooltip, and a path
    gives way in its middle so its file's name stays read. A share of a
    declared whole is a 36px gauge in the group's colour before it, the share
    in words for assistive technology.
  - **Caveats.** A `warnings` block is a note under the list, in the
    warning grammar, titled by its scope.
  - **Side bar.** Docked there, the Tool is one column.
- A read the producer cannot serve now (Function undeclared or not
  requestable) is explained where it would be offered, with no native call.
  A lost Session keeps its delivered pages and windows and offers no read.
- A `treeTable` (`DocumentTreeTable.tsx`, over the one virtualised table and
  the pure rules of `documentTreeTableModel.ts`) is a `treegrid`: each row at
  its `aria-level`, indented by depth, a group with a disclosure
  (`aria-expanded`), the row's icon and its first cell's words, which open
  the row's `link`. Up and Down move, Right opens a group or moves into it,
  Left closes it or moves to its parent, Enter or Space follows the link (or
  toggles a group without one); Expand all and Collapse all act on every
  group. A sort orders siblings and keeps every subtree under its parent. A
  `filterable` table's filter keeps the rows whose words (text cells, link
  labels, list items; never numbers) contain it, case-insensitively, with
  every ancestor of a match opened, announces how many match, and restores
  the expansion it began from when cleared. The rows scroll in the card's own
  viewport (at most sixteen rows tall) under a fixed header, the tree column
  stays in view while the table scrolls sideways, and each column starts as
  wide as what it holds. `more`, when served, offers the next window.
- A `custom` block draws only through its producer's renderer. Where no
  renderer draws its kind, its `fallback` blocks stand in, else an explained
  placeholder. The renderer runs in its own child under a per-block error
  boundary, so one that throws while drawing is replaced by the same stand-in
  and the page's other accounts stay; a replacement block mounts a fresh
  boundary. The outermost account the renderer draws is
  a section of the page however the renderer wraps it: it takes the section
  rule, a head with no underline and a provenance with no rule of its own.
- One Tab points at one page at a time (`src/workbench/documentPointer.ts`,
  presentation only, never Workspace state): an Outline row points at the
  page its node opens while the pointer is on it, and a custom renderer
  points at the page its rested node opens. The Outline rings the row of the
  pointed page, and the renderer lights its node for it, so the Quick Look
  (a Row Group's regions of the file's layout included) and the Outline
  light one page. Each surface clears only its own pointing.
- Legacy Query needs nothing: unless the frontend module writes its own
  draft, the draft lists the top-level columns the Open's `queryColumns`
  state, leaving out the struct members listed as `parent.member` after their
  parent, as Parquet's draft lists its file's. An Open that states none starts
  from `SELECT * FROM data LIMIT 100`. Completion offers the Open's
  `queryColumns`, the document's column hints and loaded windows' columns.
  The Open's `queryTables` are completed too, each table's columns after its
  name and a dot. Unqualified columns complete from the one Session table
  the draft reads after `FROM` or `JOIN` (`data` when it reads several or
  none). The Query editor lists them under the `data` binding, and a Run's
  Properties names the tables it read as its Table Bindings.
  A schema-qualified overview instead supplies its bounded `queryCatalog`;
  completion/help/defaults retain those exact identities and never fabricate a
  `data` binding. An absent explicit catalog default starts `SELECT 1`.
  Every Run is one shared
  `QueryRun`, admitted only for the Session's frozen producer when it declares
  Query, and presented by the shared Run page and its Tools: Results (Rows
  in the `ArrowGrid`, or the batch summaries it retained) in the bottom Panel,
  Plan (one retained phase, Map or Raw) or Profile in the editor, the selected
  single-phase Map operator's quick look in the right Side Bar, its Outline
  of those addresses (ADR-0182), and its Properties — the
  file it read, the bounds that held its Results back, its Table Bindings,
  resource reservation and engine settings. Results reveals its Tool, with
  its active state following the Dock's visibility while Plan or Profile
  stays central. The Tools project only the active Run Tab's producer-bound
  retained evidence and make no read or refetch. A Run
  offers Batches, a plan phase and Profile only where it retained them, and
  stays readable after Worker or Session loss. A plugin adds nothing to a Run
  page: its frontend module contributes only its Document's `custom` block
  renderers and its SQL defaults.

## The frontend contribution

A frontend module exports one `DocumentPluginFrontend`, named by the
declaration's `frontend` entry (`plugins/formats/myformat/frontend/myformat.tsx`):

```tsx
import type { DocumentBlockRenderInput } from "../../../../src/components/document/documentBlockRenderer";
import type { DocumentOverview, DocumentSessionView } from "../../../../src/types";
import {
  documentCompletionFields,
  type DocumentPluginFrontend,
} from "../../../../src/formats/frontend/documentPlugin";

// `Object.freeze` passes no contextual type to its argument, so parameters are
// annotated, as in `parquet.ts`.
export const myFrontend: DocumentPluginFrontend = /* @__PURE__ */ Object.freeze({
  blockRenderers: Object.freeze({
    // `MyGauge` decodes its own payload and keeps its state as React state.
    "myformat.gauge": ({ payload, blockKey, project, live }: DocumentBlockRenderInput) => (
      <MyGauge key={blockKey} seed={payload} project={project} live={live} />
    ),
  }),
  query: Object.freeze({
    defaultQuery: (overview: DocumentOverview) => `SELECT * FROM data -- ${overview.sourceName}`,
    queryCompletionFields: (view: DocumentSessionView) => documentCompletionFields(view),
  }),
});
```

`defineDocumentPlugin(declaration, frontend?, generator?)` requires Open,
requires Generator options exactly when Generate is declared, checks that
every renderer kind is `<formatId>.<name>` and a function, and supplies the
generic SQL defaults to a Query plugin without its own. `pluginDeclaration`
removes Query or Generate from the capabilities and Functions when the build
compiles them out. The registry (`registry.ts`) then checks each module
against its declaration (identity, Function roster, capability rules), keeps
modules per target kind, selects by producer, and rejects duplicate plugin or
provider identities; it never invokes a renderer.

A block renderer (`src/components/document/documentBlockRenderer.ts`) receives
the bounded `payload`, a `blockKey` stable for that decoded block, whether the
Session is `live`, three scoped reads: `project` (one retained projection
of one of the producer's own Functions), `rows` (one Arrow window of one of
its live reads) and `openLink` (follow a link as a page link would), and the
Tab's `pointer` (the page the reader points at, shared with the Outline; it
reads nothing), and `memory`: the reader's remembered choices for its kind's
own controls (ADR-0173), scoped by the Workbench so a renderer reads and writes
only `<kind>.<name>`. A choice is a short token the renderer checks against its
own closed set — `usePresentationChoice(memory, name, choices, default)` in
`src/shared/presentationMemory.ts` reads a token it does not offer as its
default — and it survives Tabs, windows and restarts; the Quick Look keeps its
colour, range and numbers this way. It keeps every other UI state as React
state and adds no Workbench state or action; the Host's authority checks apply
to every read.
`plugins/formats/parquet/frontend/` (`parquet.ts`, `parquetQuickLook.tsx`) is
the worked example. A replacement page delivers new block presentation
identities and remounts their local state. Its inline rows slots survive only
where the same operation still owns the same position; moving, replacing or
removing a block drops its settled and pending window in every File Tab of the
Session, so a late reply cannot become another block's evidence. The separate
Preview slot keeps its existing operation binding.

- **Copy and icons.** `open.label`, `open.hint`, `open.start` and the
  `open.progress` label and detail are keys of the typed catalog: the
  application's `src/i18n/en.ts` or the plugin's own `i18n/en.ts`, which its
  declaration names as `messages`. Copy only the plugin uses belongs in its
  own catalog (Parquet's holds its Open labels, writer options and every Quick
  Look word). `src/i18n` merges the selected plugins' catalogs (`messages`),
  `MessageKey` covers every declared plugin's keys, and a key two catalogs
  share fails to compile.
  `open.icon` and `open.progress.icon` name Workbench icons from
  `design/icon-system/bindings/workbench.json`; a new target mark is a mark
  plus a binding in the registry ([Semantic Mark System](SEMANTIC_MARK_SYSTEM.md)),
  and its identity colour is one `--icon-*` alias and `.workbench-icon--<name>`
  rule in `src/styles/tokens.css`. Source values stay verbatim.
- **Bundles.** Vite resolves an unselected plugin's frontend and Generator
  imports from the generated registry to empty stubs; mark side-effect-free
  constructors `/* @__PURE__ */` so unused values drop out too.
  `frontend-selection:check` proves removal: no module of an unselected
  plugin's directory is rendered. `plugin-imports:check` works by plugin
  directory. A plugin's sources may import their own directory, its own
  `src/components/<id>/`, the public contract modules and the shared
  presentation directories. It rejects imports of another plugin's directory,
  framework internals of `src/formats/`, Workspace state, dispatch, Workbench
  modules or raw native APIs, including bare `@tauri-apps/api` and
  `@tauri-apps/plugin-*` imports, exports, type imports and literal dynamic
  imports. Reachable shared presentation barrels are checked for direct
  native API forwarding; host-owned presentation dependencies keep their
  existing authority. In the other direction, no source under `src/` imports
  a plugin's directory except the generated registrations. This is dependency
  hygiene, not a WebView sandbox.
- **Compiler contract.** `tests/plugin-sdk.typecheck.ts` makes a private page,
  route or Run contribution, constant SQL defaults, a non-function renderer, a
  renderer reaching for Workspace state or dispatch, a Generator page instead
  of typed options, and a declaration naming another target or format or an
  undeclared Function fail TypeScript.

### Browser Mock recordings

The Browser Mock replays recorded Worker responses, never hand-written ones.
`test-data/mock/documents/<plugin-id>/` holds the Open result, every page,
listing and custom-block projection a bounded crawl reaches, the first
50-row window of every `rows` block it meets (and of up to four `rows`
links) and, with Query, two Runs of one statement — metrics collected and
metrics off — each its Results frame, its framed-result envelope and its Run
Evidence segment (`RecordedQuery`), named by `index.json` (the Rust
`BrowserMockDocumentIndexV1`) with each recorded Function's operation class,
so a live read waits for the same explicit action. A recording may also hold
a Run of each of two statements of their own, for the Capture Outcomes the
first two Runs cannot show: one that fails part way through its execution
(`partial`: its terminal `failed` event, its evidence-only envelope and its
segment) and one whose metrics exceed the smallest per-Run metrics budget
(`notKept`, run after the recorder applies that budget as a new revision of
the Worker's settings); the Parquet recording holds both. A page's detail
read is recorded with the page it completes, and each byte view's first
window rides in that page; no other byte window is recorded, and the Browser
Mock says so rather than read one. A Run is replayed through the production
decoders a native claim uses, the segment fed to the reader in 1 MiB chunks.
A statement with a Run of its own, run with metrics collected, replays that
Run — the failed one rejects as native's claim does, with its Worker's
failure and the evidence it left — and any other statement the recorded
statement's Run; a mock cancel, and any other failure, leaves no evidence, as
the recording holds none. A development page opened with
`?seedRuns=recorded` seeds its Session with every recorded Run after the
first. Only Vite's dev server and
the `bun test` preload serve them (under `/__prisena-mock/`);
`scripts/check-dist-assets.ts` fails a build that carries one
([Building Prisena](BUILD.md#browser-mock-recordings)). A plugin
without a recording opens nothing in the Browser Mock. The Worker crate's
ignored `record_browser_mock_payloads` test re-records them from a copy under
`/tmp/prisena-browser-mock/`, so no checkout path enters a fixture; a new
plugin adds one `record_document_payloads` call there:

```sh
cargo test -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query record_browser_mock_payloads -- --ignored
cargo test -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query record_browser_mock_payloads -- --ignored
```

## Native lifecycle

### Description and admission

At application start the Host locates `prisena-default-worker` beside its own
executable (never on `PATH`) and runs `--describe` once: empty environment,
`/` as working directory, at most 1 MiB of output, 10 s. The Worker prints its
`BUILD_ID`, `WORKER_PROTOCOL_VERSION` and, per compiled plugin, its id,
format, provider, target kind and shape, its declaration's `open.order`,
recognition, Functions, exact operation catalog and private payload
compatibility fingerprint. The Host admits the
description only with its own build identity and protocol version, then admits
each plugin on its own facts: a valid id with the derived provider, every
Function owned by its format, Open and recognize present, a catalog that
validates against the Host's compiled operation contract, owns exactly the
declared target and whose Query and Generate classes match their Functions, a
captured copy (`CapturedCopyRead`) declared only for a file target, and
recognition within bounds. A matching-build description must provide a
lowercase SHA-256 fingerprint for each plugin. The described plugins that open a format, refused
ones included, are that format's whole-plugin default candidates: a new
independent Open or Generate uses the Settings choice when it names one of
them, else the one with the lowest `open.order`
([Application Settings](APPLICATION_SETTINGS.md#whole-plugin-default)).

| Outcome | Published state |
| --- | --- |
| Admitted plugin | One `notStarted` entry with its verified provider, format, Functions and implementations |
| Refused plugin | `failed`/`repairRequired` with the refusal code; valid peers stay usable |
| Another build or protocol | Every plugin `failed`/`repairRequired` with `workerIdentityMismatch`, subject `worker-<worker id>-host-<host id>` |
| Binary missing, failing (including a Worker-side catalog refusal such as `manifestMismatch`, which fails the whole description), unreadable or describing more than 32 plugins | No entry; the directory root fails with `missingWorkerArtifact`, `workerLaunchFailed`, `workerProtocolFailure` or `descriptionBoundsExceeded` |

The Host logs one `prisena format worker:` line naming the binary, its build
and the admitted plugins, or the remedy. It describes only once: restart the
application after rebuilding the Worker.

### Start, Hello and epochs

The following is the implemented Format Worker startup. The separate internal
[HDFS Reader startup](HDFS_READER.md#implemented-internal-foundation), whose real
application caller and native qualification remain pending, instead parses a bounded non-secret endpoint bootstrap, confines to numeric
NN/DN TCP tuples, then proves its own role/build/nonce/epoch/bootstrap-digest
Hello before private secret delivery. Its Host-supervised lifecycle grants no
KDC/DNS/auth-file/scratch authority and does not change this Format Worker
startup or S3 profile. Historical helper runs qualify neither the role nor
its actual native library closure.

HD-12 preserves startup Hello/Stop/Stopped and adds a private Start/Profile/Grant
continuation with actual Reader import, NN/DN production and Host terminal
reporting. Its original Host debit/exporter/caller and native acceptance remain
HD-13; [HDFS Reader](HDFS_READER.md) owns the exact boundary. The separate fixed
range codec/client/SDK bridge has a distinct 492-byte native Reader descriptor
grant and authenticated ordered Job-control claim/refusal path. Its one-use
per-Job lease never enters retained `SourceAuthority`; actual runtime Job IDs
are independently bound and physical sockets are checked/closed on rejection.
The runtime refuses every supply until a genuine retained-source/readiness/
witness and original cross-role payment gate exists. The internal Reader producer does not create the still-missing Host final
receipt or Worker source admission; these transport checks grant no plugin
source authority.
The internal SDK `range_storage` now supplies exact Vec-backed storage and a
private Bytes-anchor registry using the actual original Task W/P. Its named
channel keeps body-read/validation/seal/post-fence together; concrete mutable
quarantines do not escape. It requires an opaque authenticated Host Format
partition whose constructor remains absent, so no cross-process Host loan or
application source is installed. Source drain, value/Arrow lifetime and actual
Job zero stay separate; [the source record](research/hdfs-funded-range-storage-verification-20261029.md) owns limits and checks.

Both Host and Worker must be rebuilt because these Rust contract modules enter
BUILD_ID. See the [source verification](research/hdfs-reader-foundation-verification-20261029.md).

The first authorized action for an entry, or an explicit Retry, spawns
`prisena-default-worker --plugin <id> --startup-fd 198 --operation-control-fd
199 --operation-data-fd 200 --descriptor-fd 201 --connection-epoch <n>
--scratch-fd 203 --scratch-path <private-path>` with
`posix_spawn`, its own
process group, an empty environment, `/` as working directory and `/dev/null`
standard streams; the Worker refuses any other environment, working directory
or inherited descriptor. Enabled diagnostics additionally supplies
`--diagnostic-fd 202 --diagnostic-generation <n>`; FD 202 remains optional and
distinct from mandatory scratch FD 203. Worker Log startup evidence uses the
optional `--worker-log-fd 204`. FD 204 is the nonblocking write end of an
anonymous pipe. A dedicated sender confirms confinement with a fixed
`ready` record, then publishes failure and panic metadata in bounded
512-byte frames. Producer queue capacity is 32 records. The Host stops the
log reader on malformed frames, oversize records or more than 500 frames in
its one-second receive window. Loss affects log coverage. FD 202 remains
the separate data-free performance lane.
On the startup stream the Host sends its build
identity, protocol version, plugin id, a fresh 32-byte nonce and a process
epoch. The Worker answers with its own identity, protocol, plugin, provider
and operation catalog and echoes the nonce and epoch. A matching build and
protocol add the private payload fingerprint to the Hello. When the request
names a different build or protocol, the Worker reports its own identity in
a Hello the earlier Host can read, then exits.
The Host compares those values against the launch request and the admitted
description. A mismatch publishes `workerIdentityMismatch` and requires
repair. Changes to the build identity or private payload contract require a
paired build. A changed operation catalog requires an application restart
to read the new description. Five seconds cover spawn, Hello
and both lane handshakes: a timeout is `workerHelloTimeout`, a spawn failure
`workerLaunchFailed` (both retryable), a malformed Hello or early exit
`workerProtocolFailure`; every failure kills and reaps the process group.

Before it reads the startup request, the Worker confines itself with a
Seatbelt profile
([ADR-0167](decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md));
if it cannot, it exits (`confinementUnavailable`) and the Host sees an early
exit.
- First it loads what it can no longer reach afterwards: the system's TLS
  trust roots, for a plugin with the remote transport.
- The Host creates a unique 0700 scratch directory before spawn and passes
  its exact path and descriptor. The Worker verifies their no-follow identity,
  directory kind, uid and mode before confinement. Queries spill only there.
  The Host retains cleanup ownership until the leader is reaped and the process
  group is empty, including failed startup and SIGKILL. Cleanup traverses held
  descriptors without following links; replacement/moved roots and bounded
  failures remain reported obligations. Each attempt has 16,384 work checks,
  depth 32 and a two-second cooperative deadline. Host-crash orphan recovery
  is not implemented. [ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
  records this candidate contract and its separate native gates.
  Shutdown completion follows Worker joins and outstanding tasks, not the
  initial admission fence; concurrent shutdown callers join that completion.
  The native shell also joins synchronously on final `Exit`, since AppKit Quit
  can skip `ExitRequested` and process exit does not run Rust owner Drop.
- The profile denies by default beyond Apple's `system.sb`. Files are
  readable and writable only in the scratch directory and wherever a sandbox
  extension it holds allows.
- A plugin whose catalog declares remote reads also gets name resolution and
  outbound connections; a local-only plugin gets no network.
- Standalone sources arrive as descriptors. A table source also carries a
  read-only extension for its exact root; adapters use bounded no-follow
  descriptor-relative member operations. Generate holds its separate
  read-write output extension. Ambient paths outside these grants and scratch
  remain denied. The extension covers a subtree at process scope, so Session
  isolation and captured-inventory restrictions also need cooperative gates.

Host and Worker then speak tonic/prost gRPC over two private inherited Unix
streams: the control lane (Hello, lane watch, the
[Job channel](#the-job-channel), Session and owner release, revocation, policy,
shutdown) and the bulk lane (Hello, lane watch, staged input, result fetch,
retained projections). There is no TCP port, socket path or reconnect. The
fourth inherited descriptor is a Unix datagram socket, the descriptor lane:
immediately before submitting a local Open the Host sends the source descriptor it opened
there, as `SCM_RIGHTS` with a fresh 32-hex-digit ticket as the datagram's
only bytes, and the Open's grant names the ticket. The Worker claims it when it
authenticates the Submit, before functional admission, and keeps at most 64
unclaimed descriptors. Both source/output rights are owned by a move-only
claim guard, so every early refusal closes them. A grant whose ticket is
missing or unknown is refused. Preparation retains descriptors only in the
Host, with already minted bounded tickets; its move-only value is bound to
the original connection and is consumed by one Submit attempt. Local failures
and unsubmitted Drop leave no remote right. Ambiguous delivery/Submit failures
fence the epoch for actual supervised reap. Each
connection has its own epoch; loss of either lane, the process or a protocol
invariant fences that epoch with every Job and Session handle bound to it, and
old-epoch messages stay invalid even when a private id repeats. These checks
detect mixed builds; they are not code signing or Gatekeeper acceptance.

| Status | Meaning |
| --- | --- |
| `notStarted` | Admitted, no process; the first authorized request starts it |
| `starting` | One spawn and Hello in progress; concurrent requests join it |
| `ready` | The current epoch and both lanes accept declared work |
| `failed` | Description, launch, protocol or the epoch failed; recovery says cleanup pending, retryable or repair/restart required |
| `stopping` | Application exit fenced new work and is draining the Worker |

Rendering, hover, the Status Bar, Settings and recognition never start a
Worker. A waiting request keeps its Window, submission identity, frozen
authority and cancellation; a startup failure completes each waiter with its
typed outcome. Retry is offered only for `failed/retryable` with the exact
Entry State Revision, waits until the old process group is reaped, re-describes
nothing, and mints a fresh epoch. It restores Callability only: it never
replays Jobs, rebinds Sessions or regenerates output.

The Host publishes one bounded capability directory
(`prisena-format-capability-directory-v2`: at most 32 Workers, 512 Function
implementations, 64 diagnostics, 1 MiB; no paths or process ids) with a
monotonic revision. Every realm (main and Editor Windows) subscribes before a
full read, applies only newer revisions and rereads on gaps; a sync failure
makes Functions unavailable rather than falling back to the compiled bundle
(`src/formats/frontend/store.ts`). The Status Bar summarizes Worker
availability and opens the non-modal Retry panel.

The native directory and application-settings event callbacks are registered in
the owning Window's IPC realm. An Editor, including a warm document before its
projection connection, subscribes through its retained Owner bridge: only these
two event names are admitted, with the exact child Window authenticated and at
most five subscriptions per Editor. Three settings consumers, the directory
store and an optional Settings view fit that bound. Each child still decodes
the generated payload and owns its stores; forwarding lasts for the window,
independent of projection reconnects. Close/dispose stops forwarding and
unlistens once even if installation finishes late; cleanup rejection reaches
the existing window error surface. No new command or Tauri permission is added.

### Jobs and events

Open, live reads, Query and Generate are Worker Jobs; retained projections are
synchronous, zero-source-I/O calls with their own capacity. A Job moves
`queued` → (`awaitingCredentials`) → `running` → (`canceling`) → `succeeded`,
`failed` or `canceled`; each accepted Job freezes its policy snapshot, and
settings changes affect only later admission. One Session has at most one
unfinished Query; one Window at most one unfinished Generation Request.

Within each Operation class, pending owning Prisena Windows rotate, with FIFO
inside a Window. An Editor Window uses its Workspace's owner Window and adds
no fairness bucket. Each class keeps only its pending Windows and one bounded
last-started cursor, including across an empty queue; cancellation and release
remove empty buckets. A remote Job's credential wait takes its existing slot
and permit and counts as a start. Classes retain independent capacities and
eligibility, and policy changes do not preempt running Jobs. Rotation does
not shorten the wait behind a long running Query in the only Query slot.
The operation contract's `oldest-eligible-capacity-scheduling` semantic
revision v2 names this rule; protobuf remains v3.

Terminal `WorkerJobTiming` snapshots retain `execution_micros`,
`finalization_micros` and `private_result_bytes`, and may carry these fixed,
optional coarse phase durations. All durations use the Worker's local
monotonic clock, in saturating `uint64` microseconds. They include waiting
within the measured call; they are not engine CPU time, distributed timestamps
or a partition of the entire Job. An unentered or unavailable phase stays
absent; an observed duration below one microsecond may be zero. The first
adapter report for each closed phase wins. The fixed terminal accumulator allocates
nothing and takes no lock. Enabled streaming additionally enqueues each record,
without a lock, for the Worker's diagnostic thread, the only sender; diagnostics
never change the Job result.

| Optional field | Measured portion |
| --- | --- |
| `open_source_micros` | Descriptor attachment and source revision (`fstat`); remote source setup without local descriptor attachment |
| `open_read_micros` | Parquet footer/metadata and optional index reader calls, including source wait; CSV bounded source reading |
| `open_decode_micros` | Metadata load elapsed time minus those reader calls: Thrift decoding, metadata validation and Arrow schema/setup |
| `open_capture_micros` | Coarse Page structure capture, retained-accounting and Overview assembly; no probe in `check_live` or cancel drain |
| `open_document_micros` | Inspection Document construction and private reply encoding |
| `query_queue_wait_micros` | Runtime admission to execution slot/permit acquisition, before any credential wait |
| `query_plan_micros` | `sql_with_options` plus `create_physical_plan`; parsing and logical planning are not split |
| `query_execute_micros` | Executed-plan stream creation and draining |
| `query_encode_micros` | Arrow IPC body and JSON header/frame encoding |
| `query_metrics_micros` | Terminal metrics and bounded executed-plan evidence collection from the exact executed physical-plan `Arc` |

The Parquet metadata loader interleaves source reads and decoding, so the
read/decode split preserves its existing calls and ranges and measures the
remaining metadata work as a coarse residual, not pure Thrift CPU time.
Query metrics include the existing terminal plan formatting/projection that
collects those metrics. Completed scopes may survive a later failure or
cancellation; phases never reached remain unavailable. A Query canceled before
it acquires its permit has no queue-wait observation. Plugins lacking a phase
omit it. The development CSV plugin reports source attachment/revision,
bounded source reading and document construction; it has no Parquet metadata
decode or Page capture phase. These fields travel only on the existing bounded
terminal Job channel; they add no message, result fetch or protocol semantic
revision.

`dispatch_format_operation`, `dispatch_format_query` and
`dispatch_format_generation` take a `tauri::ipc::Channel<FormatJobEvent>`
beside the request (private payloads are nested JSON objects). The Host
submits the Job on its connection's [Job channel](#the-job-channel), which
accepts or refuses it outright. The reply is `{jobId}`, the Host Job it
submitted; a refusal is the command's error and pushes nothing. Every event
names that Job. The Host then pushes, in order:

| Event | When |
| --- | --- |
| `submitted {jobId}` | Once the Host knows the Job |
| `progress {jobId, state, phase?, completed?, total?, generation counters}` | Whenever a nonterminal reading differs from the last one pushed |
| `completed {jobId, workerTiming?}` | The Job succeeded; its result is ready to fetch |
| `failed {jobId, code, subject?, diagnostic?, detailOmitted?, workerTiming?, resultAvailable?}` | The Worker's failure and optional bounded public detail, or the Host's own failure when it can no longer follow the Job |
| `canceled {jobId, resultAvailable?}` | The Job was canceled |

An SFTP/FTPS Open Copy ([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md))
starts as a Host stage on the same Channel, before any Worker Job exists:
after `submitted`, `progress` carries the Host-only state `copyingSource`
with `completed` and `total` as exact decimal byte strings, at most four per
second. The Worker Open that follows keeps the same `jobId` and sends no
second `submitted`. A copy that fails ends in `failed` with an
`OpenCopyFailureCode` and subject `capturedCopy`; a canceled one in
`canceled`. Worker state forwarding never emits `copyingSource`.

Exactly one terminal event ends the stream. `resultAvailable` is present,
and true, only when a failed or canceled Query kept partial Run Evidence: its
result is then claimable as a completed Job's is, the Run's envelope beside
an empty Results object and its evidence segment
([Results and acknowledgement](#results-and-acknowledgement)). A Host failure
never states it. `workerTiming`
(`FormatJobWorkerTiming`) forwards the Worker's own diagnostic timing from the
terminal snapshot: `executionMicros`, `finalizationMicros`,
`privateResultBytes` and the ten optional Open/Query phases listed above,
under their camel-case names, numbers only. Each is present when the Worker reported
it within its bound (one hour per duration, 1 GiB for bytes, the plugin performance record bounds)
and omitted otherwise; with none in bounds, or from a Host failure or a
canceled Job, the field is absent. It never changes the Job's state, result or
order, and it is forwarded whether or not a diagnostics gate is on; only the
development build's Status Bar line reads it
([Shutdown and diagnostics](#shutdown-and-diagnostics)). A saturated duration
is outside the bound and omitted. The line places Query queue wait before
execution, and shows observed phases inside the execution reading; these
coarse measurements are not additive totals.

The watch (`src-tauri/src/job_events.rs`) runs one task per
Worker connection epoch. It reads its Jobs at once when one joins, whenever
the connection's Job channel pushes a snapshot, and at least every 150 ms; a
reading is the snapshot last pushed and costs no call. It answers credential
requests on the channel and pushes changed readings. The Host hands out only
the current readiness nonce, once per attempt, retaining its answered claim
even while an older pushed request is still readable. That claim is one bounded,
non-secret nonce per retained Job; pending handles stop authorizing an answer
when it completes. A new current nonce can claim a fresh attempt. Each credential
answer
(resolve, then supply) runs as a task the connection's watch owns, so a slow
resolution holds back no other Job's events: the watch answers each
readiness attempt once, settles answers in its own loop, and abandons the
answer of a Job that leaves the watch (canceled, its Window closed, its
connection lost): a resolution still pending is dropped, so nothing is
supplied for it. Every remote Job asks, one on an anonymous connection too; a
local Job never asks. A dispatch is never resubmitted. Cancellation is
`cancel_format_job`, sent on the Job's channel; the outcome is the Job's own
terminal event. A cancel asked for before the
Host names the Job is sent as soon as it does. `src/api/formatOperation.ts` is the one client
(`runFormatJob`): it validates every event and its order, resolves on
`completed` and rejects on `failed` or `canceled` with the Host's code, and
the failure states `resultAvailable`. The WebView does not read a Run's
segment yet: the Query client discards a failed or canceled Run's
evidence-only result as soon as it learns of it, so its staged evidence is
released at once rather than when it expires.

### The Job channel

[ADR-0168](decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)
carries each connection's Jobs on one ordered bidirectional stream,
`RunJobs`. It is the only way to submit a Job and to read, cancel, answer and
settle it; results, and a Query result's evidence chunks, still come from the
bulk lane's `FetchResult`. Neither side keeps a submission ledger.

- **Requests.** `JobRequest`s are numbered in increasing order: submit,
  credentials, native Reader range supply, cancel, acknowledge, discard and
  release. A request other than submit may name only a Job this channel
  submitted. Reader range supply has its own typed fixed grant and physical
  SCM_RIGHTS claim before rejection; it uses no AWS credential material or local
  file source field. It currently always refuses source installation; genuine
  native source/current-readiness/original-payment admission remains required.
- **Answers.** The Worker answers each request with one `JobAck`, in request
  order: the accepted `ControlAck`, or a rejection with its gRPC status code
  and message. A submit's answer names its new Job.
- **Snapshots.** Between answers the Worker pushes each of the channel's Jobs'
  snapshots when they change. A successful result's SHA-256 (of its exact
  bytes) and its envelope's JSON are prepared on the Worker's blocking pool
  before finalization takes the runtime's state lock; the checks against the
  Job's state (identity, policy, coverage, budget, source, cancellation,
  Session, publication) still run under it, so a cancel or source fence that
  arrives meanwhile still wins. Finalization checks the prepared envelope's
  actual byte length (at most 60 KiB) and its value/route rules without
  encoding it again. A large result therefore no longer
  holds up the channel's other answers and snapshots for its digest, and the
  reported `workerFinalize` still includes the preparation. The snapshot
  showing a Job finished with no result left to claim or discard is its last.
  A failed or canceled Query that kept partial Run Evidence finishes with that
  evidence available to claim, so its last snapshot follows the claim,
  discard or expiry. Until it is sent the Worker keeps the Job; after that it
  reaps it, and a request naming it is answered as for any unknown Job.
- **Release.** Release, and the end of the channel, give a Job up as an owner
  release does: cancel it if unfinished, discard its available result.
  Ending the persistent channel also retires the descriptor inbox, including
  unread rights, and fences the epoch. Ordinary Job refusal/cancel keeps the
  channel; a new channel does not resume a failed epoch.
- **Message budget.** Every request, answer and snapshot is one control
  message of at most 64 KiB (`CONTROL_ENCODED_MESSAGE_BYTES`), and one that
  does not fit would end the channel, so the variable fields are budgeted
  against it. The contract derives each bound from the message, and the
  contract and Worker runtime tests encode the widest message of each kind:
  - A result snapshot carries one Query Run or Generation result envelope of
    at most `MAX_RESULT_ENVELOPE_BYTES` (60 KiB): the message less a 4 KiB
    reserve (`RESULT_SNAPSHOT_RESERVE_BYTES`) for the rest of the snapshot,
    which takes under 2 KiB at its widest. The Worker validates an envelope
    against the budget before it reports it, a Generation's before its
    publication claim, and the Host fails the connection on one past it, as
    on any malformed result.
  - A submit carries its private request inline up to 32 KiB
    (`MAX_INLINE_PRIVATE_REQUEST_BYTES`); a larger one is staged on the bulk
    lane first. A Query submit also carries its settings snapshot, at most
    24 KiB (`MAX_QUERY_SETTINGS_SNAPSHOT_BYTES`): the message less the inline
    request and an 8 KiB reserve (`QUERY_SUBMIT_RESERVE_BYTES`) for the rest
    of the submit, which takes under 2 KiB at its widest. That bound is per
    field, and above the widest snapshot a declaration admits (64 settings,
    each key and choice at its bound: about 21 KiB). The whole message is a
    separate check: the Host measures each submit as the channel will send
    it and, while preparing it and before staging anything, refuses one past
    the message as `payloadTooLarge` (`job-request`); the connection stays
    live.
  - Credentials at their widest (an 8 KiB access key, a 16 KiB secret and a
    32 KiB session token) fit one message.
- **Failure.** A channel Job's reading is local and cannot time out, so the
  multi-step observation recovery of
  [ADR-0162](decisions/0162-recover-known-job-observation-timeouts.md) is gone.
  - A connection has at most one open channel.
  - Request numbers that do not increase, a wrong call context or any end of
    the persistent channel fence the Worker. Fencing is distinct from clean
    drain; active owners remain subject to process termination/reap.
  - The Host fails the connection when the channel ends while the connection
    is live, when the Worker answers out of order or reports a Job the channel
    does not report, and when a request goes unanswered for the control
    timeout.

`WorkerConnection::submit_on_channel` submits a prepared Job and returns a
`HostChannelJob` once the Job's first snapshot has arrived. The handle reads
the latest pushed snapshot, waits for the next, and sends the Job's requests;
dropping it before the Job settles releases the Job.
`PreparedHostJob::with_source_descriptor` / `with_output_descriptor` attach
the exact opened rights locally. Submit refreshes staged input and opens the
channel before delivery. A second attempt is `Conflict`; using another
connection is `PermissionDenied` before consuming or sending the original
rights. The connection holds at most 64 prepared source/output rights, shared
across its preparations; dropping each local descriptor returns that slot. This is
a retained-right bound, separate from total process FDs and source/memory
budgets. Releasing a source grant takes its FD/extension ownership away from
retained terminal Job records; already issued file holds survive until their
last Drop, while new acquisition fails.
`WorkerConnection::job_changes` changes with every pushed snapshot and when
the channel ends; the shell's watch waits on it. The Host crate's
`src/operation/job_channel/tests.rs` runs it against the real Worker runtime.
Its ignored probe measures each Job's latency and control-lane bytes on the
channel:

```sh
python3 scripts/probe-plugin-runtime.py --stages channel --output target/probes/channel.json
```

### Operation failures

[ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md) adds public
detail without changing the meaning of existing failure codes or source fences.
`OperationFailureV1` carries `code`, `subject`, optional `diagnostic` and
`detailOmitted`. [ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md)
adds optional `origin`, `developerDetail` and `developerDetailOmitted`.
An origin is a first-party repository-relative source location of at most
160 ASCII bytes. A missing location stays absent, including on a Host refusal
without a Worker observation. A diagnostic has a closed `stage` (`planning`, `execution`,
`projection`), `message` and `truncated`. Its message is at most 2 KiB of UTF-8;
truncation ends at a character boundary. Controls other than tab, CR and LF
refuse detail. Omitted detail and present detail cannot coexist.

Current Query detail comes only from typed DataFusion SQL-parser or SchemaError
leaves. The producer unwraps at most 16 Context/Diagnostic/Shared wrappers or
singleton collections, excluding wrapper prose and backtraces. It forwards no
arbitrary Plan, Execution, Internal, IO, object-store or External error string.
Unclassified planning errors and execution errors retain the existing fixed
code; the source guard's recorded failure still takes precedence. Engine text
is not translated. There is no structured SQL span or editor-range contract.

A retained projection preserves the adapter's failure in marked protobuf gRPC
status details. The Host validates it before adding `operationFailure` to the
existing `SelectedHostError`; the outer code/subject remain compatible.
Unmarked status text is not domain evidence. Malformed marked failures fence
the connection on either the initial RPC or stream; invalid Job diagnostics
are rejected by the channel's admission and also fence. A valid domain refusal
does not fence the Worker. Both the failed event and the command-error envelope
use Rust-generated frontend validators plus UTF-8/coherence checks.

Before pushing a snapshot, the Worker measures it against 64 KiB. One that
does not fit loses Developer Detail first and sets `developerDetailOmitted`.
If still oversized it removes the public diagnostic with `detailOmitted` set.
The original code, subject and observed origin stay. If it still does not fit, the channel ends with
`ResourceExhausted`; large successful envelopes are not fragmented, so a
result envelope is held to the budget that keeps its snapshots within the
message (see [the Job channel](#the-job-channel)).
The UI marks truncation and omission explicitly; performance logs carry no
diagnostic message. See [verification](research/plugin-operation-diagnostics-acceptance-20261003.md).

The Worker's compile flag and the actual source grant gate Developer Detail.
Only known local authority or a source-free Generation qualifies. The Host
independently requires a development selection and a local-only admitted
catalog, and strips the developer fields before retaining product snapshots
or projection errors. Developer Detail is bounded to 2 KiB of UTF-8.

### Results and acknowledgement

Query and Generation contract validators check typed values and their route.
The Worker bounds the actual prepared envelope JSON (at most 60 KiB), and the
Host bounds the received bytes before decoding. Contract validation does not
serialize the envelope again to measure a copy. Generation also checks its
encoded envelope before claiming publication, so an oversized result cannot
publish outputs.

`fetch_format_job_result {jobId, payloadKind}` returns one raw response,
`[u32 big-endian envelope length][UTF-8 JSON envelope][payload]`: the
envelope (`FormatJobResultEnvelope`: `workerJobId`, `payloadKind`,
`payloadBytes`, `publishesSession`, optional `queryRun`/`generationResult`) at
most 1 MiB, the payload at most 64 MiB, a JSON payload checked as JSON and a
binary payload passed through untouched. `project_retained_format_evidence`
answers with the same framing. Fetch is repeatable before settlement while the
result is retained; after settlement it is unavailable. An absent one is
`formatPluginResultUnavailable`. The client then
acknowledges (`acknowledge_format_job_result`; for an Open this attaches the
Session, for a generation it installs the published binding) or discards
(`discard_format_job_result`) what its decoder refused.

A Query Run's result may have a second part, its Run Evidence segment
([ADR-0181](decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)):
the NDJSON records of [the record contract](#query-plan-evidence-and-shortfalls)
that the Worker staged when the Run ended. Its result reference states the
segment's identity, `EvidenceSegmentReference` (`encoded_bytes`, `chunks`,
`segment_sha256`), beside the Run's envelope, whose `evidenceSegment` states
the same length and chunk count — the Host refuses a result whose reference
and envelope disagree; no other class's result has one. Every started Query
stages a segment, unless its Worker's staged evidence admitted nothing of it:
a succeeded Run's result then has no segment reference and its envelope
states no byte and no chunk, every plan phase named not kept for staged
evidence.

- **Chunks.** The segment is cut into chunks of exactly 1 MiB
  (`EVIDENCE_CHUNK_BYTES`), the last one shorter: at most 528 MiB in 528
  chunks (`MAX_EVIDENCE_SEGMENT_BYTES`, the widest 512 MiB per-Run budget
  plus 16 MiB of plan phases). Chunks follow no record or UTF-8 boundary;
  only the joined chunks decode.
- **Fetch.** `FetchResultRequest.evidence_chunk` names one chunk, fetched as
  its own transfer on the bulk lane. The Worker serves each chunk once, in
  order, and only after a completed transfer of the Results object, which
  stays fetchable again; a repeated, out-of-order, out-of-range or released
  chunk is refused as a failed precondition, and the connection stays live.
- **Verification.** The Host holds each chunk to the exact length its
  reference implies and keeps a running SHA-256 of the segment. It hands each
  chunk to its owner as it arrives and keeps none of them, and it returns the
  last only once the whole segment matched the reference's length and
  digest; a Worker whose segment does not fails its connection, as any
  malformed result does. A chunk that cannot be delivered ends the delivery
  for good (every later one is `evidence-interrupted`, with no retry), and
  the Results stay claimable.
- **IPC.** `fetch_format_job_result {jobId, payloadKind: "binary",
  evidenceChunk}` returns one framed raw response: the
  `FormatJobEvidenceChunkEnvelope` (`workerJobId`, `payloadKind`,
  `payloadBytes`, `ordinal`, `offset`, `finalChunk`), then the chunk's bytes.
  A chunk asked for as `json` is `formatPluginResultRequestInvalid`; one
  asked for before the result is fetched, out of order or twice is the
  Host's refusal (`result-not-fetched`, `evidence-chunk-order`); one asked
  for after settlement is `formatPluginResultUnavailable`.
- **Settlement.** One acknowledgement or discard settles both parts. Its
  receipt names the segment, so a retried receipt for another segment is
  refused. Settling during a delivery hands nothing more out.
- **Interrupted Runs.** A failed or canceled Query that kept partial
  evidence ends with an evidence-only result: an empty Results object beside
  the segment and the Run's envelope, whose `resultPayloadBytes` is 0 (its
  timing states no `privateResultBytes`). The Worker installs it with the
  terminal state, so the terminal snapshot already shows it available and
  the Job's `failed` or `canceled` event states `resultAvailable`. A Query
  canceled by its owner's release, a revoked source or shutdown keeps
  nothing. The Host refuses a failed or canceled Job's result of any other
  shape, and evidence from any class but a Query.
- **The WebView's claim.** `claimFormatJobSegmentedResult`
  (`src/api/formatOperation.ts`) fetches the Results frame once, decodes it,
  then fetches chunks 0 to n − 1 once each, in order, and settles both parts
  with one acknowledgement; a failed or canceled Job whose event states
  `resultAvailable` is claimed the same way, its empty Results object first.
  Nothing is polled or refetched. A Results frame that does not decode is
  discarded and the Run fails as before. Once it decoded — or, for an
  evidence-only result, once the terminal event named it — a chunk the Host
  refuses or one that fails validation ends the delivery, the plan phases
  that arrived whole are kept, every observation is dropped and the capture
  is `notKept` (delivery interrupted, stating whether the Worker stopped, a
  chunk could not be fetched or one failed validation); a cancel during
  delivery is `notKept` (canceled while keeping) and reaches no Host
  command; closing the Run Tab releases the Job, fetching nothing more,
  discarding it and publishing nothing of it — the Run ends as its Worker
  reported it, a record only. The acknowledgement still decides (ADR-0163):
  a refusal, such as `permissionDenied` for a revoked Connection, or a
  disposition that does not confirm fails the claim, and the Run with it;
  only a Worker lost before it confirmed — refused as `workerEpochFailed`, or
  answered `unavailable` once the delivery met that refusal — installs the
  Run without a receipt (#654 Q5). A result that states no segment fetches
  no chunk: its acknowledgement settles the Results alone. The Plan view
  names each phase the Worker could not keep, once, with the bound it did
  not fit, apart from phases whose delivery stopped. Every other result — an
  Open, a page, a rows window, a generation — keeps the strict rule: it is
  installed only when its acknowledgement confirms (ADR-0163).
- **Staging.** The per-Run metrics budget (`runMetricsMib`, frozen with the
  Job) counts every byte of a segment but its plan phases (the head, the
  operator, observation and summary records, and the end) and refuses a
  segment whole, never a truncated part. The plan phases are bounded
  together at 16 MiB (`MAX_EVIDENCE_PLAN_SECTION_BYTES`, the bound the
  retired V2 Results header held its plan evidence to) besides each phase's
  own limits; a phase that would pass it is not kept. The Worker-wide staged
  evidence limit (`stagedEvidenceMib`) counts every byte of every segment
  waiting to be fetched — head, plan phases, metric section and end, each
  chunk at its exact length — and a segment is sealed only when the ledger
  admits all of it at once, so nothing staged passes the limit: a Run it
  refuses keeps less (its plan phases without its metrics, then fewer
  phases, then no segment), stated in its envelope (ADR-0183). Nothing is
  reserved at admission, so the limit never turns a submission away and
  never fails a Run; lowering it evicts nothing staged, and nothing more is
  admitted until enough is released. The settings constraint
  `run-metrics-fit-staged-evidence` keeps the limit at least 16 MiB above
  the per-Run budget, so a segment at its full budget always fits an empty
  pool; a Settings Document saved before that rule still reads, its Jobs
  freezing the pool less 16 MiB as their budget
  ([Application Settings](APPLICATION_SETTINGS.md#run-evidence-budgets)).
  The resource report states the staged bytes as `staged-evidence-bytes`.
  A staged segment goes with its result's acknowledgement, discard, owner
  release, revocation or unclaimed expiry.

A Window forgets a Job once nothing about it is left to settle: it finished
without a result, its result was acknowledged, discarded or attached, or the
Job's frozen `unclaimedResultSeconds` (default 600 s) have passed since the
Host read it terminal, by which time the Worker has expired the result. The
watch forgets for each Window it reads, and the acknowledge and discard
commands once they settle a result (`Workbench::forget_settled_jobs`). A
result still waiting for acknowledgement keeps its Job. Dropping the last
record of a Job that had not settled releases it on the Worker.

Successful acknowledgement transfers payload ownership to the Workbench; the
Host drops its fetched raw bytes, including Open, Preview, Query and Generate
results. Decoded pages, windows and immutable Runs keep their existing frontend
owners and remain available after Worker loss. Session source authority and the
current published-generation binding are retained separately from payloads.

To answer a retried acknowledgement or discard after the Window has forgotten
the Job, each Window keeps the exact settlement receipt for at most 120
seconds from its first settlement, bounded by 4,096 entries and 8 MiB of accounted metadata.
Eviction is FIFO and retries refresh neither order nor expiry. The cache owns
no payload or Worker connection. An old Open/Generate receipt can be returned
without recreating a Session or replacing a newer generation binding; source
revocation and owner checks still apply. An expired or evicted receipt is
unavailable, never a reason to repeat publication.

The client fetches and decodes once, then makes at most three attempts to
reconcile that Job's acknowledgement/discard only for an uncertain transport
failure or the exact native control-timeout category. Explicit refusals,
unavailable receipts and malformed replies are not retried. Native cache byte
counters describe owned encoded/structured contents, not process RSS or a
whole-application memory ceiling. See
[ADR-0163](decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md).

### Sessions

The Worker mints the Session id inside its epoch; the Host stores one
Window-owned opaque handle bound to the Worker, epoch and producer. Attaching
an Open result reserves the handle for the exact live Opening and settles at
most one attachment; a closed owner or a decode failure releases only the new
Session. Session-derived work always resolves through the Session's producer
and epoch, never the new-request default. The Workbench releases a Session
once, when the last File or Run Tab referencing it closes
(`close_format_session`); the Host drops the handle and releases in the
background, and slow release never kills a shared Worker. Epoch loss marks
every matching Session lost: pending reads are rejected, delivered pages,
windows and Runs stay as labelled last-delivered evidence, reports become
`lastReported`. Explicit Reopen and Open Latest install the retained source
under a new Opening (`reopen_session_source`) and create a fresh Session in
the same slot, keeping only the SQL draft and validated route; Retry alone
restores no File.

### Shutdown and diagnostics

Application exit enters `stopping` and fences new start, Job and Retry work.
Each started Worker's lane shutdown cancels every unfinished Job and waits up
to the largest frozen cancel-drain budget; the Host then sends Shutdown on
the startup stream, and a Worker that has not stopped cleanly within a 2 s
grace has its process group killed and the child reaped.

The Host keeps bounded Worker Log lifecycle records by launch attempt
([ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md)). A
verified start attaches the exact Worker Epoch to that attempt. The log
records launch failures, loss of process or lane, and the exit code or
signal actually reaped. It records when the Host requested a cleanup signal
before reaping. A missing status remains missing. The current and previous
attempt each retain at most 512 fixed-form records. Ended attempts are
inaccessible after 15 minutes and are released when next consulted or
replaced. Reading the log cannot delay supervision. The log has a native
snapshot interface at this stage.

Failure records preserve operation, stable code and subject, and the
observed Failure Origin. The native panic hook also reports a location and
the callback's scope when available. The log carries neither the original
panic payload nor an error chain. Worker-local Job and Session references are
observations under the Host's launch attempt. A projection record names the
Session and operation. Its exact invocation is not identified by the pipe.
The Worker reports observed sender loss when another frame can be sent and can
lose queued records at process exit.

`read_worker_log` returns at most 64 rows and 64 KiB of encoded JSON. A cursor
is specific to the selected launch attempt. The initial read can name the
exact Worker Epoch, including the retained previous attempt. A verified
exit may appear as a `workerExited` diagnostic beside the capability entry's
protocol failure.
Loss or Host cleanup without a prior observed exit leaves the additional
explanation unavailable. A Job or projection row is visible only to its
owning Window on the matching Worker Epoch. The Workbench keeps up to 512
failed Job correlations and 256 KiB of approved details through settlement.
`export_worker_log` takes one authorized attempt through the native save
panel and writes at most 1 MiB. Log files are written on explicit export.

The Workbench's shared **Failure details** shows the Job, code, subject,
observed origin, and the two explanation fields when recorded. The Copy
action includes those same fields. Failed Jobs carry the Worker binding
from their original watch. A retained projection uses its owning Session's
binding. **Open Worker log** uses that exact Epoch. If the attempt ages
out, the pane offers the latest attempt as a separate choice. The Status
Bar's Format Workers panel also opens the log without a failed Job.

With the developer opt-in `PRISENA_TRACE_PLUGIN_PERF`, bounded timing records (no values, SQL or
paths) cover the WebView stages
(`dispatch`, `jobEvents`, `firstJobReading`, `terminalObserved`,
`resultBridge`, decode, `ack`, cancellation, render), the native ones
(`nativeDispatch`, `nativeWatch`, `nativeFetch`, `nativeCancel`) and the
Worker's reported `workerExecute` and `workerFinalize` timings, the optional
`workerOpenSource`, `workerOpenRead`, `workerOpenDecode`, `workerOpenCapture`,
`workerOpenDocument`, `workerQueryQueueWait`, `workerQueryPlan`,
`workerQueryExecute`, `workerQueryEncode` and `workerQueryMetrics` coarse
durations above (each present stage emitted at most once per Job), plus
per-process lane byte counters that attribute nothing to a single Job
([diagnostics record](research/plugin-performance-diagnostics-v1.md)).
The Worker carries fixed terminal timing observations as before; the
environment flag controls opt-in Host stderr emission, which remains bounded
and admits no source paths, SQL, data values or raw errors.

The WebView keeps `pluginDecode` as the producing decoder's total span.
Its opt-in subdivisions preserve the existing validation/refusal order:

| Performance stage | Observation |
| --- | --- |
| `envelopeParse` | Outer framed-response UTF-8/JSON parse after `resultBridge`, before payload claiming; `bytes` is the envelope byte length |
| `envelopeValidate` | Generated `FormatJobResultEnvelope` validator, before payload claiming; not the subsequent envelope/payload coherence checks |
| `pluginValidate` | Generated Open document or Query/Preview header validator inside `pluginDecode` |
| `pluginModel` | Post-validator model construction, request/evidence consistency checks and freezing; disjoint scopes are summed into one record, excluding separately timed Arrow work |
| `tabularDecode` | `tableFromIPC` and Arrow/header row, coverage and schema agreement checks; `bytes` is the complete private tabular frame, `calls` is its actual Arrow batch count |
| `gridFirstVisible` | Job start to a layout-effect commit with at least one delivered row intersecting a nonempty grid viewport; DOM evidence, not paint time |
| `scrollGesture` | First processed scroll event through 150 ms quiet, capped at 5 s; `calls` counts viewport updates and `safeCode` is the closed kind `runResult`, `preview` or `document` |
| `scrollGestureFrameGapMax` | Maximum local rAF gap during that gesture, with callback count in `calls`; hidden/unavailable/no-frame samples are failed observations, not zero-latency successes |

The binary header's UTF-8/JSON parse is `jsonDecode`. Model and Arrow scopes
may be disjoint so that the original refusal order remains intact; their
subtotals are not a new total or an engine CPU measurement. Each reached
decode subdivision records once for that claim, including a failed validator
or model check, without changing the result or its acknowledgement rules.
Missing diagnostic context takes no diagnostic clock readings or schedules.

Grid probes reuse the bounded render-probe lifecycle (eight pending surfaces,
10 s expiry). `renderCommit` describes the Run page's first commit of its
delivered evidence; a Run page that opens on another view than its Rows,
empty rows, a hidden grid or an unobserved realm never claims
`gridFirstVisible`. Detached Editor Window commits currently do not hand off
owner-realm grid probes; those expire as unobserved. Diagnostic visibility
inspection reads at most 64 clipping ancestors and 64 candidate rows in the
calculated visible band, retaining no geometry; deeper trees stay unobserved.
Each child layout commit rechecks the live probe before reading visibility
geometry, including child-only scrolls after completion or ten-second expiry.
Scroll sampling is local to the mounted UI realm, with at most four active
gestures and 4,096 rAF
callbacks per gesture. Unmount cancels a partial gesture.
Each mounted grid reuses its diagnostic context within one enabled period.
Off and capture-generation replacement synchronously cancel active scroll and
Job-frame samplers plus pending grid/result/feedback render probes, releasing
their rAF/timer handles without another scroll, callback, clock read or flush.
Contexts carry a non-reusable frontend lifetime token; queued old callbacks cannot
record into or expire probes in a new capture period. Unchanged enabled state and
generation preserve gesture aggregation. The development Status Bar alone does
not enable this opt-in scroll sampler. Development presentation probes newly
started while capture is already Off retain their independent enablement;
an Off/on or generation transition still retires every preceding probe.
No record includes scroll offsets or cell content. The V1 ring remains bounded; capture adds generated typed raw-segment commands
and runtime gates, with no new permission, setting persistence or upload.

A development frontend (Vite's dev server: `bun run dev`, `bun run
dev:browser`) also shows one Status Bar line in each Workbench Window
(`src/diagnostics/`), which `PRISENA_DEV_STATUS=0` and every build remove
([build](BUILD.md#development-performance-line)). Each operation's last
attempt contributes the WebView stages above that it measured (`terminalObserved`,
`resultBridge`, `jsonDecode`, `pluginDecode`, `statePublish`, `renderCommit`,
`firstFrameOpportunity`), the terminal event's `workerTiming` and the result
size; the Window's own animation frames contribute the last second's callback
count, nearest-rank p95 and longest interval, and the intervals over 16.7, 33
and 50 ms. The publishing callback belongs to this latest one-second window,
so a long stall appears on the first resumed callback. The Window retains at
most 1,024 callbacks; a window containing a dropped callback reports its
statistics as unavailable. The store retains four attempts per operation,
ordered by their original context, and late publication of a retired attempt
cannot replace the latest one. The contexts that feed it hand every observation to the opt-in log
unchanged, so `PRISENA_TRACE_PLUGIN_PERF` records and stderr output are the
same with or without the line; the line alone does not start the opt-in Job
frame sampler. It keeps numbers only, in memory, for the session.

## Optional target facts

`DocumentOverviewV1.fileSize` and `modifiedAt` are optional omitted output
facts. A known empty file reports zero bytes; unknown or inapplicable facts
are absent and the File/Run tooltip omits their rows. Directory st_size,
selected metadata-file bytes and commit/Snapshot time do not stand in for
whole-table file facts. A plugin can publish separately labelled, measured or
declared facts with their provenance in its Document. Session `openedAt`
records publication time independently of source modification time. Existing
file adapters continue emitting the same known facts and JSON shape.

## Recognition

Directory rules contain no file extensions or magic. Every marker is a literal
normal relative UTF-8 path of at most 512 bytes, four components and 128 bytes
per component. Duplicate paths, empty/dot/parent components, absolute paths,
colon, backslash and control text fail admission. All 1–4 markers must match;
there are at most 16 component probes per plugin and no enumeration or payload
reads. The Host retains no-follow descriptors/witnesses for candidates,
intermediates and observed markers, rechecking positive and negative results.
Only ENOENT means missing. An opposite ordinary kind does not match; symlinks,
special files and other I/O failures refuse recognition. This is a bounded,
non-atomic hint, not a table Revision. Local eligibility derives from actual
Open source authority; remote-only formats cause no local probes.

The native catalog derives `max_marker_fds()` from its compiled LocalFd rules:
the maximum, over formats, of the sum of marker component depths. Each format's
probes release before the next format; probes borrow the held candidate root
instead of cloning it. The bounded contract still allows at most 16 component
FDs. Browser directory recognition adds this actual marker peak to its existing
6-FD base quote, and retains that quote with the work/rule cohort. Current
Delta, Iceberg, Hudi and Paimon markers each require one component, hence 7 FD;
Root/watch/recognition/Open/Pass fit 1 + 8 + 7 + 8 + 8 = 32 without raising a cap.
This is a resource quote, not source or row authority; rule changes alter the
quote and still undergo normal admission and witness fences.

For Storage Browser S3 (general/compatible), SFTP and FTPS observations,
`RecognitionCatalog::directory_layout_rules()` exposes borrowed directory
declarations under the same admitted catalog version. WP14-2 evaluates only
single-component marker rules from rows the directory's own lease already
observed. A format eligible for directory recognition on that source is excluded
from hints; multiple matching hint-only formats remain explicit. Prefix matching
accounts for the S3 Driver's retained terminal `/` without changing its raw key,
case or Unicode spelling. Hints issue no probe/read/acquisition and do not enter
`next_recognition`, candidate selection, Open or a Session. Current directory
formats are `Unsupported` on those remote sources; a captured copy grants only
a file source and does not change that fact. The bounded evidence, withdrawal
and original-reservation payment are described in
[Storage Browser architecture](ARCHITECTURE.md#remote-layout-hints-wp14-adr-0244).
Local and HDFS scope, table-provider source policies and legacy behavior remain
unchanged; presentation and source-bound native acceptance are separate.

`tableWithMetadata` opens one qualified directory-format implementation. Native
code chooses a root and then a contained regular metadata file, revalidating
the held root identity; it performs no latest-file search. WP-L removes the old
Explorer Entry/generation shortcut into this picker. A Browser selection that
requires an additional metadata-file chooser remains unavailable; the explicit
native picker still chooses both paths. An explicitly
chosen nonconventional layout need not match directory markers. No chooser
path becomes a WebView-supplied authority. The same cancellation guard covers chooser, Browser selection, Open Latest
and published-output source acceptance, disposing only undispatched tuples; a prepared Job retains normal Job cancel
and drain. Directory Opens are fresh; file focus reuse remains unchanged.
Native selection state is bounded to 64 active, 64 early-canceled and 64
recent completed IDs. Each OpenRequestId is used for one native invocation;
completed history is not permanent anti-replay. An unconsumed early fence is
not evicted. An early cancellation beyond capacity latches new unmatched
selection refusal until application restart (complete Host shutdown); owner
retirement and slot reuse cannot erase that refusal. Existing cleanup and Job
cancellation remain available.
No current repository declaration uses a directory picker yet.

The native File menu's **Open File…** uses one file picker with the qualified
Open operations of the current requestable local-file producers. Static
`sources` in the generated frontend manifest filters presentation only; the
Host still recognizes the selected object and validates the chosen operation's
real source authority. A failed or remote-only format is omitted without
substituting another producer for that format. Native default/identity changes
that cannot be validated refuse the request; no fallback reader is tried.
The recognized format and returned target determine the published File Tab.
Explicit format/Start commands keep their one-format picker; directory and
`tableWithMetadata` selection are unchanged. Browser Mock has no real picker
and replays one recorded local-file target, which supplies no native proof.

Recognition rules come from each plugin's declaration, reach the Host through
`--describe`, and are compiled at admission (`recognition.rs`). A file
candidate matches when its name ends with a declared extension (ASCII
case-insensitive) and every declared magic matches at its start or end. A
plugin that declares `magic.extensionless` also matches a local file whose name
has no `.` (Hive writes `000000_0`, for example) on its magic alone, so Explorer
and Open File accept such files; a name with any other extension never matches
that way. The
Host reads at most the declared magic bytes within Workspace discovery bounds,
with no Worker RPC, so a rule stays usable while its Worker is not started,
starting or failed. A refused plugin publishes no rule. How a recognized
source can be opened follows the authority the plugin's Open operations
declare: local descriptors and, for remote reads, the S3 Mount proxy, where
object-store discovery recognizes by extension without reading bytes, so
extensionless objects are not recognized there. Two
formats matching one candidate is `Ambiguous`; symlinks, I/O failures, changed
candidates and enumeration limits reject. Recognition names a candidate
format; it is not Open, validation or a Session promise. Parquet declares
`.parquet`/`.pq` with `PAR1` at both ends and recognizes extensionless files by
that magic; CSV declares `.csv`/`.tsv`.

## How to add a format

The disposable `csv-probe` extension proof (P3 of
[the simplification plan](SIMPLIFICATION_PLAN.md)) added an Open-only plugin
with a new format and target through exactly one hand-written shared edit to
what the Worker compiles (step 3). The operation conformance gate (#559)
requires a fixture driver. The generated Worker test registry discovers the
plugin's entry (step 6).
A plugin touches:

1. **`plugins/formats/<id>/plugin.json`** (new): the declaration above.
2. **`plugins/formats/<id>/native/`** (new): the native crate
   `prisena-plugin-<id>` (a workspace member by its path), depending on
   `prisena-plugin-sdk` and its own leaf crates. Its `src/lib.rs` includes
   `declaration.generated.rs` (`#[path = "declaration.generated.rs"] mod
   declaration;`, re-exporting `MANIFEST` and `create`) and defines the
   adapter struct, implementing the `<Plugin>Functions` trait step 4 renders
   (Open and metadata reads encode the Document with the SDK's
   `document_support.rs`) and `PluginSessions` over a `SessionStore`. A new
   leaf crate is a workspace member with locked dependencies under the
   dependency policy.
3. **`crates/prisena-default-worker/Cargo.toml`**: one
   `plugin-<id> = ["dep:prisena-plugin-<id>"]` feature line and its optional
   dependency entry, plus `prisena-plugin-<id>?/generate` in `generate` when
   the plugin declares Generate. This is the one shared edit to what the
   Worker compiles.
4. **Generated outputs**: run `bun run format-plugins:write` and commit the
   files it renders; never edit them.
5. **A build configuration** to compile it, such as
   `build-configs/<id>-development.json` (`prisena-build-selection-v2`).
6. **Its conformance fixtures** in `plugins/formats/<id>/native/host_tests/`.
   The entry's `driver()` names a fixture under `test-data/`, its row count,
   the Open operation, the tables beside `data` and a case for each other
   callable operation using its declared class. An Open-only plugin supplies
   the driver with an empty case list. `default-worker:check` checks each
   compiled catalog. [Host-path tests](#host-path-tests-in-a-plugin)

The driver compares operation keys and classes with the actual compiled
catalog before executing semantic assertions, so a new operation without its
case fails this gate. It is test data, not another registration authority.
Open, retained projections, live reads and selected Query/Generate capabilities
run through the real adapter/runtime/Host path; recognition is checked
separately as Control. Decode results before acknowledging them. A shared case
states only what every plugin's operation of that class does (`query_count`
counts `data` and each table the Open stated); a format's own assertions are
its own case, as `parquet_query_count` adds what Parquet's structure tables
state of its rows.

Optional, when the plugin needs them:

- its own Open copy: keys in `src/i18n/en.ts` (reusing existing keys needs
  none) and an icon: a mark and binding in `design/icon-system/` followed by
  `bun run marks:write`, plus its colour rule in `src/styles/tokens.css`;
- icons in its Document: name the Workbench icons the registry binds on
  pages, descriptors, outline nodes, cards, rows, tree nodes and links, a
  `metrics` strip for the page's headline readings, and classified marks on
  values (a Data Type family's `DataTypeFamily::mark_id`, a codec or encoding
  token's `prisena_model::storage_mark`); a concept nothing draws yet needs a
  mark and binding first, and an adapter test that every name and id it
  publishes resolves (`document_support::drawn`, below);
- a frontend module under the plugin's `frontend/` for `custom` block
  renderers or SQL defaults, with its payload types in the plugin's `wire/`
  crate, registered in `crates/prisena-schemas/src/registry.rs` and generated
  by `bun run wire:write`;
- Generator options under the plugin's `generator/` when it declares Generate;
- Host-path tests beyond conformance in the same plugin test directory;
- [Browser Mock recordings](#browser-mock-recordings) via one
  `record_document_payloads` call, without which the Browser Mock opens
  nothing of the format.

The SDK's `test-support` feature, which both native crates and the Worker
crate enable in `[dev-dependencies]`, adds what tests check results with; none
is part of the SDK a production build compiles:

- `document_support::drawn` (also compiled in the SDK's own tests): the
  Workbench icon names and registry mark ids a Document's pieces name, for the
  test that each resolves; both native crates use it;
- `tabular_frame::decode_frame` and `tabular_frame::QUERY_RUN_RESULT_SCHEMA`
  (likewise): a frame split into its JSON header and Arrow batches, and the
  Query Run header's schema version; the Worker crate's Host-path and
  conformance tests use them;
- `LocalSource::for_tests` (only with the feature): a source over an open
  file as though a grant had delivered it; the CSV crate's tests use it.

Shared test fixtures stay with their owners. The contract's `#[doc(hidden)]`
`lifecycle_test_operation_catalog_v1` is the one catalog the Host, runtime and
shell unit tests share, without adding engine or Worker code to the Host's
graph. Each crate that serves a Worker in-process keeps its own few lines of
wiring: the Host's crates reach the Worker runtime only through their tests
(`format-host:check`), and the Worker crate reaches the Host only through its
tests (`default-worker:check`), so neither side's library can hold a helper
that joins the two. The conformance driver stays in the Worker crate, beside
the Worker assembly and the Query engine it drives.

The `csv` plugin is the worked example: `plugins/formats/csv/plugin.json`,
its native crate `plugins/formats/csv/native` over the `prisena-csv` leaf
crate (which captures through `prisena-capture`), the `plugin-csv` feature
line, two message keys
(`app.csvFile`, `app.csvExtensions`), one icon (`csvFile` →
`target.csv-file`, coloured by `.workbench-icon--csvFile` in
`src/styles/tokens.css`), `build-configs/csv-development.json`,
`test-data/csv-standard-v1.csv`, its `csv_documents` tests and
`test-data/mock/documents/csv/`. It changed nothing in the Workbench, shared
types, the API layer, the Host or Tauri.

## Checks

```sh
bun run format-plugins:check && bun run wire:check && bun run typecheck
bun run plugin-imports:check && bun run frontend-selection:check && bun run default-worker:check
```

plus the unit tests of what a plugin touches. `tests/format-plugins-generator.test.ts`
covers the declaration rules; `tests/inspection-document.test.tsx` the
decoder, renderer and Document state; `tests/document-icons.test.tsx` that
every icon name and mark id the recorded Documents name resolves to a
registry binding, and how the renderer draws and falls back;
`tests/wire-validators.test.ts` holds
every recorded payload to its generated validator;
`tests/inspection-session-io.test.ts` walks the recorded Parquet document from
Open to a Page completed by its detail read and rows, counting every read; `tests/format-operation-api.test.ts`
and `tests/native-inspector-api.test.ts` cover the Job client over a
Channel-emulating host fake. On the Rust side, the host, runtime and contract
crates unit-test description admission, Hello refusals, launch and Retry
rules; `src-tauri/src/job_events.rs` drives the watch over the lifecycle test
Worker (event order, a refused dispatch, forgetting each settled Job in a long
session, unacknowledged results held); and `host_query_tests.rs` and the
registered plugin test modules drive compiled adapters through the Host API
over an in-process gRPC runtime. They exercise Open, Page detail reads, rows
windows and Query frames. `default-worker:check` exercises Query test controls
in the combined development selection. Each native crate's Document pages,
budgets and guards, and the SDK, have their own tests. The gate runs them with
and without each crate's features (one pass for a crate with no features).
These feature checks supplement the standard workspace tests and Clippy in
[Local Acceptance](LOCAL_ACCEPTANCE.md#automated-gate); the Host graph gate
only inspects dependency graphs:

```sh
cargo test -p prisena-default-worker --no-default-features \
  --features plugin-parquet,plugin-csv,query,generate
cargo test -p prisena-default-worker --no-default-features \
  --features plugin-parquet,plugin-csv,query,generate,query-test-controls
cargo test -p prisena-plugin-sdk --all-features
cargo test -p prisena-plugin-parquet --all-features
cargo test -p prisena-plugin-csv
```

For changes within one plugin's native sources or Host tests, run
`bun run default-worker:check --plugin <id>` during development. Its four
Worker selections exercise the plugin with and without Query and Generate.
Use the [full matrix](BUILD.md#worker-checks-for-one-plugin) for integration,
including the combined Developer Detail configuration.

### Host-path tests in a plugin

Put Worker-assembled tests in the plugin's `native/host_tests/` directory.
An entry at `native/host_tests/mod.rs` exposes `driver() -> Option<Driver>`
for conformance and owns its test modules. An entry can return `None` on an
unsupported target and gate its fixture modules to the supported target.
The coverage check still requires a driver for every plugin in the compiled
catalog.
Run `bun run format-plugins:write`
after adding or removing an entry. Adding cases inside the module only
changes the plugin's test sources. The Worker test target compares every
compiled callable operation with its fixture and fails for a missing or
duplicate case.

The explicit support imports are under
`crate::host_query_tests::plugin_test_support`. They supply assembled
`HostedPlugin` operations, repository fixtures, result helpers and
`Driver`/`case` declarations. Use `feature = "query"` or
`feature = "generate"` for cases that require those Worker features.
Probes that need private Worker assembly or callback internals live with
the Worker's tests.

Parquet's Document, Page Bytes, metadata Query and operation conformance
cases use its generated Worker test entry. The shared Worker suite owns the
Query preparation, resource, shutdown and result transport probes.
[Parquet Host-path tests](../plugins/formats/parquet/native/host_tests/)

DuckDB's entry owns the macOS fixtures, catalog, lease, Preview and
conformance cases. Its native-capacity test mutex also serializes the Worker
row probes that inject or inspect runtime behavior.
[DuckDB Host-path tests](../plugins/formats/duckdb/native/host_tests/)

Paimon's ordinary Open, file Preview, held-footer, Query and conformance
cases share fixture and receipt helpers with the Worker probes. The plugin
cases include SDK adapter callback observers and can inspect the ordinary
assembly's actual Query ledger. Tests that instrument the private Worker
runtime or supervise confined processes live with the Worker.
[Paimon Host-path tests](../plugins/formats/paimon/native/host_tests/)

Hudi's generated entry owns its ordinary Host tests and the actual local
callback observations for Preview and held footers. The Worker suite keeps
the compiled-factory probe and the supervised process tests.
[Hudi Host-path tests](../plugins/formats/hudi/native/host_tests/)

Delta's generated entry owns its Document, Checkpoint, strict source,
held-footer, ordinary Rows and conformance tests. The Worker owns the
post-seal cancellation probe, the confined Supervisor tests and the shared
Snapshot tree. The two suites use the same disposable writers and Host
helpers.
[Delta Host-path tests](../plugins/formats/delta/native/host_tests/README.md)

Iceberg's generated entry owns its selected JSON, Complete capture, ordinary
Rows, held-footer and conformance tests. The Worker keeps the private
ReadyRead assembly, shared allocator observations and confined Supervisor
tests. Every repository plugin's conformance driver now uses the generated
test entry.
[Iceberg Host-path tests](../plugins/formats/iceberg/native/host_tests/README.md)

`prisena-plugin-harness` serves the assembled runtime adapter over real
control, bulk and descriptor lanes in-process. The default Worker composes
the catalog, shared Query service and funded callbacks before handing the
adapter and catalog to the harness. An in-process owner can stop both lanes
if the Host rejects the connection before Hello.

A plugin's native crate can use the development dependency with a built
Worker. The harness starts the explicitly selected plugin through the
artifact's `--describe`, Host supervisor, startup Hello and confinement.
The shared Workbench path grants the file or table root descriptor, prepares
Jobs and routes retained projections. Give the harness the format's private
payload decoder. A successful claim decodes the result before committing
the receipt. Query also fetches Run Evidence, chunk by chunk, before its
single acknowledgement. A refused decoder discards the result. A terminal
failure includes its snapshot and Host Job id. Dropping the harness fences
the Window and closes the runtime or reaps the supervised Worker.

The Parquet native test uses the checked-in demo file. It rejects one
decoded reply, then opens the file, checks the attached Session and
releases it through the same Host API:

```sh
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-plugin-parquet --lib \
  spawned_host::open_through_confined_worker -- --ignored --exact
```

The independent test uses the compiled artifact's real adapter. For
assembly-dependent in-process probes, use the Worker crate's test selection.
Host and Worker production dependency graphs exclude the harness.

`default-worker:check` does not run a format leaf crate's own tests
(`prisena-parquet`, `prisena-csv`, `prisena-capture`), where a format's
parsing, inventory and retained tables live; `cargo test --workspace` does.

Under [ADR-0293](decisions/0293-maintain-local-filesystem-on-main.md), the
main Parquet selection verifies that valid SFTP and FTPS Captured Copy
provenance is refused before descriptor delivery, then opens a local Parquet
file on the same Host connection. The positive copy tests for nested
Preview, the operation matrix, table-member refusal and byte-limited
Preview retain their implementation on
[`remote-storage-development` at `4b1d1a6a`](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/crates/prisena-default-worker/src/host_query_tests.rs).
That branch owns `PRISENA_RECORD_CAPTURED_COPY_ONLY=1`. The supplemental
Captured Copy recording still exercises schema validation on main.

By what a change touches:

| Change | Run |
| --- | --- |
| A format leaf crate | its `cargo test -p prisena-<format>`, then `default-worker:check` |
| A native crate or the SDK | `default-worker:check` (each with and without its features) |
| An Open Document, a page, a rows window, a retained table or a Query frame | also re-record the [Browser Mock](#browser-mock-recordings) and review the diff: a Query frame's plan evidence carries timings and metrics that differ on every run; its rows and columns, and the Open's `query_tables`, must not |
| The Host, a Host crate's dependencies, the Worker runtime or the protocol | `format-host:check` and the ignored `spawned_worker` tests below |
| Anything a user sees | native acceptance by [Local Acceptance](LOCAL_ACCEPTANCE.md); the Browser Mock is no substitute |

Seeded mutation tests hold a plugin's parsers to malformed input. They mutate
a tracked fixture deterministically, one mutant per seed, and require each
read to return a value or a failure: no panic, no hang. The Parquet crate's
`mutation_tests.rs` covers Open (from a file and from a random-access
source) with every retained projection on the subject it opens, Page detail,
a Page's decoded byte window and Preview. The CSV plugin's covers Open through the document and Schema
page. A seed that once broke a decoder stays in its test's list. Each test
runs 256 or 512 seeds by default. `PRISENA_MUTATION_CASES` sets another count,
and `PRISENA_MUTATION_TRACE` prints each seed before it runs, which names the
mutant when one aborts the process:

```sh
PRISENA_MUTATION_CASES=10000 cargo test -p prisena-parquet --lib mutation_tests
PRISENA_MUTATION_CASES=20000 cargo test -p prisena-plugin-csv --lib mutation_tests
```

parquet-rs and arrow-rs assert some facts of the bytes they decode instead of
returning an error: a bit width that fits its value type, an embedded Arrow
schema that names only known types. So every `prisena-parquet` entry point
that decodes source bytes runs under `contained.rs`. Such a file fails that
one read (`previewFailed`, `pageIntrospectionFailed`, `parquetCaptureFailed`)
instead of failing the Job as `adapterPanic`. The Query executor does the same
for the engine: a panic in a scan fails the Query `queryExecutionFailed`.

The ignored `spawned_worker` tests run the built binary through the Host's own
supervision instead of an in-process runtime: `--describe`, `posix_spawn` with
the inherited startup and lane streams and the descriptor lane, a Worker
confined by its profile with Host-owned scratch removed after actual reap, the
startup Hello, Open, a retained projection, a Preview window, a Query, an Open
on the Job channel whose result settles there, a Query after
another file was renamed over the opened path (it still reads the opened
file), a Generate written beneath the delivered output directory and
published, Shutdown with process-group reaping,
and a `SIGKILL`ed Worker whose epoch is fenced, whose Session turns lost and
whose Retry starts a new process that rebinds nothing. Run them after a change
to the Host, the Worker runtime or the protocol (`PRISENA_SMOKE_WORKER` names
another binary; it must compile `parquet` with Query and Generate):

```sh
bun run worker:build
cargo test -p prisena-default-worker --lib spawned_worker -- --ignored
```

The ignored runtime-policy probe (`host_query_tests::policy_probes`) uses the
same seam to time bounded Queries, cancellation and two Windows' waits against
a release Worker and in-process, with the Worker's CPU, footprint and threads.
Run it through `scripts/probe-plugin-runtime.py --stages spawned`
([Runtime experiments](BUILD.md#runtime-experiments)), which builds that
Worker in a target of its own.

**Not verified automatically:** concurrent first use across Windows,
cancellation during every startup phase, the multi-realm directory UI, both
macOS architectures, and a WKWebView click-through of the Channel transport.
The spawned tests drive the Workbench directly, not the Tauri Job watch.
These stay native checks after bridge or backend changes.
Signing, notarization, distribution, third-party or dynamically installed
plugins, independent plugin versioning and hostile-code sandboxing are out of
scope.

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
  --no-default-features --features plugin-parquet,query,developer-detail \
  host_query_tests::spawned_worker::spawned_worker_logs_failed_jobs_and_projections_with_real_origins \
  -- --ignored --exact
```

The test creates and removes its own short-footer fixture. It checks the
Open, a retained projection with an invalid limit, and a SQL execution
failure for the matching attempt, operation, and origin. The App separately
shows these fields through the Workbench. The CLI is tracked in
[Stage B2](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b2-the-command-line).

The Delta development Worker also exposes static detail for classified
Open, retained Raw, held footer and row-source failures. The scoped
verification exercises the actual Worker and shows which events correlate
in the log.
[Delta failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-delta-failure-evidence)

Iceberg's development Worker describes classified Open, Raw and held
footer failures. Preview and Query retain the existing public diagnostic
with the origin of the row-admission decision.
[Iceberg failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-iceberg-failure-evidence)

Paimon describes classified local Open, retained Raw, held footer, Preview
and Query refusals. Preview carries the existing static availability reason.
[Paimon failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-paimon-failure-evidence)

Hudi describes classified local Open, held footer, Preview and Query
refusals. Raw Properties evidence stays inline in the Open Document.
[Hudi failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-hudi-failure-evidence)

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
[Operation failures](#operation-failures) govern both text fields.

Run `bun run failure-causes:check` after changing a mapper.
`verify-local.sh` runs it before the build. It checks syntax in the native
plugin modules, shared Worker, Host, runtime and SDK. It recognizes
`map_err`, `match` and `if let` error bindings and arguments forwarded to
helpers it can resolve by Rust module or associated-function path. It counts
lexical uses of a binding. Expanded macros, unresolved aliases, dynamic
dispatch and complete data flow require code review. The scan excludes
test-only items and generated source.

The [exception ledger](../tools/failure-causes/baseline.tsv) identifies
one site per row by repository-relative file, qualified symbol and
tokenized source and mapping. Line shifts and comments keep that identity.
Duplicates require separate rows. A removed or relocated site produces a
stale entry. If a move keeps the same behavior, map the old row to the new
one in review. Prefer carrying the cause. When intentional, document a
public classification (`classification`), a cancellation
(`cancellation`), or a funded path's fixed refusal (`funded-static`).
`legacy` records the existing producer audit queue. Adding or removing an
unrelated entry cannot satisfy another site. To inspect source locations
and the two expressions, use
`cargo run --locked -p prisena-failure-causes -- inspect`.

### Run a plugin from the terminal

`bun run plugin` builds the host-architecture Worker and the unpublished
`prisena-plugin` tool using locked Cargo inputs. A leading `--config`
selects the same build file as `PRISENA_BUILD_CONFIG`. The command uses the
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
Worker Log records and their loss and coverage facts. Without `--json`
the CLI prints a text summary.

The default invocation deadline is 60 seconds. Set `--timeout-ms` to
change it. Ctrl-C and the deadline withdraw startup waits or cancel an
active Job. A stopped synchronous Host call shuts down the invocation's
supervisor to drain the lanes. The CLI releases its Session and reaps the
Worker before it returns. Exit statuses are 0 for success, 1 for operation
or setup failure, 2 for argument errors, 124 for deadline and 130 for
Ctrl-C.

The native tests use the paired binaries produced by these commands.

```sh
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run worker:build
cargo build --locked -p prisena-plugin-harness --features cli --bin prisena-plugin
cargo test --locked -p prisena-plugin-harness --features cli --bin prisena-plugin \
  native_tests:: -- --ignored --test-threads=1
```

The standalone tool looks for the Worker beside it unless
`--worker <binary>` is given. Set `--developer-detail` on the standalone
tool to allow the detail admitted by a paired development Worker. The
Bun command derives this policy from the build selection.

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

## Optional local LiveRead resource accounts

[ADR-0204](decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md)
owns the runtime-minted account and terminal retirement.
[Proposed ADR-0206](decisions/0206-lend-one-actual-local-live-read-engine-context.md)
adds the optional actual local engine context/callback mechanism. The finite
Delta/Iceberg normal factories now select Some profiles as recorded above.
The finite Paimon Preview profile is Some (512 MiB/K1,
thread1/partition1/batch256) and has [source/artifact-bound local development
acceptance at4719](research/paimon-finite-local-read-only-native-acceptance-20261027.md).
Its named requested-Layout, payment families and actual backend identities are
qualified for that finite plugin scope, not allocator internals or RSS. This
per-plugin operational adoption is owned by ADR-0214 and the plan under the
accepted ADR-0204 capacity mechanism. ADR-0206's historical Proposed status/body
remain unchanged; that earlier None checkpoint is not the current Paimon status.
Hudi's development candidate selects Some for `hudi.preview.v1`
(512 MiB, one active Job, one thread/partition, batch size1,024), and the later
held footer read `hudi.physical.v1` shares that profile. Its real
in-process callback gate passes success, typed empty, checked-data failure and
recovery with original-account/Task/pool retirement. Later actual source752c
Some/closed-Worker and matched-App/native evidence qualifies the finite scope;
83 adds separate BrowserMock appearance evidence. The
[Hudi plan](HUDI_PLUGIN_PLAN.md) retains each source and explicit limit. The
mechanism alone grants no row authority.

The generated Functions hook `local_live_read_profile(&self, operation_key)`
returns `Option<LocalLiveReadProfile>`. The SDK profile combines
`resources: LocalExecutionResourceProfile` with `execution: LocalExecutionOptions`.
Options are typed `executor_threads: u64`, `target_partitions: usize`,
`batch_size: usize` and `enforce_batch_size_in_joins: bool`. Assembly resolves and
validates the combined hook once for selected validated declarations, outside
runtime/account locks, and caches it in those declaration values. The generated
Plugin forwards it; the engine-free runtime's same-named hook returns only the
cached resource core. No parallel hook, registry or Query settings snapshot is
introduced.

Threads retain the existing1–16 domain; partitions and batch size must be
nonzero. The prepared SessionConfig keeps recursive CTEs disabled. Local contexts
disable disk spill. These options accept no arbitrary engine-key list or scratch
choice and define no production numeric default.

A selected start owns both ordinary LiveRead and local slots, including
credential wait. Only launch issues the real JobRecord-owned account handle.
The Worker checks Job/Worker/epoch/core identity and builds the actual local
runtime and finite pool; SDK `PreparedLocalContext` uses the cached config and
that runtime/pool to create the one Session/task. Its private origin retains the
original 2 analyzer/25 logical/21 physical rule Arcs and planner Arc. The generated
synchronous callback still borrows `LocalLiveReadContext` outside block_on and
uses those actual resources. `with_current_default_state` checks current original
Session/task/runtime/pool/config/planner/rule identities under a nonblocking read
borrow; StateBusy refuses and the closure must not re-enter raw Session methods.
`validate_snapshot_origin` checks an owning read_table Snapshot before immutable
use. Neither method proves arbitrary mutation history or authenticates a Job;
Worker admission remains separate. Raw Session negative controls remain valid,
and restoring the same original Arcs is accepted. The fixed witnesses add inline
storage/Arc retention; on every callback outcome they drop with task/Session
before the actual runtime joins. Owning aliases retain their existing account
obligations. The default callback stays unsupported and None constructs no local
engine context. [Scoped proof](research/delta-logical-origin-components-20261025.md).

The existing memory-pool transaction composes one private Query/Local account
choice. The inner pool and authoritative local account observe the same
reservation; this grants no second allowance. Fallible account refusal rolls
back prior growth. Infallible growth remains honestly counted before an overrun
fences the epoch. The finite core is not an allocator/transient-memory or RSS
bound. Query constructors, settings/cohort/weight, executed-plan identity and
Run evidence remain governed by the existing Query path.

On callback success, failure, cancellation or unwind, the caller drops retained
context/task owners and joins the real runtime before returning the original
result/failure or resuming the original panic. The Job runtime then seals zero
bytes and registrations before result preparation and closes before either slot
returns. Leaks, faults or stale mutation fence the epoch with truthful counts;
an empty unlaunched credential exit can close directly. Timeout/background
shutdown does not substitute for actual queued/running work cleanup.

The actual blocking outcome owns one optional unwind-payment slot. A local
callback may call `LocalExecutionHandle::retain_unwind_payment(original_arc)`
with its already-funded original payment before fallible source work; this
creates no credit and copies no payload. The outcome holds the slot strongly,
the handle references it weakly, and the slot references Account weakly, avoiding
a strong payment→pool→handle→slot→payment cycle. Duplicate installation returns
Capacity and preserves the first owner; closed/late installation is an invariant
fault that fences the epoch. Payload/payment release happens outside slot,
account and runtime-state locks; pass no Job/control/Scope back-reference.

For local unwind, the outcome retains the exact original `Any` panic payload,
drops it first, then closes the slot and releases the same original payment.
Discarded/abandoned outcomes also drop their contained payload/result before that
payment. An ordinary `AdapterResult` or failure moved out of the outcome closes
the slot immediately: escaped schema/buffer/error aliases still need their own
original payment owner. This mechanism does not automatically fund arbitrary
ordinary results or arbitrary panic destructors. Open/LiveRead have no execution
timeout; the real Tokio timeout/discard unit probe is framework evidence only.
The new slot/control/handle/backend Layout remains unqualified for native P/W
admission. The clean 122ef scoped native run checks existing Query/metadata/
Parquet Generate callers, retained Runs and normal Quit; those recorded None
hooks do not exercise the new installer or qualify Hudi's new Some candidate.
[Source and actual probes](research/local-unwind-payment-proof-20261025.md).

The producer still owns nonblocking stop-on-Drop before source activity, stop on
failure/cancel/unwind, actual producer drain and final Required source validation
before success. Original covered Session, P/W/control/Arrow/error credit must
survive every real last alias. Source quiescence, runtime join and account zero
are separate gates. Detached bounded rows keep the existing result budget.

`QueryPlanningOwner::control_bytes()` performs pure Layout arithmetic for the
controls that `admit` itself withholds; it creates no registration, source or
credit and chooses no P allowance. The shared Worker Snapshot tests retain
the real read_table/SessionState clone route and observe original payment,
one-less refusal and owning-error last aliases.
[Current Snapshot ownership and gates](../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)

Historical Snapshot18/focused10
and standard13 observations stay bound to main638+22 source hashes. Fresh89f
on main586a724a repeats Snapshot18/focused10 with its own419-event/27-unit/
53-file artifact record, then passes exact confined Parquet7/Delta1/Iceberg2,
separate operation conformance1 and five-format native existing-caller
regression/retained-Run/source-FD/normal-Quit cleanup. The
[source proof](research/local-live-read-context-snapshot-proof-20261024.md)
keeps actual sources, units and prior failures separate. None-variable and
None-production-hook observations do not qualify arbitrary maps/features,
Some profiles or complete Preview planning/physical/working/frame/error storage.
The partial SnapshotComponentQuote retains4 requirements; no complete Preview
budget/admission is supplied or enabled. Fresh current-parent13 standard gates pass separately. Production
Delta/Iceberg profiles/rows remain unadmitted in the
[migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md); ADR-0206 remains Proposed.

## Shared Query resource policy

[ADR-0169](decisions/0169-share-query-resource-reservations-by-worker-cohort.md)
adds two of the 22 Worker Job settings: `queryMemoryMib` (null or
256–65,536 MiB) and `queryExecutionUnits` (null or 1–256), both default null.
They share reservation capacity/weighted execution within one plugin's Worker,
retain per-Query memory/spill settings and have nextAdmission cohort timing.
Changes ACK target promptly while effective/draining are read separately; all
old nonterminal Query Jobs finish before the latest target activates. New
Queries are rejected while draining; other classes and old result claims remain
available. A queued old Query larger than the new target keeps the old effective
capacity, so it cannot strand the barrier. A new weight larger than target is
rejected explicitly, without clamping.

The assembled adapter owns the common runtime's single neutral memory ledger.
The engine supplies the pure validated executorThreads weight and composes the
existing local pool with an account in its RuntimeEnv. `try_grow` enforces both
limits transactionally; `grow` accounts overcommit as DataFusion requires.
Infallible overcommit pauses new Query admission/starts and shrink wakes the
queue. Query result preparation/normal terminal/permit release require zero
reservations and registrations after all engine owners and the Query runtime
have been released. Accounting faults fail the epoch, retaining truthful counts.

Window FIFO/rotation uses bounded bypass for heads whose weight cannot fit:
max(P−1,0) actual starts for the then-pending P Windows, including credential
wait, then hold capacity for the protected head. New arrivals cannot renew it;
other classes continue. Resource activation/disable, target withdrawal and an
actual Query concurrency change reset protection; a pending target preserves it.

The common Run envelope is `prisena-query-run-envelope-v3`, with frozen cohort,
resource revision, limits and execution weight, the Run's Capture Outcome and
its evidence segment's counts; `resultCoverage` is present exactly when the
Run succeeded. Usage is a separate typed
policy-ACK resource report, scoped to producer/exact epoch/current revision and
ordered by reading sequence; unavailable readings are unknown. The 24 KiB
settings snapshot, 60 KiB result envelope and 64 KiB complete control-message
bounds stay unchanged. No engine enters the Host/contract/common runtime.
These limits do not cover Session retained evidence, metadata arrays, decode
buffers, results or RSS; execution units are not CPU quota or total threads.

Opening & Resources summarizes configured target capacity, each acknowledged
Worker's effective capacity, reserved memory/execution units at its last ACK,
and applied/draining/overcommitted status. It states that capacity is a limit
and use is not a live sample; unavailable is never zero. Disclosure retains
complete producer/entry/epoch/cohort and target/effective revision identities,
the real reading sequence, exact byte counts and policy details. Refresh still
performs the existing explicit settings read and projects the returned ACK;
presentation adds no polling, settings or Worker protocol.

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

## Caller-local JSON Value-key restrictions

Iceberg selected JSON and shared OCF writer-schema capture reject decoded
`$serde_json::private::RawValue` and `$serde_json::private::Number` before actual
Value construction and semantic/schema funding. Escaped, later and nested keys
are included; string values and suffixed names remain admitted. These are new
caller-local restrictions on legal JSON; neutral defaults remain unrestricted.
Comparisons use existing cumulative work and may increase work/checkpoints or
reach the existing limit earlier. Original caller errors/Complete typed causes
and prior owners remain covered. Source/Raw authority, ceilings, capabilities
and the then-accepted None profiles were unchanged by those caller-local key
guards; Complete still excludes raw/AP. Hudi's later source-only Some candidate
has separate pending qualification and does not change that recorded scope.
Leaf/source/cohort, consumer/requested-Layout, full standard/Worker and fresh
five-format native checks pass at their recorded sources; the new Avro/Iceberg
reserved-key refusals recover in the same Workers. File closure retains three
Runs; closing the Runs drains sampled source descriptors before normal Quit.
The [verification record](research/value-key-guards-verification-20261024.md) binds
these facts and their limits. Earlier native records retain their original sources.
This follow-up grants no native table-row authority.

The Delta test-support whole-file composition binds the original strict native
Session/held Add, submitted Job, central Task Arc and constructor payment before
attaching its official provider to a custom FileSource. Its SDK Fn4 source shares
original P/read scope and receives actual W/Task; individual Arrow data, offset
and validity buffers retain original helper leases through aliases. Source
join/final Required, value last Drop and Job account-zero remain separate. Current
fixture grants and source-only tests do not qualify whole P/W or production Rows;
see the [composition record](research/delta-row-source-composition-20261025.md).


Historical pre-f985 source checkpoint: the uncompiled Iceberg evolution source adds source-derived
original-W charges before the official flat missing-optional/Int32-to-Long
kernels. Replaced values, offsets and validity buffers retain the existing
receipt through their actual last aliases, including a wholly new NULL output.
Schema/source authority remains original P and the held-member/actual-Task path;
this stage quote authorizes no new read or ordinary callable. Its real ordinary
Job tests still require execution and the full table migration gates.


Historical pre-f985 source checkpoint: the unverified Delta mapped-source continuation retains original typed current Metadata and true Add provenance, resolves real physical ID/name evidence with the official plan/fixer inside original Fn4, and retains the original helper/normalization W through all forwarded Buffer aliases. The footer metadata view is metadata-only and prior P-paid; it is not a default reader/source grant. The later [ordinary factory candidate](research/delta-ordinary-row-factory-source-20261026.md) adds Preview/Query declarations and only the `delta.preview.v1` local profile; all new runtime/native gates remain pending. See [source scope and gates](research/delta-flat-mapping-evolution-source-20261026.md).

The ordinary Delta candidate uses only the runtime-issued local LiveRead result receiver for source-free encoded output, never the Open receiver or a projection context. Original checked source P/W and all Arrow aliases drain before minting; the shared encoding scope funds source scratch independently of the receiver's exact durable Vec/control quote. No plain Vec is extracted. Its Open response likewise retains the actual capacity/owner permit across AdapterResult/framing last aliases. [Source scope and unverified gates](research/delta-ordinary-row-factory-source-20261026.md).


### Historical ordinary Iceberg rows source checkpoint — not verified

The generated Iceberg factory candidate now declares one `iceberg.query`
EngineExecution route and `iceberg.preview` LiveRead. Open reuses its ONE selected
JSON/current-Snapshot capture and publication: a borrowed finite flat/local
profile decision precedes data/delete descriptor closure; unsupported families
keep labelled Complete metadata and a reason, without a Rows pointer. Once a row
closure is selected, actual member/source failures propagate and cannot fall back
to JSON. The same original capture pays the closure and retained facts; no Job,
Task/runtime or fixture callback enters a Session. Eligible Documents name the
actual selected schema columns and generic Rows operation, while counts remain
declarations until execution. JSON-only compatibility still has no row closure.

The ordinary SQL binder validates the actual ordinary Job/account/Task/source
witness and calls the original `QuerySource::new_ordinary`, `PaidProvider` and
`CheckedQuery::into_guard`. It registers `data` through the existing Query
executor and preserves the same executed DataSourceExec/metrics/result-schema
owner. Native source P48MiB and physical W96MiB are enforcement ceilings; each
existing source-derived stage invoice still reserves before construction. The
normal binder has no ReadyRead callbacks or fixture allowance/alternate runtime.

Only `iceberg.preview.v1` has a compiled local profile: one real central Task,
one partition/default8192 batch and a2GiB aggregate enforcement ceiling. It
borrows the current actual default state and scans the same paid provider/PlanArc.
Offset slicing happens only inside the shared funded encoder's iterator. The
shared flat Rows quote derives a SEPARATE original-account encoding W amount;
it does not borrow96MiB or reinterpret the character cap as bytes. The original
RowRetainer/default IPC direct sink preserves100-row/character/byte-shortfall
semantics. The actual typed LiveRead receiver independently pays final encoded
bytes, which keep no source P/W. Stop/drain and the one-use original final
Required run on success/error before mint; source/Arrow/plan/provider/P/W die
before the local runtime's join/account-zero/seal and terminal framing.

This is source-only activation preparation. New Rust/tests are uncompiled/unrun;
shared receiver/scope decision, independent source invoices, actual combined
source/ABI/artifact/closed-Worker, regular generated-factory/Preview/SQL/error/
alias/cleanup and native acceptance gates precede adoption. Existing selected-JSON
native evidence does not qualify it, and finite flat/stable Identity/deletion
families do not complete the wider P6 partition/type/spec/evolution scope.
 ### Delta P7-A retained action/CDF projections (source only)

`delta.actions` and `delta.cdf` are ordinary generated retained projections.
They perform no source I/O and acquire no local read profile. Actions requests
carry optional canonical `version`, zero-based `ordinal` (requires Version), and
`offset`; an action detail offset is an8KiB-aligned byte window. Wide Versions
are decimal text. CDC requests carry only a100-row member offset. Foreign
fields/versions/ordinals/windows refuse; no fallback selects a current file.

These projections use the real callback's source-free memory context to pay
actual model requests and fixed JSON output/control ownership before allocation.
The encoded Arc preserves its original result permit through actual response
aliases; model permits remain until the model drops. Open Outline additions keep
their original unsealed Open model leases through encoding. The rebased normal
Open preserves its adopted complete encoding payment and receiver, with P7
navigation installed before document_rows::install and encoding. It does not
restore the earlier standalone Vec result or replace current row/source
interfaces.

CDC inventory means actual captured declarations, including duplicate paths, not
readable file bodies. The CDF page exposes configuration and history/range
refusals, with readable range absent. No CDF row Function/default SQL table is
added. Historical CDF rows remain explicitly unsupported; an optional
restoration would require historical members and official CDF Task/C/P/W.
Source/tests are UNCOMPILED_UNRUN until the actual integrated Worker and native
gates pass.


The source-only `iceberg.physical` LiveRead Function returns a DocumentPage for
an existing owned Session's held Parquet data/position/EQ member. Its private
selector carries occurrence, entry, role, section, group, offset and exact parent
metadata revision; it accepts no path or member/extent grant. An eight-item
Schema/RowGroup/Column window uses original source P, metadata-only helper reads
and actual Task/Job/Required/drain. Pure encoded output uses the current
LiveRead receiver after source retirement. Statistics remain NotCaptured; no
Page/Bytes, physical Preview, decode or new file/source family follows. This
new ordinary Function and its source tests are uncompiled/unrun candidates, not
new native acceptance or completion of table migration.



### Shared encoded-result and canonical value-owner source candidate

The source-only ADR-0229 parent adds one canonical ADR-0222 value hold through
registration/planning/retention/IPC, and a source-free AdapterPayload through
Runtime retention/framing. Main's QueryBinding/QueryCatalog, declared layout and
raw component/Run table semantics remain. Providers/schema fields of the common
binding drop before its guard; source stop/drain/final verification, value last
Drop and actual account-zero remain separate. This source candidate has no new
production Some-profile or table Rows authority.

Its one Worker payload ledger covers optional retained projection/Open ownership
and nominal local LiveRead output, with Rust-only64MiB/64-outstanding-operation
ceilings introduced on the fixed-main baseline. Those caps are not allocation
prices. Actual final Vec/Arc/owning-refusal storage is prepaid before construction;
temporary encoder/model/source work needs its original independent payment.
Only the current compiled-local callback receives its typed LiveRead receiver;
its successful return must be that direct current nominal carrier. Vec/Shared
wrappers are rejected there; unchanged legacy nonlocal producers retain their
existing behavior through Vec.into. Close/cancel/shutdown refuse growth while
original encoded aliases retain payment until last Drop. The private test-only
fixture mint does not normalize production returns or qualify source scratch.

The selected Paimon cohort records source-bound Runtime/canonical lifecycle
unit results at `30bb6e41` and separate shared strict/projection results at `46c138f4` in its
[verification record](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures). Current graph/artifact/Layout, strict, closed Worker and
native existing-caller checks remain required; old component/native results are
not relabelled. The separately layered source-funded encoder companion described below does not
retroactively qualify this S0/S1 slice or a production caller.


### Shared original-account encoding companion (source-only)

QueryEncodingScope binds the caller-authenticated exact Arc Task and original P
without allocation, then consumes one entry attempt through existing real W
admission/controls. It creates no source driver, account, runtime or thread and
refuses foreign/equivalent Task, foreign P and finalized reuse. The flat Rows
quote derives scratch and controls from actual borrowed schema/window geometry;
no capacity becomes memory credit. The funded sink reserves before the first
iterator call, and input Arrow aliases retain original P/W independently of the
separate fixed-result writer permit. Main's query_catalog helper remains.

The first source profile is macOS64, concrete Bool/I32/I64/F64/Utf8/Binary, at most
16 columns/100 rows, with metadata strings/counts priced from the actual schema.
Utf8 uses the real character truncation byte upper and Binary the existing4096
byte rule. Scope and annotations are priced within the model's caps (S6d);
unavailable records and unsupported types refuse. The same old
retainer/trimming and canonical RetainedRows.encode_to write directly; old Vec
APIs remain. General allocating writers/compression/dictionaries are not a
qualified profile. See the [source invoice](research/live-read-rows-encoding-source-invoice.md).

This companion has selected-cohort SDK unit results at `30bb6e41` and shared
strict/projection results at `46c138f4` in the [Paimon record](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures).
Current718-graph source/artifact/feature/Layout, actual allocator/error/lifetime,
closed Worker/strict and affected native checks remain required. No production
format Some profile, Rows capability, source authority or new dependency is
enabled by this API.
