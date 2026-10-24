# Delta JSON decoded-key policy source proof — 2026-10-24

## Scope, implementation and aligned source

This record covers a bounded parser prerequisite: the neutral
[JSON leaf](../../crates/prisena-json/README.md) accepts an optional borrowed
rejected-key list, and the [Delta leaf](../../crates/prisena-delta/README.md)
selects two exact representation keys before its real Value constructor.
The [migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) retains wider regression,
production allocation and native admission gates. No wire/generated schema,
manifest/lock, SDK, OCF gate, production feature, capability or row change is
part of this six-file fix.

The executed/reviewed source is `d6bc3c7151234032985153618141e579b59af420`, with
original main parent `6fa21acf7f81c166a93f7419b0fa36cc1b362e0d`. It includes the
real shared-parser repair2eb862f0 and the subsequent two-reference observation
at d6bc. Independent Standards and Spec reviews at that exact source each
report0 actionable findings. During the recorded gates, all7,419 protected paths
and active application-pair observations remain unchanged.

The current aligned source is `088d2162dac9b42476ce43156ad5850b1265de12`, on
actual main `804761b23f69dcf7f71fe6a537dd29172dd23a25`. All six fix files are
byte-identical to the tested/reviewed source. The30 upstream changes outside
the fix match the new main exactly; alignment has no conflicts, and root
manifests/locks match the tested head. The full16 gates were **not** repeated
for that parent alignment. No fresh aligned-head test/review result is invented
from file equality. `alignment-main804.json` records that distinction.

| Fix path | SHA-256 at tested and aligned sources |
| --- | --- |
|`crates/prisena-delta/README.md`|`ec7779ce20aaa3cfe59d1ba028aa9e073d59aeef51ed8c8beb879389f21c78f4`|
|`crates/prisena-delta/src/json.rs`|`8a232fa55265609d7e65f138e4cddd1c722abeb61de46ec4b0865ce5d1df20d2`|
|`crates/prisena-delta/src/tests.rs`|`f9d36795915b7d248990d735af4c9bfd186d4ef03b21f9f0abb46dd4cc1f9d31`|
|`crates/prisena-json/README.md`|`8de33a59b21fccfbbe2f4de9b2871e270fa740786453dec901512fd512af038b`|
|`crates/prisena-json/src/lib.rs`|`95fcf76481d918725060e8ba684127ca75c70888a03c0a51dd2a451151346446`|
|`crates/prisena-json/src/tests.rs`|`d4b11dce4ad7a2a8027ebfc116cacd5d0ea5e60ca277e94d8d68cbbc11697559`|

The two leaf README edits are already part of those source commits; this record
does not replace or duplicate them. The later owning-document publication and
its independent final review remain separate from the d6bc code reviews.

## Neutral grammar, caller policy and original payment

The existing `preflight` still delegates with an empty list, admitting one
complete JSON value under its original limits and checkpoint schedule.
`preflight_with_rejected_keys(bytes, limits, rejected_keys, checkpoint)` accepts
only the caller's borrowed `&[&str]`. It has no Delta/serde name, dependency or
arbitrary policy callback. It compares the existing decoded object key after
that key's original string/node/item/UTF-8/escape limits and allocation payment.
No second decoding pass, copied key, retained owner or new heap allocation is
introduced by the policy.

Every visited list entry first calls work(1), including empty or duplicate
entries, then the existing comparison meters bytes and its terminal length
comparison. Huge lists cannot consume unbounded free traversal. Comparison work
uses the same cumulative max_work_steps and original cooperative checkpoints;
the memory ceilings are not increased. Empty-list calls execute no new list
iteration, preserving prior stats/limits/checkpoints, including zero limits.

An exact match returns `JsonError::KeyRejected { offset }`, where offset is the
original key's opening quote. It contains no key/source excerpt. It is a caller
policy result, separate from `Syntax`: the parser may not yet have examined a
later grammar defect. Earlier limits and original interruption causes retain
their classifications and precedence. The fixed128-container hard recursion
ceiling remains. The borrowed slice is only a source-level Parser field; it is
not an observed compiler SizeDelta or a proven stack-frame increment. Exact
layout, stack, allocator and native-budget consequences remain to be validated
in their required cohorts.

## Two legal JSON names restricted by Delta

The real shared Delta parser passes exactly:

- `$serde_json::private::RawValue`
- `$serde_json::private::Number`

These names are legal JSON object keys. Delta's new input policy refuses their
**complete decoded spelling** at any object depth or member position, including
Unicode-escaped spellings. Literal, escaped, first, later and nested occurrences
refuse before separate semantic heap admission and serde Value construction.
A string value containing either name is ordinary data, as is a different key
with a suffix. This is neither a new neutral JSON syntax rule nor a prohibition
on all private-looking strings.

Some serde feature branches can reinterpret these first-key names instead of
preserving an ordinary object's representation. The restriction is deterministic
in all tested modes, including modes in which that serde branch is disabled.
It is installed in the existing shared input used by actions, embedded
schemaString, statistics and selected checkpoint JSON, rather than in a native
row-profile filter after Value construction.

Delta keeps its original lexical working permit and cumulative work account.
On error the permit drains through its existing owner; on success lexical
scratch drains before semantic storage. Interrupted(E) maps to DeltaError::Input
with the same concrete original cause. The existing lexical/Value ceilings and
final immutable JSON ownership remain; no extra policy allocation credit or full
native budget is claimed. The test-only Value-constructor sentinel observes
both rejection-before-construction and a genuinely admitted positive control.
The schema test uses the real Delta inspect entry and original source metadata,
not only a standalone serde oracle.

## Genuine RED: original Delta entry, no compile-error substitute

`red-01` keeps the real Delta parse entry on its original unrestricted preflight
while introducing the refusal assertions and neutral API. Its four commands
have0 compiler errors and unchanged protected-source/active-pair observations:

| Recorded RED command | Passed / failed | Exit | Seconds |
| --- | --- | ---: | ---: |
|01-neutral|18 /0|0|7.055|
|02-delta-off-red|0 /3|101|7.047|
|03-schema-off-red|0 /1|101|1.016|
|04-delta-raw-on-red|0 /3|101|5.025|

RawValue reference output is false in the feature-off unit and true in the
explicit raw_value unit. The schema failure demonstrates the new refusal
assertion against the actual original parser. These are genuine semantic
assertion failures; a test compilation error did not stand in for a RED.
Restored GREEN uses the real key-policy parser entry without weakening the
new refusal, ordinary-value/suffix, original-cancellation or positive controls.
The complete original commands/source records remain in `red-01/RESULTS.json`
and `red-application.json` under the TMP evidence set.

## Actual serde unit features, not a workspace metadata union

A broad source/workspace metadata graph can include feature names selected by
other members or proof scopes. Its resolved feature union does not prove the
serde library actually compiled/selected for one command. This proof records
the `serde_json@1.0.151` library target's actual Cargo `compiler-artifact`
features for every Delta test mode, then independently parses both RawValue and
Number reference behavior from that same unit's test output. Both observations
must agree. A workspace-level metadata union is not substituted for either.

All six modes explicitly use `--no-default-features` on the Delta leaf. They
verify the JSON-only unit, not the optional checkpoint/helper/reader or native
Worker composition. Features listed below are the **actual library artifact**
sets; true/false are the independent reference branches:

| Mode | Actual serde library features | RawValue / Number |
| --- | --- | --- |
|base|default, std|false / false|
|ordered|default, indexmap, preserve_order, std|false / false|
|raw|default, raw_value, std|true / false|
|ordered-raw|default, indexmap, preserve_order, raw_value, std|true / false|
|arbitrary|arbitrary_precision, default, std|false / true|
|all|arbitrary_precision, default, indexmap, preserve_order, raw_value, std|true / true|

The reference tests observe feature behavior but never choose Delta's refusal
policy from that observation: both exact keys refuse in every mode. Explicit
raw_value/arbitrary_precision flags here select test cohorts. No production
manifest/feature is enabled by this change. The source hazard and feature-on
reference cases do not establish an enabled native vulnerability. The active
#719 pair was unchanged during those leaf runs; the later separate2f33 build
and native acceptance are recorded below.

## Completed GREEN records and runner recovery

All16 completed records in `FINAL-green-d6bc.json` bind d6bc, exit0 and equal
source/active-pair observations. Neutral18 and each Delta64 suite have0 failures,
0 ignored and0 filtered. Seven corresponding strict checks plus four-source
format and the original base-to-head diff pass. All six actual artifact/reference
feature pairs above match. Disk guard does not stop any completed green gate.

| Gate | Result | Exit | Seconds |
| --- | --- | ---: | ---: |
|01-neutral|18 tests|0|2.011|
|02-neutral-strict|strict|0|3.012|
|03-delta-base|64 tests|0|2.026|
|04-delta-base-strict|strict|0|3.023|
|05-delta-ordered|64 tests|0|5.046|
|06-delta-ordered-strict|strict|0|3.022|
|07-delta-raw|64 tests|0|2.029|
|08-delta-raw-strict|strict|0|2.023|
|09-delta-ordered-raw|64 tests|0|1.021|
|10-delta-ordered-raw-strict|strict|0|2.026|
|11-delta-arbitrary|64 tests|0|5.048|
|12-delta-arbitrary-strict|strict|0|2.019|
|13-delta-all|64 tests|0|5.040|
|14-delta-all-strict|strict|0|2.022|
|15-format|format|0|1.012|
|16-diff|diff|0|1.009|

There is also a preserved **incomplete first gate09 attempt**. Its log shows
64 tests passing, but the TMP runner tried bool.get on a scalar JSON stdout
record; merged stdout/stderr also interleaved a reference line. The subprocess
exit was not persisted, so that attempt is not recorded as a passing gate.
`green-runner-failure01.json` preserves the failure. Only the TMP runner is
repaired to ignore non-object JSON and separate stdout/stderr. The first eight
completed passes remain; the same source/commands resume09..16 in
`green-02-resume`. Final16 records are distinct from that extra incomplete
attempt. No production/test assertion, limit, compiler profile or command is
changed to turn the attempt green.

Exact executed argv at d6bc, from the repository root (the final diff correctly
uses its original6fa21acf parent, not the later804761b2 alignment):

```sh
# 01-neutral
cargo +1.98.1 test -p prisena-json --lib --locked --offline -j 1

# 02-neutral-strict
cargo +1.98.1 clippy -p prisena-json --all-targets --locked --offline -j 1 -- -D warnings

# 03-delta-base
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features -- --nocapture

# 04-delta-base-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features -- -D warnings

# 05-delta-ordered
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features --features serde_json/preserve_order -- --nocapture

# 06-delta-ordered-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features --features serde_json/preserve_order -- -D warnings

# 07-delta-raw
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features --features serde_json/raw_value -- --nocapture

# 08-delta-raw-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features --features serde_json/raw_value -- -D warnings

# 09-delta-ordered-raw
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features --features serde_json/preserve_order,serde_json/raw_value -- --nocapture

# 10-delta-ordered-raw-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features --features serde_json/preserve_order,serde_json/raw_value -- -D warnings

# 11-delta-arbitrary
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features --features serde_json/arbitrary_precision -- --nocapture

# 12-delta-arbitrary-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features --features serde_json/arbitrary_precision -- -D warnings

# 13-delta-all
cargo +1.98.1 test -p prisena-delta --lib --locked --offline -j 1 --message-format=json-render-diagnostics --no-default-features --features serde_json/preserve_order,serde_json/raw_value,serde_json/arbitrary_precision -- --nocapture

# 14-delta-all-strict
cargo +1.98.1 clippy -p prisena-delta --all-targets --locked --offline -j 1 --no-default-features --features serde_json/preserve_order,serde_json/raw_value,serde_json/arbitrary_precision -- -D warnings

# 15-format
rustfmt +1.98.1 --edition 2024 --check --config skip_children=true crates/prisena-json/src/lib.rs crates/prisena-json/src/tests.rs crates/prisena-delta/src/json.rs crates/prisena-delta/src/tests.rs

# 16-diff
git diff 6fa21acf7f81c166a93f7419b0fa36cc1b362e0d --check
```

## Portable evidence identities and remaining gates

Evidence is in the TMP directory `prisena-json-key-policy-main/`; no machine
workspace or transient fixture path is needed to identify it:

| Record | SHA-256 |
| --- | --- |
|`FINAL-green-d6bc.json`|`f408d861817eb6c18e20174ea86eacbac538f86cbb0658fdc81e0f3cb1ba06ce`|
|`red-01/RESULTS.json`|`579f9d1f26859c780a106361ac21d25b41d4e56e9f0a5752fe3290ca4498741f`|
|`green-runner-failure01.json`|`ed62f5bf3187838d3da3d3f2b622945162bb6a2c92fc9e28df920c1726d7654d`|
|`alignment-main804.json`|`f98fb241faec9e94f66982ce26353e0a287602e11c3309f8b11e0fba56cdaa6b`|
|`standards-d6bc.md`|`a27887ce9588529c33bb26f59da774710e985cad0fe7467f0e2c7f0bad896bda`|
|`spec-d6bc.md`|`93489358857263db87cac775a06cb8c49a27f23fb19c99482679595a0233f2b8`|

`green-01` retains gates01..08 and the incomplete09 log; `green-02-resume`
retains completed09..16 with separate stderr. Per-mode `*-serde-artifacts.json`
records and matching RawValue/Number stdout lines support the actual-unit table.
`green-source.json` is a source freeze, not itself a test result. Alignment's
six-byte-equality and unchanged manifest/lock facts do not silently rerun tests.

At owning-document source `00882673c4bfce47d7f33655c88c215b728aca58` on
main804761b2, all34 additional leaf/source/control gates pass with every tracked
source and the active719 pair unchanged. Delta checkpoint replay passes127 tests
in each default/ordered map mode and both strict checks. The ten independent OCF
modes (light, checked, five codecs, Complete, native Complete, all) and their
strict checks pass; Complete has30/null and33/native-or-all tests. Existing Avro
passes20, and the physical helper passes28/light and109/physical. Both checked
reader source inventories and the synthetic cohort-refusal controls pass.

Both **actual** Complete OCF accepting root builds also pass the unchanged
two-phase gate: null and native Deflate bind46/52 actual library artifacts,
respectively. The original OCF source bytes are ordinarily rebuilt after a
source-mtime-only trigger and source stamp; no flags, profiles, cache keys or
production features change. Exact Cargo compiler-artifact events select the
emitted hashed rmeta's sibling rlib, whose hash equals Cargo's emitted root
rlib alias. The first temporary selector incorrectly expected a hashed rlib in
the emitted filenames after a successful build; that preserved runner failure
ran no cohort check. The corrected attempt02 supplies both real proofs, rather
than relabeling attempt01 as success. Reused dependency artifacts retain their
fresh labels. No complete-consumer or independent reader harness rerun is
claimed by these root tests; those sources/handoffs are unchanged.

The later2f33 standard, paired-Worker and native regression below complete
those gates for this fix. The separate #719 native400×270 observation remains
outstanding. Source/parser layout and stack evidence, complete production
P/W/error budgeting and application/native row admission remain independent.
This record does not complete a native budget, goal or table migration.

- `broader-01/RESULTS.json` SHA-256 `9a0c5c0895e29dc8f67af0e1f946344466a1df99ca40ed0c8d80b4cc6a289060`.

- `complete-cohort-02/RESULTS.json` SHA-256 `dae5c5ed95dfea0ec8a3347e1fc750b215dafe75566d6bc4b75e3debf7f8616a`.

- `complete-cohort-02/null-proof.json` SHA-256 `0c7b48e6bdb0d23df20b2e8990262b52d0a4e619b6be7edcc17f598c5ba10a93`.

- `complete-cohort-02/native-deflate-proof.json` SHA-256 `bcad25ec96b197a98d309a300b56f3d6913a5706cd6e7f3dee889477e94da685`.

- `complete-cohort-runner-failure01.json` SHA-256 `04a5489704f1be1325e82e6e2679cf1e14f5d0f72918a3700599d972de00f9fc`.


## Standard gates and separate native acceptance at2f33

At source `2f33c38e51f3538f61b2dfb5474fb2a06ff01cf3`, all13 standard gates
pass with pinned Rust1.98.1, jobs1 and ordinary profiles/targets. All tracked
source and the old #719 binary pair remain equal before/after. Commands are
`cargo +1.98.1 test --workspace --locked --offline -j1`, workspace/all-targets
Clippy with `-D warnings`, `bun run default-worker:check`, `format-host:check`,
`format-plugins:check`, `wire:check`, `plugin-imports:check`,
`frontend-selection:check`, `bun test tests`, `bun run build`, `marks:check`,
workspace rustfmt check and diff check against main804761b2. Workspace totals
are1,526 passed/24 existing ignored across61 suites; the full Worker matrix
has22 selections, wire98 schemas/two generated outputs, and frontend2,395
passed/0 failed across208 files.

The initial workspace attempt stopped at the absent ignored generated icon;
the standard icon command repaired that prerequisite before successful tests.
Two Worker-matrix attempts were interrupted by the8GiB free-space guard. Their
partial successes do not count as a full matrix pass; the later complete
ordinary retry does. Only individually inventoried unused ignored compilation
products were cleaned after process/open-file checks, preserving source,
locks, actual artifact proof records and both app pairs. No profile, RUSTFLAGS,
target-directory or cohort-gate workaround was introduced.

`bun run app:build --debug --bundles app` then builds the ordinary release
Worker and debug Host in this worktree's own target. The explicit selection
contains Parquet, ORC, Avro and Delta, Query, existing Parquet generation and
Query test controls. Its SHA-256 is
`14dbd02e08f762975707fb66dccbf164d54d0663c5938e0fb40c5bbe400a6aec`.
It neither overwrites nor accepts the separate older #719 pair. The old visual
cohort normally quits and is independently reaped before the new app launches.

| Built2f33 executable | Bytes | SHA-256 |
| --- | ---: | --- |
| Host |101,494,120|`dd5d344e1b5dd675c3f267d44cba197b1cdc21a1e01f4dbc1a8d647375eb763a`|
| Worker |167,102,192|`91c987dd1f7f5f1c60d6dde5789f91c30a544d7d30ca4febea00b52ac479a231`|

The first paired command used the broad `spawned_worker -- --ignored` filter.
Its nine tests include the separately gated resource-pressure probe, which
fails at its required `PRISENA_RESOURCE_PRESSURE_FIXTURE` environment lookup
before Open/SQL; the intended eight tests pass. That aggregate command remains
exit101,8 passed/1 failed. The explicit corrected command adds
`--skip host_query_tests::resource_probes::spawned_worker_capture_maps_streams_resources_and_spill`:
all eight intended tests pass,0 ignored. It uses
`cargo +1.98.1 test -p prisena-default-worker --lib --locked --offline -j1
--no-default-features --features
plugin-parquet,plugin-orc,plugin-avro,plugin-delta,query,generate,query-test-controls
spawned_worker -- --ignored --test-threads=1 --nocapture` plus that skip,
with the exact built Worker supplied through `PRISENA_SMOKE_WORKER`. Seven
Parquet lifecycle/query/generation cases and the Delta checkpoint retained-Bytes
case execute against the actual confined Worker. No product/test source or
assertion is changed to repair the selection error.

### Real native observations

Native CUA observes Host71146 with child Workers Delta71755, ORC72084,
Avro72167 and Parquet72545, all from the pair above. The new create-only
disposable fixture root holds eight hash-checked copies of previously verified
inputs; canonical/tracked fixtures are untouched.

- Delta opens version9 over checkpoint8, with2 active files,1 JSON commit,
  8 checkpoint action records and2 members. The checked sidecar has2 rows,
  1 Row Group,12 Column Chunks and22 Pages. Its captured Bytes select offset
  20,000 (`0x4E20`, byte`65`), beyond the first16KiB window.
- A new disposable commit10 containing legal JSON with the later RawValue
  key fails Open Latest with `deltaInvalidMetadata (action JSON)` and
  `JSON object key rejected by caller policy at byte 29`. A second legal
  commit10 uses a nested Unicode-escaped Number key and fails at byte38.
  The prior File Tab still selects its retained sidecar byte`65` at0x4E20.
  Both failures keep the same Delta PID and exactly its original four source
  handles. Only the new commit10 is removed; all eight originals match their
  hashes, and Retry reacquires valid version9 with the same source revision.
- ORC Preview contains4 rows; SQL `COUNT(*)`/`SUM(id)` returns4/10, with
  four plan phases and214 actual metric observations.
- Avro **Sample rows → Read rows** returns all3 rows/15 fields in the main
  Document, including nested/map/list/nullable/empty values. Its bottom Preview
  Tool's empty message on metadata pages is a distinct route, not a missing
  capability. SQL count/id sum/nested sum returns3/6/−6, with four phases and
  223 observations. `SELECT *` returns3 rows/15 columns. `DELETE FROM data`
  reaches a failed Run; subsequent count succeeds with3. Input hashes remain
  unchanged. An earlier operator mistake invoked generic Cmd+O (Parquet) for
  the ORC fixture; its error tab is retained in the raw evidence, followed by
  successful acquisition through the explicit ORC action.
- Parquet Preview pages0–49 then50–99 of6,000. COUNT returns6,000, with four
  actual plan phases and255 metric observations. The executed-plan map and
  Profile are inspected; no synthetic evidence is substituted.
- Closing seven File/error tabs retains six Runs with their real Results,
  plan phases and Profile. Delta has no Run and releases all its source handles;
  the other three Workers each retain their one actual source for their Runs.
  Each Run is selected again and its evidence remains readable before closing.
  After all six Runs close, the **same live** Host/four Workers have zero
  fixture handles. Cmd+Q normally quits; independent process observation then
  finds none of those five processes, with input/pair hashes still unchanged.

This is acceptance of the key-policy repair and existing local format
regression. It does not add Delta or Iceberg row/SQL capability, complete P/W
or source/layout proofs, or satisfy #719's separate400×270 visual observation.
The final documentation-only update retains the exact executed production
source; later leaf/core/SDK adoption must still run its own required gates.

Local evidence is under `/tmp/prisena-json-key-policy-main/`; the source-bound
records below permit comparison without treating a log path as acceptance.

| Record (relative to that directory) | SHA-256 |
| --- | --- |
|`FINAL-standard-2f33.json`|`2201e8dc4caa2a9b39ec64856fba439fb85334a53318337620e7a24f20f696ca`|
|`native/build.json`|`44ed877e5e61dde174f4087f644e2dc2ed270c805d613f7c80c63e0fb38b40a4`|
|`native/paired-tests-01/RESULTS.json`|`722a07af31a4c0966e5f78b9b6dcc559b907e80e88788b3167d2b9224536e941`|
|`native/paired-tests-02/RESULTS.json`|`d11898639ada728eaa1fb683c15113ddd5060e1243c06d7f93c8cc16a8faf27d`|
|`native/inputs.json`|`815414bff94067663f7d80beb88114c796ac7f88fc1ffea5b19f25b64f5707f4`|
|`native/process-all-runs-closed.json`|`24b46cb667d28f52c1dbedcc6f08af8f6c9ccb2de48d0f2c3d154bb4d4f70466`|
|`native/process-after-normal-quit.json`|`0f500eaae039c30c1e0e60e5f778a119143a006bc77358fd4d4206f2aebdd1b5`|
