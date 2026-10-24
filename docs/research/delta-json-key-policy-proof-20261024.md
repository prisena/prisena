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
reference cases do not establish an enabled native vulnerability, and the
unchanged active app binaries were not rebuilt to run this fix.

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

Worker selections, workspace and affected native regression remain required.
No new application build or #719 native400×270 minimum-window observation is
supplied; that separate native visual gate awaits human adjustment. Source/parser
layout and stack evidence, complete production P/W/error budgeting and
application/native row admission remain independent. This record completes the
listed leaf/source/shared-reader checks, not a native budget, goal or table migration.

- `broader-01/RESULTS.json` SHA-256 `9a0c5c0895e29dc8f67af0e1f946344466a1df99ca40ed0c8d80b4cc6a289060`.

- `complete-cohort-02/RESULTS.json` SHA-256 `dae5c5ed95dfea0ec8a3347e1fc750b215dafe75566d6bc4b75e3debf7f8616a`.

- `complete-cohort-02/null-proof.json` SHA-256 `0c7b48e6bdb0d23df20b2e8990262b52d0a4e619b6be7edcc17f598c5ba10a93`.

- `complete-cohort-02/native-deflate-proof.json` SHA-256 `bcad25ec96b197a98d309a300b56f3d6913a5706cd6e7f3dee889477e94da685`.

- `complete-cohort-runner-failure01.json` SHA-256 `04a5489704f1be1325e82e6e2679cf1e14f5d0f72918a3700599d972de00f9fc`.
