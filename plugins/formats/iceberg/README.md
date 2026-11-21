# Iceberg format plugin

Before changing local source recognition, dependencies, adapters or acceptance,
read the [table format plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md).
Use the [Iceberg leaf guide](../../../crates/prisena-iceberg/README.md) for JSON
admission, projections and source selection and the
[pinned source guide](../../../third_party/iceberg-rust/README.prisena.md) for
normalization and reader injection.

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
