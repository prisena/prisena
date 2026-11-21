# Paimon format plugin

Before changing capture, dependencies, adapters, Query or acceptance, read the
[Paimon plan](../../../docs/PAIMON_PLUGIN_PLAN.md). The
[native adapter guide](native/README.md) owns the supported profiles. Read the
[Paimon leaf guide](../../../crates/prisena-paimon/README.md) for JSON, OCF,
normalization, reconciliation and codec bounds. The [change prerequisites](#required-reading-before-changing-paimon) cover those paths.

## Architecture integration checkpoints

These checkpoints preserve the source and acceptance dates in their records.

The intermediate Paimon development plugin uses its bounded leaf, the SDK's
descriptor-relative `TableInputCapture` and covered Session publication. Open
fixes a Snapshot or explicit schema-only state and exact schemas. Retained
Document projections read no source and retain no Open Job context or deadline.
Normal admission selects the finite append or PK classifier from that captured
Schema, without retrying a refused PK profile through append. Each admitted
route holds every selected data/DV member in the original capture; Open reads
metadata, not those payload bodies.
The native Query provider maps exact field IDs and manifest partition constants;
it borrows the actual Task Arc and prepays source/schema/Arrow ownership from
original P/W. Every scan uses held members and the shared final Required fence.
The [adapter guide](native/README.md) owns limits,
refusals and qualification status. Component/source-constructor and actual Host
tests pass. The [exact `ed2a1203` native record](../../../docs/research/paimon-append-query-native-acceptance-20261027.md)
adds bound Host/Worker/C artifacts, confined Query, native cancellation/recovery,
source refusal and FD/shutdown cleanup for this finite append profile. These
scoped checks are not universal allocator/RSS or release qualification.
The normal PK route now has a bounded version cache, typed partition grouping,
single-BIGINT user sequence, original-to-selected field-ID mapping and the
narrower standard-DV path. A fresh scan fully reads/validates selected physical
versions and required DV frames, then seals merge output before SQL filtering,
projection or LIMIT. It uses the same actual Task and original P/W. Values,
null/offset/slice aliases and schema/error owners keep their original payment;
source stop/drain, final Required validation and account-zero remain separate.
The [current source-bound record](../../../docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
records main integration,14 Rust gates by explicit `78af00ae`/`ade0edb7` source
composition, current wire checks and a fresh ordinary Worker with2 Paimon/7
shared confined checks. Ordinary Query validates the borrowed actual Job
witness before Session/source binding; Local Preview supplies None to the same
funded binder and uses its actual local context. QueryCatalog remains absent.
The five-Function ordinary declaration selects `paimon.preview.v1` with the
finite512 MiB/K1 operational profile, thread1/partition1/batch256. The later
`paimon.physical.v1` held-footer read (ADR-0233), a sixth Function, shares that
profile and admits its own P; the 4719 acceptance does not cover it. Its named
requested-Layout payment families and actual System/std-lock/C26 cohort are
bound in the [finite native record](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md).
Original Open/Session, central framework setup, source P/W and durable result
payments remain separate; the profile is not a whole-process/RSS bound.
Paired Preview/Query and lifecycle acceptance at `4719ae70` closes the listed
finite P4/P5/P6 scope. The engine-free wire crate owns Open, retained projection
and the closed empty Preview request; window fields remain shared.

## Development failure evidence

Paimon describes classified local Open, retained Raw, held footer, Preview
and Query refusals. Preview carries the existing static availability reason.
[Paimon failure evidence](../../../docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-paimon-failure-evidence)

## Local LiveRead qualification

The finite Paimon Preview profile is Some (512 MiB/K1,
thread1/partition1/batch256) and has [source/artifact-bound local development
acceptance at4719](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md).
Its named requested-Layout, payment families and actual backend identities are
qualified for that finite plugin scope, not allocator internals or RSS. This
per-plugin operational adoption is owned by ADR-0214 and the plan under the
accepted ADR-0204 capacity mechanism. ADR-0206's historical Proposed status/body
remain unchanged; that earlier None checkpoint is not the current Paimon status.

## Shared source-binding verification

The selected Paimon cohort has [source-bound shared component results](../../../docs/research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures)
at `30bb6e41` / `46c138f4`. These do not activate an adapter, Some profile, Rows or factory or
qualify native adoption.

## Local development scope and native evidence

The local read-only Paimon development plugin follows [its execution plan](../../../docs/PAIMON_PLUGIN_PLAN.md)
under [ADR-0214](../../../docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md).
`paimon-development.json` adds retained inspection of the selected Snapshot,
exact schemas, manifest metadata, active-file identities, index declarations and
captured bytes. Metadata has [fresh scoped native acceptance](../../../docs/research/paimon-metadata-main-integration-acceptance-20261026.md)
at `2af3261e`. Finite ordinary-append SQL has scoped component, confined Worker
and [paired native Query acceptance](../../../docs/research/paimon-append-query-native-acceptance-20261027.md)
at `ed2a1203`; that acceptance remains bound to its append source/artifacts.
The normal entry point now implements finite primary-key MOR and the narrower
DV profile. The ordinary declaration now includes logical Preview beside metadata inspection
and read-only Query. Its [finite local native acceptance](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
at `4719ae70` closes the listed append/PK/DV, Preview/Query and lifecycle scope,
including the512 MiB/K1 operational profile. Source-labelled Rust, wire, confined
and paired App evidence remain separate. Unlisted profiles and release
distribution are not qualified; Parquet remains the default product. The [adapter guide](native/README.md)
states the exact supported profiles, refusals and qualification limits.

## Selecting Paimon in development

Paimon (`paimon-development.json`) offers Open, Metadata Preview, finite logical
Data Preview and read-only Query through five declared Functions. Append/PK/DV
profiles and explicit refusals are owned by the [adapter guide](native/README.md).
Its [current Rust and ordinary-child results](../../../docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
are paired with [finite native acceptance](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
of the512 MiB local development profile at `4719ae70`. Parquet remains the only default product.
To select only Parquet and Paimon, start with
`PRISENA_BUILD_CONFIG=build-configs/paimon-development.json bun run dev` and
choose **Paimon table**, then its local table root.

## Product scope and recorded work

On 2026-10-26 the owner authorized a new local read-only Paimon development
plugin ([ADR-0214](../../../docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md)).
The [Paimon plan](../../../docs/PAIMON_PLUGIN_PLAN.md) tracks bounded inspection and
Snapshot-correct Preview/SQL, including primary-key merge/delete targets.
Metadata-only and append-only stages are intermediate. Writing, remote access,
catalogs and default-product inclusion remain outside that work. Its pure metadata protocols and current
official-writer fixture/identity comparisons are implemented under
[ADR-0215](../../../docs/decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md);
`paimon-development.json` selects Open, Metadata Preview, finite logical Data
Preview (whose append rows name their data files, and each held append file's
page reads its own rows, 2026-10-29) and Query through five Functions. A sixth, `paimon.physical`, draws a
held data file's Parquet footer pages (ADR-0233, 2026-10-28); it has Rust, Host
and spawned confined checks but no native acceptance. Metadata has [fresh scoped native acceptance](../../../docs/research/paimon-metadata-main-integration-acceptance-20261026.md)
at `2af3261e`. The finite append reader has component/source-constructor, actual
confined Worker and [paired native Query acceptance](../../../docs/research/paimon-append-query-native-acceptance-20261027.md)
at `ed2a1203`, including source refusal, cancellation/recovery and resource
retirement. Its [guide](native/README.md) owns the finite
profile and explicit row refusals. Normal `create()` now selects finite append
or PK admission from the captured Schema. The finite MOR profile includes typed
partition groups, one BIGINT user sequence and admitted field-ID mappings; DV is
restricted to unpartitioned/internal-sequence/same-Schema files with no active L0.
The [current source-bound record](../../../docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
separates the14-gate `78af00ae`/`ade0edb7` Rust composition, wire checks and
ordinary confined results from [paired native acceptance](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
at `4719ae70`. The listed finite P4/P5/P6 local development scope is complete,
including the512 MiB/K1 Preview operational profile, one thread/partition and
batch256, source refusal/recovery and Session/Run/FD/Quit lifecycle. Unsupported
profiles remain explicit metadata-only shortfalls. This does not extend to
remote stores, writes, catalogs, RSS guarantees or release distribution.
Parquet remains the only default product, and no official Paimon
core/provider is selected as an application dependency.

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `paimon-development.json` | `parquet` and local `paimon` Open/Metadata Preview/finite logical Data Preview/Query through five Functions. The512 MiB/K1, thread1/partition1/batch256 local development profile has [finite native acceptance at4719](../../../docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md), with separately labelled Rust/wire/confined evidence. A sixth Function, `paimon.physical` (held data-file footer pages, 2026-10-28), shares that profile and has Rust, Host and spawned confined checks but no native acceptance. Query-disabled selection keeps five Functions including Preview. Generate applies only to Parquet; controls remain development-only. Unlisted profiles, remote/write/catalog and release scope remain outside this acceptance. |

## Required reading before changing Paimon

**Paimon reintroduction:** ADR-0214 authorizes a new local read-only
development plugin. Before changing its dependencies, capture, adapters,
Query or acceptance, read `docs/PAIMON_PLUGIN_PLAN.md`. Metadata-only and
append-only stages are intermediate; the plan owns logical-row targets and
source-bound acceptance. Before changing Paimon JSON, OCF, normalization,
reconciliation or codec bounds, read `crates/prisena-paimon/README.md`.
Pure protocols, finite append/PK Query and ordinary Preview are implemented;
the plan owns the source-bound Rust/confined and finite paired-native
qualification of its local development profile. Earlier metadata acceptance
remains bound to its original source; broader profiles/release stay separate. ADR-0215 owns the existing-registry
static-Zstandard component selection and remaining gates.
