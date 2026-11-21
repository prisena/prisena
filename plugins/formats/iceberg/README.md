# Iceberg format plugin

Before changing local source recognition, dependencies, adapters or acceptance,
read the [table format plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#required-reading-before-changing-delta-or-iceberg).
Use the [Iceberg leaf guide](../../../crates/prisena-iceberg/README.md) for JSON
admission, projections and source selection and the
[pinned source guide](../../../third_party/iceberg-rust/README.prisena.md) for
normalization and reader injection. Follow the [source and dependency checks](#source-and-dependency-policy-before-changes) for those changes.

## Open encoding and retained request checkpoints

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
The finite ordinary-Open path has component, App and confined Worker
evidence at f985. The table plan owns the feature-matrix and publication
records. [Current integration status](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)

## Development failure evidence

Iceberg's development Worker describes classified Open, Raw and held
footer failures. Preview and Query retain the existing public diagnostic
with the origin of the row-admission decision.
[Iceberg failure evidence](../../../docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-iceberg-failure-evidence)

## Historical pre-f985 evolution source checkpoint

Historical pre-f985 source checkpoint: the uncompiled Iceberg evolution source adds source-derived
original-W charges before the official flat missing-optional/Int32-to-Long
kernels. Replaced values, offsets and validity buffers retain the existing
receipt through their actual last aliases, including a wholly new NULL output.
Schema/source authority remains original P and the held-member/actual-Task path;
this stage quote authorizes no new read or ordinary callable. Its real ordinary
Job tests still require execution and the full table migration gates.

## Historical ordinary Iceberg rows source checkpoint — not verified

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

## Historical held footer source checkpoint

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

## Historical Complete qualification gates

The implemented normal Iceberg Complete path still requires metadata-native
C/process/backend, ABI/closed-Worker and actual native acceptance before adoption.

## Selecting Iceberg and earlier native checkpoints

To select only Parquet and the Iceberg development plugin, use
`PRISENA_BUILD_CONFIG=build-configs/iceberg-development.json bun run dev`,
choose **Iceberg table**, then select the table root and exact metadata JSON
member. It never discovers a latest file. The normal factory source selects
Complete current-Snapshot metadata for the supported V1/V2 source-quote profiles;
that path follows only its local referenced list/manifests under the explicit
Null/raw-Deflate Complete policy and fails without a JSON fallback on bad
references or unsupported codecs. Compiled codec features do not grant admission. Unqualified V1/V2 retain labelled JSON
declarations. This ordinary-Open behavior and finite logical Preview/SQL now
have compiled components; the [table plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md)
records completed f985 artifact/closed-Worker/native qualification and the passing feature-matrix composition; final review/publication remains pending.
The finite path is now [natively verified](../../../docs/research/delta-iceberg-local-read-only-native-verification-20261027.md); row families outside the checked profile remain explicitly unavailable.
Captured-JSON windows preserve at most 8 KiB of original source as UTF-8 JSON
or explicitly labelled continuous hex (at most 16 KiB) when text cannot display
legal DEL/C1 control bytes. Source byte offsets and UTF-8 boundaries are retained.
Automated checks on main6fa21acf pass at984db983. The paired application from
305cd0f5 passes confined and functional native checks: explicit selected metadata,
paged declarations/raw bytes, System/light/dark hex, source-change handling and
File/Run/FD/normal-Quit cleanup. A separate third cohort at the same305cd0f5
pair passes native400×270 presentation and normal cleanup. A fresh build at
37454827 on main638 passes both confined commands and a new selected-member/
UTF-8-and-hex/Parquet COUNT/Plan/Profile/retained-Run/normal-Quit smoke; that
new smoke does not reassign the earlier full/minimum observations to its source.
The [scoped record](../../../docs/research/iceberg-json-native-verification-20261024.md)
separates these selected-JSON observations and historical automated runs; they
do not accept the newer Complete factory source. Full read-only Iceberg support
now has scoped native verification of its finite ordinary local workflows.
The normal implementation connects same-Open finite row descriptors, generic
Rows, registered SQL and central-Task Preview with Some profiles and original
encoding/result ownership. The feature matrix passes by explicit source
composition; final review/publication remains open;
historical selected-JSON and dependency acceptance keep their own sources.

## Format support summary

| Format | Recorded scope |
| --- | --- |
| Iceberg (local root and selected metadata JSON) | `iceberg-development.json`: finite current-Snapshot Complete Null/raw-Deflate metadata, logical Preview/SQL and held Parquet footer workflows have scoped native verification at f985. Delete/evolution semantics retain their separate test coverage and limits. Labelled JSON compatibility remains; the full feature matrix passes by explicit source composition; final PR review/publication remains pending. [Current status and limits](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `iceberg` | Finite current-Snapshot Complete Null/raw-Deflate metadata, labelled JSON compatibility, ordinary Document Rows/Preview/SQL and held Parquet footer inspection; no latest discovery | Local read-only development (`iceberg-development.json`); finite ordinary workflows natively verified at f985; [exact coverage, unavailable families, passing matrix composition and remaining final review/publication](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `iceberg-development.json` | `parquet` and finite local read-only `iceberg`: current-Snapshot Complete metadata, labelled JSON compatibility, Document Rows, bounded logical Preview and held Parquet footer inspection; read-only SQL is advertised when Query is enabled. Scoped native workflow is verified at f985 and the full feature matrix passes by explicit source composition; final review/publication remains pending. Generate remains Parquet-only; `testControls` support development Query checks |

## Raw metadata window and source-bound build verification

Iceberg raw projections keep at most 8 KiB of original source per UTF-8 window.
Representable windows display original JSON; legal DEL/C1 bytes that Code cannot
represent use explicitly labelled continuous hex, at most 16 KiB, with the same
source offsets/boundaries. The 22 automated gates at 267f430b remain historical
for that revision. The corrected raw follow-up passes all 23 listed commands:
workspace at 8dc8fbb6, and style/remaining checks at test-only a9ec61e9 as bound
in the migration ledger. The workspace suite was not rerun after the equivalent
test iterator change. Recorded checks on main6fa21acf at984db983 pass workspace1548
(24 existing ignored), strict Clippy, the26 Worker matrix, wire/registration and
format gates. A new paired build from305cd0f5 passes confined/functional native,
three-theme hex and normal cleanup. A later third process cohort at that same
pair passes native400×270 presentation and normal cleanup. A fresh ordinary
37454827/main638 build succeeds in206.375s and passes confined Parquet7/
Iceberg2 and scoped selected-member/raw/Parquet/retained-Run/normal-Quit smoke.
The source-bound record pins the two distinct pairs; this fresh smoke does not
replace the earlier305 minimum measurement or historical984 automated gates.
The [source-bound record](../../../docs/research/iceberg-json-native-verification-20261024.md)
keeps those identities and historical runs separate.

## Source and dependency policy before changes

- **Iceberg source/dependency policy (ADR-0208/0212):** root Git-source patches
select the complete official core/provider inventories under
`third_party/iceberg-rust` and `third_party/datafusion-iceberg`. Read their
[source guide](../../../third_party/iceberg-rust/README.prisena.md) before changing
selection, checked-record normalization, inheritance or reader injection.
Preserve exact Git archives, full source/mode inventories, original manifests/
licenses and exact patches; run source/cohort/locked test/strict gates.
Independent fixture results do not qualify the application feature/artifact
cohort, Complete provenance, P/W or rows. Finite ordinary Complete capture,
same-capture Rows/Preview/SQL and held-footer inspection have scoped native
verification at f985. Before changing activation, source or result ownership,
read the table plan and Query funding/source section of the plugin guide;
preserve their exact source/artifact/closed-Worker/native bindings. The
passing feature-matrix composition, pending final review/publication and
unsupported families remain explicit there.
