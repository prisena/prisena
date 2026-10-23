# Complete OCF admission: scoped acceptance — 2026-10-23

[PR #710](https://github.com/prisena/prisena/pull/710) starts from merged #709
`56d1ad21deaad148e750a6d2a3140c7b86464e2e`.
[ADR-0199](../decisions/0199-admit-complete-ocf-records-through-a-neutral-guarded-path.md)
selects an optional neutral prerequisite. It does not implement an Iceberg
plugin, official normalization/provider, source authority or native table rows.
The [migration plan](../TABLE_FORMAT_PLUGIN_PLAN.md) retains P4–P8 obligations.

## Source and contract

Implementation `096873b6a71e94cea5e7137fcd8e4370669b8b90` keeps the default
OCF path light and the existing Avro surface intact. Complete reuses the same
framing/schema seam and existing checked all-column scanner, with no row limit,
to actual EOF. One current caller ledger prepays source-derived capture, schema,
constructor, codec, output, control and error overlap. The exact immutable source
Arc enters with its already covering original owner. Finite family/codec/size/
work limits are in the [leaf guide](../../crates/prisena-ocf/README.md); its checked
batch account is not the total working reservation or an RSS bound.

Success OR owning failure must outlive all retained raw Arrow aliases. A naked
Array clone has no automatic permit. Caller containers/copies/domain values and
dynamic errors need separate covering owners in the same ledger. The public
failure borrows original typed causes, with no consuming cause/guard extraction.
The neutral module has no SDK/Host/Worker/format/Session/Job/filesystem authority.

The productive acyclic nullable family is finite. Unsupported recursion,
general unions/defaults/logical mappings and other codecs refuse. Native Deflate
is separately permissioned and source/backend-gated; its strict prepass requires
exact StreamEnd/consumption under output/work caps before datum construction.
The final existing reader has its separate prior allowance. Raw metric checks
and trusted fixture semantics live only in the excluded consumer. Original Java
inputs, strict-refused original Py compressed tails and NEW null/proper-Deflate
or mutated derivatives retain distinct provenance and hashes; none is labeled
current official-writer or application Iceberg acceptance.

## Independent review and source identity repair

Initial independent Standards reports 0 findings. Spec identified one P2: a
same-version path/Git constructor replacement could pass a version-only gate
while changing allocation behavior. `977e8738f38e66b7479de8e31b026cfbf0159d0e`
changes only the two Python gate files and two owning documents; every Rust,
lock and fixture byte remains identical to 096873b6. Actual RED produces 36
assertion failures because all twelve reviewed registry constructors' path/Git/
alternate-registry replacements were wrongly accepted. Corrected full Python
suite: 12 tests pass, including both locks' source/checksum/missing/ambiguity,
versions, selected inventoried reader and renamed second-copy refusals.

The gate now requires canonical actual package identities and exact reviewed
published registry checksums in both root and accepting locks, including the
immediate ArrowData/Bytes controls. It checks the OCF forward dependency closure
and authenticates compiled reviewed-name artifacts, with inventoried ArrowAvro
the explicit path exception. Same-round compiler events, actual target/features,
resolved edges, exact fingerprint/artifact hashes and original source stamps
remain required; no newest-artifact guess. This uses the normal trusted Cargo
build-host/cache assumption, not a hostile-host attestation. Independent Spec
recheck confirms P2 resolved with 0 remaining source findings.

## Actual automated acceptance

Pinned Rust 1.98.1, jobs 1, ordinary profiles, locked/offline. Application builds
use the existing shared target; excluded consumer and the corrected independent
reader harness use their own normal targets. No RUSTFLAGS/profile/cache-key
workaround or new lint suppression is added. Actual logs retain source pre/post
hashes; a historical runner's `status: running` field is not an outcome—its real
exit, finish time and source equality determine completion.

- Ten leaf unit/strict modes pass: default/checked/each legacy codec 3 tests,
  Complete null 30, native/all 33. The original temporary stage41 proofs stay
  separate from these selected Cargo runs. Source v3 freezes 54 files; later
  fixes change Python/docs only, retaining all Rust bytes.
- Corrected gate actual accepting builds at 977e8738 pass leaf null/native/all
  46/52/62 artifacts and consumer null/native 61/62. Authenticated constructor
  identities are respectively 13/13/13 and 12/13; not every resolved identity is
  claimed instantiated in every mode. Each round stamps an authorized
  byte-identical mtime trigger before ordinary OCF recompilation (`fresh:false`),
  then binds actual compiler events/metadata/version/fingerprint/source. Earlier
  gate passes stay historical, never relabeled corrected acceptance.
- Independent consumer units 5/6; requested-Layout full-OCF cases 25/32 plus five
  borrowed raw probes and two positive controls in each mode pass, with zero
  unadmitted requested allocations. Caller alias containers are prepaid; actual
  retained values remain readable after producer/control release and original
  owners release at last Drop. These are requested Layouts, not allocator usable
  bytes or RSS. All four leaf and eleven consumer fixture hashes, lengths,
  decompression facts and mutation intervals match provenance.
- Original-source legacy comparison passes in three ordinary modes: 199 inspect
  read/seek/checkpoint/Debug/error comparisons each; checked/all add 124 reader
  comparisons; all adds original compressed fixture/prefix coverage. Avro's
  existing 20 tests pass. No public legacy assertion is removed.
- Rebased 096873b6 passes workspace 1,467/24 ignored, strict Clippy, complete
  Worker selection tests/strict/graph, Host, wire, registration, format/diff,
  frontend 2,395 tests and selected frontend bundles. Independent checked-reader
  own-normal-target 26 tests and both strict modes pass. Its earlier shared-
  target passes are explicitly historical. Existing reader inventories remain
  unchanged and verified. Native build at identical Rust 977e8738 reruns
  frontend typecheck/build/import/no-recordings checks successfully.

Initial feature-light/strict errors, controlled seed-lock refusals/pruning and
gate refusals are preserved before their corrections. The excluded consumer's
controlled offline prune keeps all 98 external identities/checksums as a root
subset, adding/upgrading none. Root lock changes only its local OCF→flate2 edge;
registry identities are unchanged. Existing macOS compact-unwind and frontend
chunk advisories are disclosed, not suppressed.

Detailed local evidence: `/tmp/prisena-ocf-selected-validation-handoff/`,
`/tmp/prisena-ocf-source-identity-fix/`,
`/tmp/prisena-ocf-corrected-gate-freeze-977e8738/` and
`/tmp/prisena-ocf-complete-workspace-gates/`. Source-only audits and initial/final
review reports remain separate from executed gates. Rebase archive/stash
`/tmp/prisena-ocf-rebase-709/` preserves all source; conflicts only reconciled
navigation/ledgers, keeping accepted ADR bodies unchanged.

## Fresh affected native regression

Clean 977e8738, four-plugin Parquet/ORC/Avro/Delta selection with Query,
Parquet Generate and test controls; only Avro and Parquet Workers start.
`bun run app:build --debug --bundles app` uses ordinary shared target and existing
release-Worker/debug-Host policy; 211.3 s. Performance status line is off.
The exact pair is not replaced while the UI runs.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101445032 | 3f2c7e7463b43d3fa84927920a81add8845c8f3cad325ae827ff8907600633ab |
| Worker | 167036144 | 20a2f664b15215df6989599f34a89924ab0d3e28399f97d9cc48bcec4af86d68 |

Fresh disposable Avro opens 3 records, 2 Deflate Blocks, 26 schema types; Preview
0–2 retains all 15 fields, Unicode/null/Union/empty/decimal/nested values. Actual
aggregate is 3/6/−6, Run `job-handle-f391885fbe75a4353fa72eb294ea7375871c`,
with 4 plan phases and 223 observations on 7 operators. DELETE fails
`queryPlanningFailed (sql)`. A real 21-source cross join is observed Running,
then Canceled at the next observation after native Cancel; its 9.22 s is total
Run duration, not cancellation-drain time. Same-Session recovery returns 3/6.

Block #0 starts at 1153 with `04 b6 02 5d cc b1 0e c1`; stored payload at 1156
is 155 bytes. Native decompression is 184 bytes beginning `02 1e 72 6f 77 2d 31 20`,
independently compared with actual source/raw Deflate. Appending one zero byte
to this disposable file makes new Block #1 Bytes and Query Run5 fail
`sourceChanged (revision)`; retained Header codec/sync remain readable. Restore
exact original payload, then Open Latest changes revision a723e2b47e048aa2 to
fd95ab668b6e41e3; Run6 returns 3/6/−6 again. The canonical file is untouched.

Parquet Preview is 0–49 of 6,000; COUNT returns 6,000, actual Run
`job-handle-b9b3a45e0b402e302a83362b9a2bc37d5117`, with 4 real phases,
DataSourceExec and 255 Profile observations on 6 operators. After all 3 File
Tabs close, old Avro Run1 retains 3/6/−6/Profile and Parquet Run7 retains
6,000/Profile. Same Host70580/Avro70623/Parquet70908 source-FD counts stay
[0,2,1] while Runs remain; after all 7 terminal Runs close, all are zero on those
same live PIDs. Native Quit reports App quit(-10005); independent inventory is
then empty. No shell status is inferred. Both binaries and all three input
payload hashes are unchanged after restoration; accepted pair is preserved in
`/tmp/prisena-ocf-complete-accepted-binaries/`. Build/input/mutation/byte/process/
final records are `/tmp/prisena-ocf-complete-native-*.json`.

This verifies affected existing Avro/Parquet callers, not native adoption of
Complete, official Iceberg normalization/provider or table rows. There is no new
appearance behavior and no unrun theme/minimum-window claim. Native Session/P
timing, held data/DV closure, funded namespace/activity/final fences, complete
metadata/DV/official-normalizer admission, Delta Preview/SQL, Iceberg P5/P6 and
P7/P8 remain required. This PR does not complete the user's migration goal.
