# ADR-0134: Select format-native functions with complete Open capture

> [!WARNING]
> **Partially superseded on 2026-09-16 by ADR-0143, ADR-0144 and ADR-0145.**
> Semantic Function IDs, format-native meanings, complete Open capture and
> honest not-provided/not-applicable/unresolved outcomes remain. Query now uses
> explicit source-binding requirements; the fixed build packages every current
> capability; live Callability derives from Worker state and source
> applicability. Selection/compiler-pruning and `available/notSelected`
> guidance below is historical.

- **Status:** Query prerequisite, build selection and availability clauses
  partially superseded by ADR-0143/0144/0145
  on 2026-09-16. Historical status: accepted design on 2026-09-13; build-closure rule amended by
  ADR-0135 and startup selection implemented by ADR-0136 on 2026-09-14.
  Production worker Open/Query/Generator migration remains unimplemented.
- **Decision ticket:** [Define selectable format capabilities and the required reader, writer, and helper dependency closure](https://github.com/prisena/prisena/issues/247)
- **Design baseline:** `ae9c2501e1c5b94ef73f7be6b57c527b1eaf6987`
- **Refines:** ADR-0133's selected worker capabilities and dependency closure.
- **Implemented in sequence by:** ADR-0138's complete per-format cutovers.
- **Future presentation amendment:** ADR-0035/0074's complete Outline applies to
  the selected route space; ADR-0040/0045's File Tool admission becomes conditional
  on selected Preview/Introspect functions. Their implemented behavior remains
  current until migration.
- **Preserves:** complete required capture under ADR-0050/0051/0052, exact
  revisions and native evidence, static worker children, host authority and
  lifecycle gates, same-execution Query, and new-output-only Generator.

## Decision

Select **format-native functions**, not only the common inspect/query/generate
buckets and not a flag for every page or visual element. The owner requested
finer capabilities because each format presents different concepts, and then
accepted function-level grouping, complete required Open capture and independent
Generator.

Each Format Capability has a namespaced identity, hard functional prerequisites,
private implementation/resource dependencies, provided operations/View Modules,
and conditional outgoing actions. Functions may supply several native pages and
contextual views without making their shapes universal.

A format's open function includes its complete mandatory capture kernel and a
minimum usable root/revision/Evidence presentation. Other schema, native
navigation, Quick Look, Preview and Introspect functions are independently
selectable. Missing presentation never omits required metadata, child arenas,
provider qualification, independent audit or publication checks.

Bounded recognition can be selected without open. This adds a Discovery
operation class to the planned worker interface, preserving Root-generation
validation and discovery budgets without creating an Open Attempt or Session.

Query requires open and keeps provider, SQL safety, complete execution/drain and
same-execution evidence together. Paimon logical Preview is a separate function
using its native reader and shared execution permit; disabling public SQL does
not disable logical-read admission.

Generator may stand alone and includes only its selected writer/TPC-H/helper
closure plus all existing output validation and publication obligations. A
generate-only package permits Reveal; Open requires a separately admitted
matching open function. Neither action auto-installs or compiles a dependency.

Table children remain statically embedded in their parent's worker. Required
child capture is unconditional within the parent's open function; optional child
navigation/Preview/Introspect functions can reuse it. A standalone child worker
is required only for the optional independent-target Open action.

Use the deterministic transitive closure, not just the requested IDs, for
startup registration, advertised operations, helper/resource admission and
verification. Reject unknown, cyclic or incomplete selected dependencies rather
than silently downgrading the package. ADR-0135 maps this fine closure onto
coarse `format × {inspect, query, generate}` Rust build groups and keeps one
whole frontend build; a deselected sibling need not be pruned from the compiled
group. Keep notSelected/notProvided/package failure distinct from source
corruption, native unsupported semantics, source drift and budget-derived
notRetained.

[The capability contract](../research/FORMAT_PLUGIN_CAPABILITIES.md) owns the grouping,
dependency semantics, eight-format matrices and verification cases.

## Tradeoff and current limitations

Fine native functions preserve different Parquet, ORC, Avro and table-format
views and permit selected builds. They cost more dependency and presentation
validation than three coarse capabilities. Grouping coherent functions avoids
independent flags for every card, sample or codec; preserving complete Open
limits how much required reader/parser code can be removed.

The current Parquet/table manifests and Generator modules still compose many
dependencies unconditionally. Delta/Hudi Open can themselves require provider/
engine code; Paimon Open inventory and logical Preview use native Paimon scan/
read paths. Turning off a public Query function proves no package reduction by
itself. Existing upstream pins/default-feature policy remains authoritative.

Choosing no Generator removes its unneeded writer/helper path, but shared
libraries needed elsewhere remain in the closure. ORC generation needs the C++
helper without the Hudi JVM; Hudi generation needs its full Java cohort without
the ORC C++ executable. Java ORC jars inside Hudi are not standalone ORC support.

No new source format, remote release claim, history, reduced metadata-only Open,
general write interface, UI renderer or runtime selector is implemented here.
Frontend registration, startup admission, measured build targets and migration
remain separate decisions. Native selected-build and parity gates must pass
before these capabilities become product behavior.
