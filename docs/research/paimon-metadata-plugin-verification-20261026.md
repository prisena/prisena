# Paimon metadata plugin verification — 2026-10-26

**Completed follow-up:** [scoped P3 native acceptance](paimon-metadata-native-acceptance-20261026.md)
now records the final eight-stage suite, exact `aa5f78ce` source/bundle binding
and new paired-process native checks. The observations below retain their
original implementation checkpoints; their former pending gates are historical,
not the current P3 status. Preview/Query and rows remain later required stages.

This record tracks P3 under the [Paimon plan](../PAIMON_PLUGIN_PLAN.md).
The implementation is based on P2 commit
`a44c13a02b4e4b4fe65253c51f8bf3316328a2db`, in the dedicated
`paimon-readonly` worktree. At that checkpoint, final source/executable bindings
and native acceptance were still pending; the completed follow-up above now
owns those results. This is an intermediate metadata delivery;
Preview, SQL, primary-key merge/delete/DV and final read-only acceptance remain
required stages.

The core implementation is commit `6d1def469202dbe3adbaee295073ba8512928f3d`,
published as Draft [#749](https://github.com/prisena/prisena/pull/749) against
P2 [#746](https://github.com/prisena/prisena/pull/746). A follow-up corrects
decoded-account provenance before accepting the final native artifacts.

## Implementation and independent review

The source-v10 declaration adds local directory Open and one retained
`paimon.page` Function, with an engine-free generated Rust request contract.
The [native guide](../../plugins/formats/paimon/native/README.md) owns the
capture/publication boundaries and numeric limits. The default product and
remote/source permissions are unchanged.

Independent reviews covered input/publication and Document/wire separately.
Their concrete findings led to these changes:

- Revision topology uses stable required relative paths rather than member
  indices that shifted when a Discovery-only LATEST hint appeared/disappeared.
- Required members are verified after covered Session preparation, immediately
  before sealing. A real submitted-Job observer mutates the selected Snapshot
  at that boundary; the Job must fail `sourceChanged` without a result.
- Cross-list repeated manifest aliases refuse even for zero-record bodies.
  Actual ADD/DELETE counts must agree with manifest-list declarations.
- Changelog metadata uses bounded record validation independently of snapshot
  ADD/DELETE reconciliation.
- The actual serde graph has `Value` size 72, rather than the initially assumed 64.
  A named Layout regression caught the mismatch. The corrected gate preserves
  the original conservative per-node quote and 64 MiB working prepayment.
- The neutral OCF schema-construction phase has a separate prior bound in
  addition to its retained cap. Its strings/keys/derived paths are narrowed to
  2 KiB while the header stays 32 KiB. The independently derived construction
  allowance is 28,869,084 bytes, below the original 32 MiB scratch compartment;
  namespace and generated-path exact/one-over boundaries are tested.
- Typed JSON/Avro facts and tables use `decoderNative`; raw original bytes
  alone use `sourceArtifact`. Window counts/navigation are decoder accounts;
  source/witness properties retain `observedRead`. Three regressions verify
  exact signed/wide values, original UTF-8/hex bytes, decoded fields and routes.

The separate [Zstd certificate](paimon-zstd-native-qualification-20261026.md)
records exact published source/inventory/modes, Cargo rlib/archive and C flags,
object-identical stack-usage builds, guarded execution and ASan. Its 64 KiB native
stack reservation includes an explicit 16 KiB trusted-platform leaf allowance.
It is not a whole-OS heap/stack proof or an accepting Worker/native certificate.

## Executed automated checks so far

These observations bind to the P3 working tree, not a completed native run:

- Frontend production build; 2,399 Bun tests, zero failures; generated plugin
  registration and 100 wire schemas; Host/schema engine-free graphs on both
  macOS targets; selected frontend module gates including `paimon-development`.
- Native plugin 23 unit tests and five actual in-process Host/Worker submitted
  Job tests, zero failures. The real official-writer append/MOR/DV metadata,
  empty-table recipe, stale hints, unrelated schemas, retained projections,
  selected symlink refusal and final Required-source mutation are covered.
- Both leaf modes pass: 54 tests without defaults and 71 with `metadata-zstd`,
  zero failures/ignored, including all 94 unchanged current/reference OCF members.
- Workspace 1,686 passing tests, zero failures, 24 explicitly ignored native/
  recording probes. The final strict workspace Clippy run passes after correcting
  the two input-module style issues. Upstream dependency warnings and the existing
  `proc-macro-error2` future-compatibility notice remain visible in the log.
- The complete `default-worker:check` gate passes on the core implementation,
  including the 30 Worker feature selections, SDK/native/generator tests,
  operation conformance, graph isolation and strict lints. The provenance
  follow-up passes all 26 native unit tests and strict native Clippy; final
  workspace/feature checks will bind the accepting source.
- All 718 external lockfile package records are equivalent as parsed TOML.
  Only two local Paimon crates and existing local Worker/schema dependency edges
  are added. Existing pins, external sources, manifests and licenses are intact.
- Browser Mock presentation checked the new Start entry in System/Light/Dark;
  this verifies no native source or backend integration.

Logs are retained under `/private/tmp/prisena-paimon-p3-*`. Build output and
probe scratch are disposable, ignored artifacts. About 2 GiB of this task's idle
incremental cache and 4.71 GiB of duplicate Rust object intermediates already
archived in retained rlibs were removed under the owner's disk-cleanup
authorization. The latter cleanup held the task's Cargo lock; accepting codec
artifacts and other active tasks' targets were preserved.

## Historical remaining P3 gates

The following was the checklist at this earlier checkpoint; the completed
follow-up above records its actual closing evidence. The earlier steps were to
finish strict/feature-mode checks for the provenance follow-up, build the
exact Paimon-development Worker and bind its actual compiler-artifact closure to
the qualified Zstd rlib/archive. Run the explicit ignored confined-process probe
and Parquet regressions, then a fresh paired native WKWebView/picker workflow,
retained navigation, three themes/minimum window, source mutation/refusal and
Session/FD/Quit cleanup. Record exact tested commits and executable hashes.
No native acceptance is inferred from the unit tests, source certificate or
Browser Mock observations above.
