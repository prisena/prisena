# Format-native capability selection

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

> [!WARNING]
> **Archived and partially superseded on 2026-09-16 by
> [ADR-0143](../decisions/0143-route-query-by-target-kind-and-capability.md),
> [ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
> and [ADR-0145](../decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> Preserve semantic Function IDs, prerequisites and format-native route meanings.
> Do not follow the build/function selection, `available/notSelected`,
> same-provider Query prerequisite or compiler-pruning instructions below. The
> current [composition](FORMAT_PLUGIN_COMPOSITION.md) packages only the selected
> plugin/development capabilities; live Callability follows their own Worker
> and source applicability. The Application Worker Cutover landed on
> 2026-09-20 by [#322](https://github.com/prisena/prisena/issues/322):
> `compatibility-all`, `selected-worker`, the cohorts and `embeddedMigration`
> no longer exist in the source tree. The body is historical design/evidence.

Historical status: accepted design under [ADR-0134](../decisions-archive/0134-select-format-native-functions-with-complete-open-capture.md).
Parquet/Paimon frontend selection and ADR-0136 startup closure admission are
implemented. [ADR-0137](../decisions-archive/0137-build-selected-format-worker-cohorts.md)
and the [selective build contract](FORMAT_PLUGIN_BUILDS.md) now fix the native
build-plan, cache, branch-compatibility and measurable acceptance rules. #270
implements their planning/receipt/staging commands; production worker operation
migration remains pending.
[ADR-0138](../decisions-archive/0138-migrate-formats-through-selected-worker-cohorts.md)
and the [migration handoff](FORMAT_PLUGIN_MIGRATION.md) fix their rollout order.
This is the contract for [Define selectable format capabilities
and the required reader, writer, and helper dependency closure](https://github.com/prisena/prisena/issues/247).
The owner selected fine-grained native functions, independent Generator, and
complete required Open capture even when a presentation function is absent.

## Selection unit and ownership

A Format Capability is a format-namespaced function with its own operation
schemas and associated View Modules. One function may provide several Editor
routes, Outline branches, actions or contextual Tools. A Page, card, column,
codec or library is not automatically an independently selectable capability.

Examples: Parquet Page Introspect includes inline detail, its Physical entries
projection and the matching retained Stored payload child; ORC Stream Introspect
includes its native framing/index/Bloom projections and sample. Avro Block Detail
has a different presentation and no invented Physical entries variant. The
capability model requires neither identical names nor identical layouts.

Capabilities do not create one worker, executable, Cargo feature, or frontend
chunk per page or function. ADR-0136 makes process cardinality an independent
packaging decision: one worker group may carry one or more complete top-level
format cohorts. Table-format children remain static inside their parent cohort.
Shared render primitives do not normalize format-specific DTOs into a universal
Structure tree.

All IDs below are contract symbols for the selected functional grouping, not
commands, Cargo feature names or an implemented manifest schema. Each is prefixed
by its format, and each logical definition has one owner. The later build and
startup tickets map these symbols to artifacts and commands.

## Required Open kernel and optional functions

Every `F.open` function pulls in a private complete capture kernel for format F:
source/revision binding, required metadata and child capture, native reference
namespaces, provider qualification required by current Open, optional-section
transactions, independent arena and whole-Session remeasurement, and host
admission/publication. It also supplies the minimum root Overview, revision/
source identity, capability status and Evidence presentation so an Open-only
File Tab remains usable.

`F.recognize` is independently selectable as a bounded candidate-discovery
function. `F.open` includes it as a functional prerequisite, along with the
native picker/prepared-source dispatch appropriate to that format. Recognition
alone creates no Open Attempt or Session and never promises a readable target.

Recognition uses a host-owned discovery transaction tied to the current
Workspace Root/entry/generation and bounded recognition policy. Its source
requests cannot use an unrestricted Open grant or a Session Live Read grant.
Root refresh/removal invalidates discovery work and rejects stale recognitions;
an Open Request already accepted with its own source grant still survives those
changes under ADR-0117. Explicit Iceberg Open continues to require an authorized
metadata JSON; no capability guesses a newer metadata file or adds a catalog.

Schema views, native structure navigation, Quick Look, Preview and Introspect
are individually selectable native functions above this kernel. Omitting their
presentation never removes mandatory capture. For example:

- A Parquet Open still captures physical Page inventory if `parquet.pages` is
  not selected.
- Paimon/Iceberg still capture their admitted Parquet/ORC/Avro child arenas and
  outcomes if a child browsing function is absent.
- Delta/Hudi retain required Parquet children, provider evidence and their native
  Log/Timeline structures independently of selected Editor routes.
- Existing optional capture work remains governed by its frozen budget and
  truthful terminal outcomes. Selection does not turn required evidence into
  `notRetained`, deferred I/O or a silently partial Session.

This is not a metadata-only inspection product. A future reduced capture
contract needs a separate product decision and replacement correctness gates.

## Resolving the closure

A capability descriptor distinguishes four relationships:

| Relationship | Meaning |
| --- | --- |
| `requires` | Another public function in the same worker needed to deliver this function correctly |
| `uses` | Private implementation, capture, reader, provider, writer, schema, View Module or helper/resource role |
| `provides` | Bounded operation contracts and format-native presentation supplied by the function |
| `offersWhen` | Optional outgoing action offered only when another admitted capability/context exists |

Private dependencies are not additional installed plugins. Cross-worker actions
use `offersWhen` and explicit host routing, not recursive runtime dependencies.

Given the requested Capability Selection, compute a deterministic least fixed
point over `requires`, then expand every private `uses` dependency and matching
presentation/resource inventory. Preserve requested versus implied entries and
a reason chain for each implied entry. An unknown ID, dependency cycle, unknown
private role or incomplete selected closure is a configuration/package error;
do not silently drop the function or load a reduced version.

Resolve the selected function set once for startup and freeze it with the
descriptor for the application lifetime. Two configurations for the same
format do not compete inside one application. Each advertised format/function
owner and dependency closure remains explicit; this capability contract does
not decide how many such cohorts one worker executable may contain.

ADR-0135 separates selection from compiler granularity, and ADR-0137 fixes the
command and build-plan mapping. The resolved fine
closure controls startup registration, advertised routes/operations, helper and
resource admission, notices, and verification. First-party packaging maps it
to coarse `format × {inspect, query, generate}` Rust build groups, while the one
frontend bundle compiles all registered presentation code. A selected function
must pull in its build group and private `uses` dependencies; deselecting one
function need not remove sibling code in the same group. Report the actual build
groups and shared prerequisites instead of claiming function-level pruning.

## Standalone file functions

Each file format supplies recognize/open/query/generate under its own namespace.
Query and Generator composition is defined separately below. All capabilities
in this table depend on that format's open function unless a stronger dependency
is shown.

| Format-native functions | Function-owned presentation and hard edges |
| --- | --- |
| `parquet.schema` | Schema and field navigation; physical labels retain schema identity |
| `parquet.row-groups` | Row Group collection and individual Row Group account |
| `parquet.column-chunks` | Requires row-groups; Column Chunk navigation/account |
| `parquet.pages` | Requires column-chunks; physical Page routes, preserving their ordinals |
| `parquet.quick-look` | Native Quick Look pictures on selected compatible subjects |
| `parquet.preview` | Bounded file/scope row previews; actions attach only to selected routes |
| `parquet.page-introspect` | Requires pages; Page Detail, physical positions and retained payload child |
| `orc.schema` | Native schema presentation |
| `orc.stripes` | Stripe collection and Stripe account |
| `orc.streams` | Requires stripes; Stripe Streams, column/stream navigation and summaries |
| `orc.quick-look` | ORC Quick Look on selected subjects |
| `orc.preview` | The admitted ORC row-preview scopes |
| `orc.stream-introspect` | Requires streams; native Stream Detail, framing, Row Index/Bloom entry views and retained payload child |
| `avro.header` | OCF Header and retained metadata presentation |
| `avro.schema` | Native Avro schema presentation |
| `avro.blocks` | Block collection and Block summaries |
| `avro.quick-look` | Avro Quick Look on selected subjects |
| `avro.preview` | The admitted Avro row-preview scopes |
| `avro.block-detail` | Requires blocks; bounded Block Detail and retained payload child |
| `csv.contract` | Detailed csv-standard-v1 contract, field/type and provenance presentation |
| `csv.quick-look` | Existing CSV Quick Look interpretation, including its explicit limitations |
| `csv.preview` | Bounded current rows under csv-standard-v1 |

There is no CSV Introspect capability merely to fill a common interface.
Introspect/detail does not require public row Preview. Query does not require
Quick Look, Preview, Introspect or every structure route.

Acquisition and presentation are different prerequisites. The introspection
function includes a reachable explicit acquisition action and its returned
detail/sample views; selecting an orphan sample viewer is not supported.
Selecting or rendering Stored payload performs no source read. Before the
matching explicit acquisition completes, the view retains its truthful empty/
not-yet-acquired state. A physical display must not invent decoded positions
that its format does not produce.

For example, requesting `parquet.page-introspect` implies pages, column-chunks,
row-groups, open and recognize, plus the private Page Detail decoder and its
matched View Modules. It does not imply `parquet.preview`, `parquet.query`
or `parquet.generate`.

## Table-native functions and static children

Every table's open function keeps the complete required table capture kernel.
The following are independently selectable native functions, each requiring
that open function. Listed related pages belong to one coherent function,
rather than becoming separate flags for every page or card.

| Format | Selectable functions and included native presentation |
| --- | --- |
| Paimon | `snapshot` (bound/current revision and Snapshot); `schema`; `manifests` (occurrences/artifacts/entries); `membership` (data identities and membership); `layout` (partition/bucket and admitted LSM/lineage views); `changelog`; `indexes` (Index and DV declarations); `quick-look`; `logical-preview` |
| Iceberg | `snapshot`; `schema`; `partition-specs`; `sort-orders`; `manifests` (occurrences/artifacts/entries); `files` (data/delete identity accounts); `retained-values`; `quick-look` |
| Delta | `revision` (bound Version, protocol, metadata and source capability accounts); `log` (artifacts/actions and retained raw); `files` (active files, partition/statistics/DV accounts); `change-data` (current admitted CDF file evidence); `tombstones`; `provider-inventory`; `quick-look` |
| Hudi | `revision` (bound Instant, table contract, operations, capabilities and resource account); `timeline` (Timeline and Instant metadata); `layout` (partitions, File Groups and File Slices); `artifacts` (base/log artifacts and Log Blocks); `files` (active base files); `retained-values`; `provider-inventory`; `quick-look` |

For example, `membership` means `paimon.membership`; functions are never resolved
by an unqualified label. Hudi layout/revision vocabulary and Delta Log actions
remain distinct from Paimon or Iceberg Manifests. No function adds history,
row-level CDF querying or Physical Artifact Detail beyond the currently admitted
slice.

Optional reveal/navigation links between these functions use `offersWhen`.
For example, a Quick Look picture retains its numeric evidence if the linked
layout function is unselected; it omits or disables that navigation action with
the capability reason. It must not add the target silently.

Revision/subject ancestry is also identity supplied by the complete Open kernel.
For example, an Iceberg Manifest can show its bound Snapshot in the Breadcrumb
without selecting the full snapshot function. That ancestor becomes a link only
when the corresponding function is selected; otherwise it is non-navigable
context. Existing unconditional ancestor links must be filtered. Functions that
actually require a navigable prerequisite include it through `requires`.

A table may select embedded child-function groups for its admitted families:

| Table worker | Mandatory private child capture, regardless of views | Additional selectable child functions |
| --- | --- | --- |
| Paimon | Parquet, ORC, Avro | Each family's structure, preview and admitted detail function |
| Iceberg | Parquet, ORC, Avro; preserve the existing unsupported-family outcomes | Each family's structure, preview and admitted detail function |
| Delta | Parquet for admitted Data/CDF members | Parquet structure, preview, page-introspect |
| Hudi | Parquet active base files; Hudi logs remain Hudi-native capture | Parquet structure, preview, page-introspect |

Child IDs live in the parent namespace, such as
`paimon.child.orc.structure`, `paimon.child.orc.preview` and
`paimon.child.orc.stream-introspect`. They reuse the static ORC implementation
and matching format-native views inside the Paimon package. They do not imply
`orc.open` in a separate worker.

Child structure requires the parent's member-navigation function: membership
for Paimon, files for Iceberg/Delta/Hudi. Delta's change-data function additionally
offers its own CDF entry paths when selected. Child preview/detail require child
structure for a reachable exact-member entry point. The structure group supplies
the family's existing schema/native levels and ancestry, not a universal child
tree. Detail includes its associated stored sample and physical projections.

The parent's quick-look function owns both its table pictures and the existing
format-native pictures on selected embedded child routes. Its private closure
includes the corresponding child Quick Look implementations/View Modules; no
standalone child plugin is required. Child structure alone does not enable
Quick Look, and parent Quick Look never activates an unselected child route.
This preserves the current Parquet/ORC/Avro picture variants under their parent
Session without adding a separate selector for every diagram.

A parent member's independent Open action is available only if the destination
file worker advertises the corresponding open capability. Its absence disables
only that action, leaving parent capture, child navigation and any selected
Preview/Introspect intact. The host mints a fresh prepared-member grant and
independent Session; the renderer never supplies a source path.

## Query, logical Preview and source coverage

Every `F.query` requires `F.open` and privately includes the exact bound
provider, DataFusion execution, read-only statement policy, complete drain,
same-execution Plan evidence and bounded Results/Arrow contracts. These Query
correctness obligations are one function, not individually optional subfeatures.
Its matching SQL/Run presentation uses the shared host Run contract while
preserving format-specific availability evidence.

Paimon logical Preview is a separate public function. It uses the native Paimon
read builder, native split planning and ordered Arrow reads, not a DataFusion
SQL Run. It requires the complete admitted logical-read closure and native
merge/delete/DV/evolution semantics, plus the same global execution permit,
source validation and drain as today. The internal eligibility method currently
named queryable remains logical-read admission; disabling public SQL does not
disable that shared check or logical Preview.
[Native reader](../crates/prisena-paimon/src/preview.rs),
[historical host admission](https://github.com/prisena/prisena/blob/470594b098ac62057ac8190ae0c834f8db8c9223/crates/prisena-core/src/paimon_preview.rs)
(retired by the Worker cutover).

Current engine dependency retention must be reported honestly:

| Current implementation | Consequence for a selected build |
| --- | --- |
| Parquet imports from DataFusion; Paimon manifests unconditionally include DataFusion/provider crates | Deselection needs an actual internal split/import change before claiming those crates were removed |
| Paimon Open inventory uses native Table scan planning | Preserve that qualification even with SQL unselected; it is not itself a DataFusion Query |
| Delta Open constructs DeltaScanNext/SessionContext for its provider/DV checks | Keeping current Open can require DataFusion even without public Query |
| Hudi Open qualifies HudiDataSource on eligible sources | Provider dependencies cannot be removed merely by hiding Query |
| Iceberg has a separate query_provider path | Do not generalize Delta's Open behavior to all table formats; inspect its actual selected graph |

See [Delta Open](../crates/prisena-delta/src/open.rs),
[Paimon Open](../crates/prisena-paimon/src/lib.rs),
[Hudi Open](../crates/prisena-hudi/src/lib.rs),
[Iceberg provider](../crates/prisena-iceberg/src/lib.rs).
Pinned upstream defaults/source decisions still apply. Any removal that needs
an upstream-policy change must pass that separate decision and correctness
gates; a build selector cannot silently replace or weaken provider qualification.

Selecting Query does not make every input queryable. For example, Iceberg's
current non-Parquet active-member rejection and Hudi's unsupported merge/version
outcomes remain source-derived. Paimon provider-inventory failure can retain
structure and disable logical reads under the existing policy; it is not a
damaged installation.

Source coverage is declared alongside the selected function, with the existing
local and contained-remote adapters using the host Source Port. This selection
does not expand source kinds, credentials, writes or the local-only supported
product claim. Runtime access failure and release admission are separate from
the presence of compiled remote code.

## Independent Generator and resource matrix

`F.generate` has no hard dependency on recognize/open/query. It privately
includes selected TPC-H rows, frozen native writer options, generation output
validation, progress/cancel/drain, and the format writer. Host ownership,
staging/new-output authority, helper supervision and no-replace publication
remain mandatory under ADR-0133.

| Generator | Required private writer closure | External helper preparation/copy/verification |
| --- | --- | --- |
| CSV | Typed rows and CSV writer; preserve csv-standard-v1-compatible quoting/newlines | None |
| Avro | Typed rows and apache-avro OCF writer with the admitted codec set | None |
| Parquet | Arrow batches and Parquet ArrowWriter/options | None |
| Paimon | Arrow rows, pinned native Paimon writer and its Parquet data path | None |
| Iceberg | Arrow/Parquet writer with field IDs plus Iceberg Manifest/Manifest List/metadata writers | None |
| Delta | Delta RecordBatchWriter/commit path and shared Parquet property mapping | None |
| ORC | Typed rows, bounded NDJSON/helper protocol and native C++ writer | ORC executable, exact native dependency inventory, notices and locks only |
| Hudi | Typed rows, bounded protocol, Java Hudi writer producing the admitted Parquet COW slice | Hudi JVM/JAR and complete pinned dependency/notices inventory only |

Paimon does not use the local standalone Parquet writer just because its output
is Parquet. Iceberg/Delta share Parquet option/property code with independent
per-format settings; Hudi's Parquet settings are consumed by Java. Metadata
Avro libraries used by table writers do not select the standalone Avro plugin.
See [writer implementations](../../crates/prisena-generator/src/writers/mod.rs)
and the [Generator contract](../DATA_GENERATOR.md).

ORC generation without Hudi generation prepares no JVM/JAR. Hudi generation
prepares no ORC C++ helper, even though the pinned Hudi Java cohort contains
ORC libraries. Preserve that cohort and its independent readback requirements;
do not delete JAR dependencies by matching format names.

The current shared dataset/options modules mix row, Arrow and Parquet code and
validate all format drafts. They must be split so a selected writer does not
inherit unrelated adapters or validation. Validate the selected options and
their true prerequisites before creating staging output. A generator-only
profile still performs the existing output completeness/path/ownership checks;
these checks do not require opening an Inspection Session.

Published outputs can always use the existing authorized Reveal operation.
Open generated target is offered only when that target's matching open function
is also admitted. Absence of inspection does not cause auto-installation, hidden
worker launch, an implicit compilation, or a silent change of format. Lifecycle
conditions such as stale generation output references continue to apply.

## Missing capability, source evidence and selected navigation

The host keeps a frozen operation-capability snapshot distinct from native
file/table evidence. The following semantic outcomes must remain distinguishable;
wire enum spelling and visual placement are specified by the startup/frontend
contracts.

| Situation | Required interpretation and behavior |
| --- | --- |
| Known function not selected | notSelected; no operation dispatch or hidden dependency activation |
| Function has no format-native counterpart | notProvided; for example CSV Introspect, never a dummy implementation |
| Unknown requested capability or broken required closure | Configuration/package rejection; no partially admitted function or Session |
| Recognizer selected but open absent | Candidate is only a discovery hint; Open unavailable without an Open Attempt |
| No admitted recognizer | Generic/unrecognized entry or explicit missing-inspector state based on host knowledge; no negative notTarget conclusion from an unexecuted recognizer |
| Selected capability with incompatible/missing frontend, native code or helper | Invalid selected package, rejected before use |
| Forged or stale call to an unselected operation | Stable unsupported-capability/epoch failure before source I/O or staging |
| Source corruption, drift or unsupported provider semantics | Existing native availability/failure outcome, distinct from build selection |
| Worker lost | ADR-0133 epoch failure and drain; not a change in selection |
| Optional capture budget exhausted | Existing notRetained outcome; never used to describe an unselected view |

Capability admission succeeds only for a complete selected package. A valid
source's optional capture failure, or a native query-disabled outcome, does not
turn that already-admitted package into an invalid installation.

Outline, Breadcrumb, Quick Navigation, pickers, actions and contextual Tools
project the selected route space. Selection does not depend on which Editor
route happens to be active. Within the selected space, the Outline remains
complete, bounded/lazy and independent of route navigation under ADR-0074.
Required navigable ancestors and acquisition actions are included through hard
function dependencies. Display-only ancestry remains available from the Open
kernel, with links conditional on selected functions. Optional outgoing links
use offersWhen and cannot target unregistered routes.

This refines the current unconditional File Preview availability and the
assumption that every format route is present. It does not alter the six fixed
host Tool identities, Tool Dock ownership, Tab/Session lifetime or retained
structure. A function may supply multiple distinct views within those host
seams; it cannot add an arbitrary new Tool identity here. Detailed module/CSS/
shared React registration belongs to the frontend ticket.

## Representative resolved selections and acceptance

| Requested selection | Must resolve | Must not activate solely from this selection |
| --- | --- | --- |
| csv.open + csv.contract + csv.preview | Complete CSV capture, schema/contract, preview reader and matching views | SQL/Run, writer/TPC-H, other formats, ORC/Hudi helpers |
| parquet.page-introspect | Page/Column Chunk/Row Group navigation chain, complete capture and explicit detail/sample function | Row Preview, SQL Query, Generator |
| parquet.query | Complete Parquet Open and exact provider/engine/Run function | Generator or unrelated table formats |
| paimon.logical-preview | Complete Paimon Open including mandatory mixed child capture, native logical reader and execution gate | Public SQL action or standalone child workers |
| paimon.child.orc.stream-introspect | Paimon open/membership, embedded ORC structure/detail/sample implementation and views | Standalone orc.open or ORC Generator helper |
| iceberg.open + iceberg.files | Complete admitted Iceberg and child capture plus file-identity views | Promise of Query for active non-Parquet files |
| delta.open / hudi.open | Their complete native revision, provider-qualification and Parquet capture closure | Assumption that public Query absence removes every engine crate |
| orc.generate | TPC-H, output validation, ORC writer and C++ resources | Inspection, DataFusion added by orchestration, Hudi/JVM resources |
| hudi.generate | TPC-H, output validation and complete Hudi Java resources | Rust Hudi inspection/provider, ORC C++ helper |
| Any generate-only profile | Existing generation validation/publication and authorized Reveal | Automatic inspection or Open |

Rows distinguish public operation activation from shared compiled libraries.
Every library or resource that remains must have a reason in the resolved
closure and locked build graph; there is no blanket DataFusion-free claim for
all functions other than Query.

Required proof includes deterministic dependency resolution and cycle/unknown
rejection; selected native/frontend/resource agreement; unchanged complete Open
accounts with presentation omitted; source evidence distinct from notSelected;
no orphan routes/acquisition controls; static child scopes without standalone
workers; Paimon logical Preview without public SQL; generator-only validation/
Reveal and unavailable Open; ORC/Hudi helper exclusivity; and measured complete
selected builds against the [baseline](format-plugin-build-baseline.md).

Frontend registration and startup inventory now exercise the closure and
notSelected distinctions. #270's planner resolves the complete eight-format
function graph and stages only selected helpers, while runtime admission still
knows only providers that have landed. Complete worker Open accounts,
omitted-presentation capture, helper/Generator execution migration and measured
production selected-build targets remain future gates under their existing
tickets.
