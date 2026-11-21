# Hudi format plugin

Before changing dependencies, capture, adapters or acceptance, read the
[Hudi plan](../../../docs/HUDI_PLUGIN_PLAN.md). The
[native adapter guide](native/README.md) describes admitted source profiles.
Read the [Hudi leaf guide](../../../crates/prisena-hudi/README.md) before changing
parsing, selection or source quotes. Follow the [required reading](#required-reading-before-changing-hudi)
for Preview staging and nested frame funding.

## Architecture integration checkpoints

These checkpoints preserve the source and acceptance dates in their records.

The Hudi development source now declares Open, Data Preview and read-only
Query, and a metadata read of each held base file's Parquet footer
(`hudi.physical`, ADR-0233) on the Preview's local profile. Open retains a bounded SDK table capture and, for its narrow v6 COW
profile, an owned selected-member recipe; no Parquet rows are read during Open.
Raw 6/1, 8/2 and 9/2 inspection keeps its original metadata scope. Actual Required
descriptors, complete Discovery witnesses and an empty Required archive close
the recipe; unsupported semantics keep labelled raw evidence. The Session
retains original C and source identity/Revision, never its Open Job/runtime.

For each candidate row operation, the private binder admits source controls,
physical schema and original latest-schema comparison under the actual Task's
planning P. It exports one no-stats StreamingTable with the observed schema.
Actual funded producers receive W from that same Task/P; ranges carry Weak
operational state and pure payment. Bare buffers retain their original W lease,
and the canonical value owner retains original schema P without a source-capable
Session/Task/runtime. Required changes refuse; later ordinary commits cannot
advance the frozen recipe. `hoodie.populate.meta.fields=false` controls value
population; the observed schema may retain the exact five-field metadata prefix
or contain only user fields. User names, order, nullability and types still obey
the strict comparison. There is no schema evolution/default fill or virtual
metadata-column constructor.

The combined MOR source uses the same covered input and frozen candidate,
Query binder and factory type. One original-P attempt installs fully owned
metadata ranges/locators and same-P schema Values. Actual W admits all log bodies,
full base/eligible-Parquet records, typed deletes and complete key selection
before emitting a surviving original row. Query-wide reads share P metadata plus
two ordinary execution windows; actual P+sum(live W) use one Task pool. Each
row's exact slice+alias constructor payment follows buffers/errors; a bare schema
still requires the canonical original-P owner. No failed gate falls back to COW.
Current c0/f7 qualification is recorded in [the source record](../../../docs/research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](../../../docs/research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.


Only Hudi Preview selects the 512 MiB local Some profile (one active
Job/thread/partition, batch size 1,024). It authenticates ordinary read_table Snapshot
origin, dispatches/polls on the same runtime and passes the original Task Arc.
The pre-existing pure ProviderPayment Arc enters the actual unwind slot before
source work. Preview retains the original P and uses two W invoices from that
same P: bounded staging of at most 100 rows/nonempty batches, then the borrowed
actual-shape encoder quote and direct encode into the real receiver's fixed
writer. The nominal payload is minted after final read admission; no legacy
output Vec conversion supplies it. Ordinary returns drop stream/plan aliases
before awaiting source cleanup/final verification; typed-empty/schema values
remain held through encoding. Unwind requests stop and uses central failure
cleanup without claiming a successful final Required fence.
Worker runtime join, owning-payload-before-slot release and authoritative
account-zero are separate central gates. Query continues through shared read-only
SQL and Run settlement. Source213 and94 scoped Worker/native checks are in
[the source record](../../../docs/research/hudi-cow-mor-integration-verification-20261028.md). Their completed workflows retain separate source
and artifact labels. Source94 has 34 passing Worker test selections, two strict
test-only failures and pending latest-main integration. The `4fc02769` record
qualifies metadata only. The
[native guide](native/README.md) owns finite source/read/
schema/ownership limits; the [plan](../../../docs/HUDI_PLUGIN_PLAN.md) keeps final stages open.

## Development failure evidence

Hudi describes classified local Open, held footer, Preview and Query
refusals. Raw Properties evidence stays inline in the Open Document.
[Hudi failure evidence](../../../docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-hudi-failure-evidence)

## Local LiveRead qualification

Hudi's development candidate selects Some for `hudi.preview.v1`
(512 MiB, one active Job, one thread/partition, batch size1,024), and the later
held footer read `hudi.physical.v1` shares that profile. Its real
in-process callback gate passes success, typed empty, checked-data failure and
recovery with original-account/Task/pool retirement. Later actual source752c
Some/closed-Worker and matched-App/native evidence qualifies the finite scope;
83 adds separate BrowserMock appearance evidence. The
[Hudi plan](../../../docs/HUDI_PLUGIN_PLAN.md) retains each source and explicit limit.

## Local development scope and native evidence

The local Hudi development source now declares Open, Data Preview and read-only
Query through that same plugin path ([execution plan](../../../docs/HUDI_PLUGIN_PLAN.md)),
and draws each held base file's Parquet footer pages (`hudi.physical`; Rust,
Host and confined checks, no native acceptance yet).
Open retains bounded properties/raw metadata and, for a narrow v6 COW profile,
a frozen held-member recipe; it reads no Parquet rows. Candidate Preview and SQL
validate the latest captured schema and checked physical subset per operation.
Current c0/f7 qualification is recorded in [the source record](../../../docs/research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](../../../docs/research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.

Scoped native acceptance at `4fc02769` covers active
metadata only ([record](../../../docs/research/hudi-active-metadata-native-verification-20261027.md));
the earlier properties-only `c64fb874` record remains separate. No Hudi write or
Generate capability is planned.

## Product scope and recorded work

On 2026-10-26 the owner requested a local read-only Hudi development plugin
through the current generic path
([ADR-0213](../../../docs/decisions/0213-reintroduce-local-read-only-hudi-plugin.md)).
The [Hudi execution plan](../../../docs/HUDI_PLUGIN_PLAN.md) separates Open/metadata,
COW snapshot Preview/SQL, MOR merging and fresh integrated acceptance.
Current development source declares Open, Data Preview and read-only Query.
Open presents literal local `hoodie.properties`, bounded active filename/raw
pages and a frozen held-member recipe for the narrow v6 COW profile; it reads
no Parquet rows. Candidate Preview/SQL validate the actual latest captured
schema and checked physical subset for each operation. A nonempty recipe page
offers a Rows block without inferred columns or total; empty or unsupported
recipes refuse row operations. Current c0/f7 qualification is recorded in [the source record](../../../docs/research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](../../../docs/research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.


The MOR source connects candidate Open, original-P metadata/schema admission
and a full original-W typed-delete/legacy-overwrite snapshot to the same
Preview/SQL factory. Complete input selection precedes every original output
row. Native source213 update/delete/cancel/revision/retention/normal-Quit checks
and the narrower94 delta retain their separate source/artifact labels.

Inspection adds paged COW declarations/observations and a latest declared
logical-schema TreeTable with original Raw links. Existing generic blocks and
one bounded whole-result encoder serve these pages. The 375 real Worker
recordings have independent audit0; exact scopes and remaining gates are in
[the source record](../../../docs/research/hudi-cow-mor-integration-verification-20261028.md).
The active metadata-only native qualification at `4fc02769`
([record](../../../docs/research/hudi-active-metadata-native-verification-20261027.md)) and older
properties-only `c64fb874` qualification
([record](../../../docs/research/hudi-properties-native-verification-20261026.md)) keep their
original scopes. Neither qualifies the COW row candidate. Writes, Generate,
remote stores, catalogs and default inclusion are deferred.

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `hudi` | Open, held base-file Parquet footer pages, finite COW/MOR Preview (and each COW file slice's own rows, 2026-10-28) and read-only Query | `hudi-development.json`; the footer pages (2026-10-28) have Rust, Host and confined checks only; per-operation source/schema/physical/funding admission. [Currentc0/f7 qualification](../../../docs/research/hudi-mainf7-integration-verification-20261028.md) has passed current checks and scoped final review; prior752c/83 acceptance stays separate. Writes/Generate/unlisted profiles remain unavailable |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `hudi-development.json` | `parquet` and finite local Hudi v6 COW/MOR Open/Preview/Query. Currentc0/f7 checks are [complete and reviewed](../../../docs/research/hudi-mainf7-integration-verification-20261028.md); prior752c/83 acceptance stays source-labelled. Held base-file footer pages (`hudi.physical`, 2026-10-28) came later and have Rust, Host and confined checks only. Generate is Parquet-only; development controls remain selected |

## Required reading before changing Hudi

**Hudi reintroduction:** ADR-0213 authorizes a new local read-only plugin.
Snapshot, Preview and Query admission remain separate.
Before changing Hudi dependencies, capture, adapters or acceptance, read
`docs/HUDI_PLUGIN_PLAN.md`; before changing leaf parsing, selection or storage
quotes, read `crates/prisena-hudi/README.md`. The source-neutral leaf grants no
source or row authority. Before changing Preview staging or nested frame
funding, read `plugins/formats/hudi/native/PREVIEW_FUNDING.md` and
`crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md`. Acceptance stays
source-bound in the Hudi plan.
