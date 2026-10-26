# Hudi COW declaration selection verification

Observed 2026-10-26 on `codex/hudi-h2f-cow-selection`, base
`384515e635da6ba09cb0e1114142a5232b1abc4c`. This qualifies pure leaf content;
no engine, application/native, Preview or Query acceptance is claimed. The
[owning guide](../../crates/prisena-hudi/COW_SELECTION.md) specifies the APIs,
profile, all quote families and separate native gates.

| Reviewed input | SHA256 |
| --- | --- |
| Integrated selector | `c400ed4f5261cd8923437d1f5e7bfba6ca6346a318a7a9170f98e9b1107c9f51` |
| Current complete source record | `49fb9876c6390861547edac03053a4405251f66d68bbcd9e4b00ca6ef2c4b999` |
| Seven-fixture binding | `50ffc6f8e01b60c11ca36271f72d4976236969239a5078d6fa9ebaa9c9b579a4` |
| Reviewed isolated owned selector | `bb923a3fd55c51fdef77e802f9722f2ef2c67c05815d6e37e855bc50996ff61c` |
| Original recorded56 source record, preserved | `ca7dec1a948607eb2e842474dfbbc312e64706bd7f8fde1f087c6b548081e3de` |

`quote(Input, Limits)` is allocation-free prior shape/Layout admission;
`select(Input, Limits, checkpoint)` recomputes it before construction and
returns an immutable `OwnedSelection`. Reduction groups canonical/legacy
requested, inflight and completed states by action and textual identifier.
Only completed writes choose latest. Replacements remove groups before writes,
including empty overwrite and later ID reuse. Predecessors require actual
current origins. Missing current bases refuse without older fallback, while
unresolved pending bases before or after latest remain excluded.

The narrow profile is declared v6/layout1/COW, Parquet, `UPSERT` commits and
`INSERT_OVERWRITE_TABLE` replacecommits; compacted/MOR/log/control/archive
semantics remain unsupported. The supplied metadata-relative `.hoodie/archived`
namespace must be completely observed and empty. Dropped partition fields
accepts absent/exact decoded `false` only. Supplied namespaces, `truncated`
flags, paths/kinds/extents, ordinals and ranges are ordinary values, never
actual source observations, original payment, validation or read authority.

Limits only narrow:128 active entries,4096 physical members,256 KiB aggregate
supplied active metadata,4 MiB aggregate names/paths,1024 groups,4096 writes
and replacements,64 Mi work steps and16 MiB requested-heap ceiling. Existing
properties/timeline/commit/JSON limits also apply. Quote uses checked actual
Layouts for properties/name/timeline, transitions, clean ordinals, current/
catalog state, selected/physical arrays, each possible commit invocation and
borrowed-plus-owned conversion overlap. Peak, cumulative requests, retained
heap upper bound and inline shell are separate. Each decoder receives remaining
aggregate allowances; original callback/error classes survive. Every owned
Vec reserves fallibly once with guarded pushes. No new heap String, source
copy, self-borrow, old Job/runtime or readable/payment token enters the arena.
Actual surviving capacities are audited; caller/E/SDK/native diagnostics,
allocator internals, stack and RSS remain separate.

Seven exact original `apache/hudi-rs` ZIPs at
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba` provide original properties,
complete table-root inventories and expected selected paths. Only seven
properties copies are added under original ASF LICENSE/NOTICE; the existing
twelve completed metadata copies are reused. Pending names/kinds/extents are
retained without copying pending payloads. Fixtures are `cfg(test)` only;
there are no normal fixture constructors, copied Parquet datasets, restored
application V1 fixtures or row-result oracles.

Fresh focused checks on Rust 1.98.1 pass:

- Hudi 84 tests: original56 plus20 semantic and8 requested-Layout/ownership;
  JSON 21, zero failures/ignored. Independent review reproduced both suites
  with its own small isolated target, locked/offline/jobs1.
- Strict all-target Hudi/JSON Clippy, selected rustfmt and diff check.
- Both current fixture gates: exact seven ZIP identities and compiled inputs,
  complete table-root names/kinds/sizes/modes/content hashes, seven properties
  and reused12 completed payloads. Original timeline48 names/three ZIPs and
  the JSON original API10070 results/counters/offsets/checkpoints also pass.
- Actual success retention, every reached reservation failure and cancel
  prefix, first reservation refusal, zero-allocation quote/invalid shapes,
  exact/one-less heap/work, remaining aggregate decoder limits and original
  structured malformed-source failures use the one unchanged test allocator.
  No observed constructor reallocates; capacities equal the live owned arena
  or drain to zero after its actual Drop.
- The normal graph is exactly local Hudi to local JSON. Root manifest/lock/
  toolchain, existing JSON tree, original Hudi parser/timeline/commit sources,
  baseline tests and requested-Layout allocator remain byte-identical.

The production selector equals the reviewed owned staging source after only
crate-relative imports/two property references, module documentation, removal
of the normal fixture module and rustfmt. The20 semantic tests differ only
by imports. The8 Layout tests adapt to the existing allocator and separately
observe returned live bytes and within-observer Drop. Independent Standards
and Spec review reported zero actionable findings and rechecked exact source,
all fixture gates and ordinary-locator/authority limits. Isolated staging and
first-RED proofs remain preserved; no second production JSON parser is added.

The [current source record](../../crates/prisena-hudi/checks/cow_selection/SOURCE_PROVENANCE.json)
hashes all66 actual Hudi/JSON crate and root manifest/lock/toolchain inputs,
including all runtime modules, original/new tests, allocator, fixture and
verifier sources. Both default current entrypoints fail if the actual decoder
limit changes1024 to1023; independent review repeated the mutation in an
external copied tree. Neither falls back to Git. Explicit commit verifier
`--source-mode historical` checks only accepted `384af331` and prints
`NO CURRENT-RUNTIME QUALIFICATION`. Recorded56 remains separate from fresh84.

Reproduce from the repository root with an isolated `CARGO_TARGET_DIR`,
`CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_INCREMENTAL=0`:

```sh
cargo test -p prisena-hudi -p prisena-json --locked --offline -j 1
cargo clippy -p prisena-hudi -p prisena-json --all-targets --locked --offline -j 1 -- -D warnings
cargo fmt -p prisena-hudi -p prisena-json -- --check
python3 -B crates/prisena-hudi/checks/commit/verify_fixtures.py --upstream-root <inventoried-hudi-rs>
python3 -B crates/prisena-hudi/checks/cow_selection/verify_fixtures.py --upstream-root <inventoried-hudi-rs>
```

Exact author argv/environment/log hashes and the integration freeze are
preserved in `/private/tmp/prisena-hudi-cow-integration-evidence`; the independent
report/check/equivalence/mutation records are in
`/private/tmp/prisena-hudi-cow-independent-review`. The author initially omitted
the JSON oracle's mandatory `--rustc` argument (exit2); that invocation remains
labelled separately and the corrected10070-case invocation passes. No source
failure was suppressed. No shared engine/native target was used.

Actual complete native directory/archive/data membership, original Required
held descriptors/fences, metadata Revision, original Open C and retained
Session payment remain required. Inner schema/Avro/Arrow compatibility, checked
physical Parquet, original Query P/W, producer drain, value aliases/account-zero
and COW/MOR native rows remain separate. This leaf does not complete H2–H6 or
the read-only Hudi goal.
