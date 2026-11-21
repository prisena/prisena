# Hudi read-only plugin

> **Finite c0/f7 Hudi acceptance complete (2026-10-28):** actual
> source `c0e91da2` automated and matched-native checks completed. Documentation
> source `43dbe72a` adds only the independently bound6a8 HDFS docs/excluded-spike
> bridge; all174 selected inputs and Cargo/lock stay exactc0. See the
> [current source record](research/hudi-mainf7-integration-verification-20261028.md); earlier85542/752c/83 acceptance remains prior
> main66f evidence with its original source/artifact labels.

Approved scope on 2026-10-26: the owner requested Hudi through the current
plugin path, with opening, inspection and read-only Query, delivered through
incremental PRs. [ADR-0213](decisions/0213-reintroduce-local-read-only-hudi-plugin.md)
owns this scope. [PLUGINS.md](PLUGINS.md) owns the implementation contract.
This plan distinguishes planned work, implemented source, automated results
and native acceptance. A metadata-only plugin does not complete the request.

The development Worker reports classified local failures with static
Developer Detail. Raw Properties evidence stays inline in the Open Document.
[Hudi failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-hudi-failure-evidence)

## Hudi legacy cause reductions

Preview borrows a fixed classification from recognized engine wrappers,
then drops the owning error before consulting the existing source guard.
The original source failure keeps priority, and an opaque engine error
uses its fixed Preview stage. Local Preview and held footer identity checks
classify the actual context refusal. Blocking verification records its
fixed task failure. Document encoding keeps its original writer and size
failures first, followed by the fixed JSON fallback. The ledger records
the original capture, source, planning, staging, encoding and alias
refusals at their actual boundaries.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Hudi | 205 → 0 | 0 → 23 | 0 → 0 | 0 → 176 |
| Repository | 531 → 326 | 270 → 293 | 6 → 6 | 218 → 394 |

At source `7804b6572`, all four scoped Worker selections passed 1,063
tests and strict Clippy. The additional Preview classification test ran
with the runtime Developer Detail feature enabled.

At source `f033f45cc`, the Hudi development Worker on macOS 27.0.1 arm64
passed the three A3c confined tests and the official COW Rows/Preview
recovery test. Its SHA-256 was
`c27787d9536dcf3b5be156a259325dc3ae8121f6717fd9ff721c3c2e4c9f775b`.
The current Host test build enables `test-support`. The three A3c probes
preserved the Open, footer, Preview and Query codes and subjects,
reconstructed the original Properties bytes, and checked Job, Epoch,
account and descriptor retirement.

Three additional opt-in archive tests failed at the same assertions on
the candidate and a paired build from its base `8d0a99f3b`. The COW
member test expected a row without the held-footer link. The MOR test
expected empty Query hints. The COW archive recipe test expected the
Base files cell to omit navigation for an empty selection.

The H1 locked cohort based on `cc5365b59a4fc84051718fbb40abe2dd444ce0ba`
passed five official-source harness tests, format and strict Clippy with
the [recorded cohort patch](../spikes/hudi-readonly-cohort/PROBE_RESULTS.json).
The official fixture checks matched eleven log members from eight ZIPs,
the original MOR Parquet ZIP and its member declarations, and seventeen
commit JSON members from ten original ZIPs. The COW source record verified
all 151 inputs in a copy of its exact `32db7413` tree. Current main already
differs from that record in the root manifest and lock and four Hudi inputs.
The O5 diff leaves those six files and the source record byte-identical
to its base. The current locked Hudi leaf gate passed 283 tests and strict
Clippy. The earlier c0/f7 native record keeps its original qualification.

## Outcome and scope

Deliver a local read-only `hudi` development plugin with bounded Inspection
Documents, Preview and SQL through the existing Worker and Query/Run runtime.
Keep Parquet as the default and only product format. Generate, writes, table
maintenance, remote stores, catalogs and default-product inclusion are deferred.
Application runtime remains Rust; no Java/JVM helper is introduced.

The target includes Copy-on-Write (COW) and Merge-on-Read (MOR) snapshot reads.
Implement and qualify COW first, then MOR log merging and deletes. A MOR
base-file-only scan must never be presented as a snapshot; a future explicit
read-optimized mode would need its own truthful mode label and tests. Supported
table versions, timeline layouts, codecs, schemas and merge strategies are
fixed by the H1 evidence matrix and advertised only after their acceptance.
Unsupported semantic profiles fail closed for rows with actionable reasons;
their safely captured metadata can remain inspectable. Finite limits are part
of the declared support, not evidence of unrestricted Hudi compatibility.

## Stages and PRs

Stages are coherent review units, not a requirement to serialize independent
research, fixtures and implementation. Split a stage for a distinct dependency
or authority decision, not for each individual budget observation. Dependent
draft PRs state their base and remain unaccepted until their prerequisites and
combined checks pass. On 2026-10-26 the owner additionally authorized merging
each completed and verified stage PR; merge in dependency order after review.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| H0 | Scope ADR, this plan, current-document routing, persistent goal | Facts, relative links, unchanged historical ADR bodies, diff check and independent review | Merged [#741](https://github.com/prisena/prisena/pull/741), reviewed |
| H1 | Official-source research, archived capability reconciliation, exact engine-cohort probes and independent oracle fixtures | Locked probes against DF 55.1.0 / Arrow-Parquet 59.3.0; source/feature inventory; explicit supported/refused matrix and failed gates | H1 cohort merged in #744; five fixture/control tests verified; application adoption separate |
| H2 | Bounded source-neutral Hudi leaf and local metadata plugin, declaration, generated registration, development selection | Properties/timeline/parser limits, actual frozen instant and file-slice recipe, path/revision/cancel tests, Host conformance, generated/selection gates and confined native Open | H2a properties leaf merged in #742; H2b properties-only Open merged in [#747](https://github.com/prisena/prisena/pull/747), with scoped native acceptance at `c64fb874`; H2c timeline names merged in #750; H2d bounded commit declarations merged in #762; H2e active namespace/raw capture has scoped exact-source full automated/confined/native qualification at `4fc02769` ([record](research/hudi-active-metadata-native-verification-20261027.md)); H2f bounded COW declaration selection and owned quote/arena qualified in the [leaf record](research/hudi-cow-selection-verification-20261026.md). H2g native held-member recipe source has focused/independent review in [#781](https://github.com/prisena/prisena/pull/781), now superseded by the combined COW candidate [#797](https://github.com/prisena/prisena/pull/797), bound by the [component record](research/hudi-frozen-cow-recipe-verification-20261026.md). Frozen source `ffd7350` passes full workspace 1,870/0 (28 ignored), strict workspace/all-targets and format; those Worker/native/row gates were pending at that historical checkpoint; the later752c/83 main66f checkpoint was qualified; H3–H6 below track currentc0 qualification |
| H3 | Correct COW snapshot source, Preview and shared read-only Query | Checked physical handoff, original P/W, exact rows/refusals and native lifecycle | Sourcec0 automated/Some/COW and matched-native checks and final scoped review complete. Prior main66f acceptance remains separately source-labelled |
| H4 | MOR snapshot reads with admitted log blocks, record merging and deletes | Independent full-row oracles, no fallback and original source/alias lifetimes | Sourcec0 MOR update/delete/full-row/cancel/change/retention checks and final scoped review complete; broader profiles remain refused/deferred |
| H5 | Finite inspection and historical reconciliation | Bounded catalogs/schema/Raw, real recordings and truthful unavailable scope | Sourcec0 metadata/schema/Properties/Rows checks and native minimum/theme/scroll observations accepted after scoped review. Prior375-record audit and Raw/Bytes native navigation retain their original source labels |
| H6 | Integrated acceptance and final documentation | Current automated/selection/confined/native/release/appearance checks | Actualc0 all21 automated stages and matched-native closure complete;43d only adds exact HDFS documentation/spike bridge. Final scoped code/evidence/document review complete |

H2 may begin with an explicitly labelled properties-only intermediate slice;
it cannot claim a completed timeline, schema, active file inventory or rows.
H3 and H4 must produce ordinary generated-factory behavior, not a permanent
test-only provider. The goal remains active until H6 accepts the implemented
read-only scope and the remaining limitations are explicit.

The shared retained-value prerequisite has recorded existing-None application/
native acceptance at `7393e45b`
([record](research/query-retained-value-native-verification-20261027.md)); main
#738 incorporates its runtime fixes; #836 preserves the historical records and
#772 is closed as superseded. That source-labelled prerequisite does not
complete H3 physical/last-buffer W, native Some/provider funding or COW/MOR rows.

## H1 evidence matrix

Use official Hudi specifications and exact `apache/hudi-rs` source, retaining
citations in [the research record](research/hudi-read-only-plugin-research-20261026.md).
The old [DF54 spike](../spikes/hudi-df54-route/README.md) and
`archive/v1-formats-20260926` are historical algorithm/regression references;
their adapters, dependency patches, UI and native acceptance are not restored.

Record these independently before row admission:

- Table versions and timeline layouts; active versus archived history;
  requested/inflight/completed instants; completion/request ordering and
  timestamp ties; missing history and unsupported metadata serialization.
- Commits, delta commits, replace commits/clustering, compaction, rollback,
  restore and clean; empty tables, partition discovery and metadata-table use.
- COW/MOR file-group and file-slice selection; base/log ordering, log blocks,
  deletes, record keys, precombine/merge strategies and schema evolution.
- Parquet physical profiles, partition values, Hudi metadata columns,
  schema/type mappings, codecs and independent row-result oracles.
- Exact provider/core/source identities, licenses, features, build prerequisites
  and engine graph. A compatible version number or a successful upstream test
  does not establish containment, bounded parsing or application adoption.

Do not change the application engine pin or root lock to make an upstream
provider compile. Test candidate routes outside the workspace first. Any
adopted external source/pin/patch or new shared feature cohort needs a separate
dependency decision, complete source inventory and reproducible checks.

## Implementation seams and invariants

`crates/prisena-hudi` owns pure bounded properties, timeline and file-slice
semantics. `plugins/formats/hudi/native` adapts Host-delivered local table
authority through `prisena-plugin-sdk`, never through a raw path reopened by a
provider. `plugin.json`, one Worker feature/dependency, generated registration
and `build-configs/hudi-development.json` select the plugin. Prefer existing
generic Document blocks; no private Query executor, Workbench format branch,
per-plugin binary or hand-written WebView DTO mirror is introduced.

The generated Hudi test entry owns the format's Host-path fixtures and SDK
adapter callback observations. The shared Worker tests retain the private
compiled-factory, process-supervision and original-archive spawned checks.
[Host test ownership and mapping](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b3f-hudi)

Use SDK descriptor-relative, no-follow table capture and covered Session
publication. Capture required metadata once, freeze an actual completed instant
and complete selected member recipe, and hash the source witnesses/bytes and
recipe into the Revision. Discovery is not row authority. Later commits do not
silently advance an open Session; Open Latest makes a new Session. Required
source changes fail later reads. Retained projections read only paid captured
evidence, even after source removal. Display paths grant no I/O authority.
External/absolute/traversal/aliased member references refuse before member I/O.

Properties parsing follows the selected actual Java-properties encoding and
escape/continuation rules, preserving original bytes and decoded declarations.
Duplicate/default/checksum policy must be explicit; splitting UTF-8 lines on
`=` is insufficient. All source/member counts, source/decoded/string/value
bytes, nesting, work, descriptors, retained and transient accounts are bounded
before construction. Metadata declarations are labelled as declarations;
absent history, row counts and physical evidence remain absent.

Preview/Query bind to the central actual Task/runtime/account. Admit source-owned
metadata/provider/schema/error/closure planning P before constructors, and
reader/merge/value/error working W for each actual execution. Preserve payment
through the final alias and actual cleanup. Central SQL parsing, ordinary
Analyzer/optimizer and opaque runtime bookkeeping keep their engine ownership;
do not repeat the historical whole-logical-plan allocation experiment as extra
Hudi gates. Use the SDK stop/join/Required fence and read-only SQL guard; source
quiescence, producer drain, value last-Drop and Job account-zero are separate
facts. Preserve the exact executed physical-plan Arc for Run evidence.

Reuse the checked Parquet helper within its admitted physical subset. If Hudi
uses shared OCF Complete or an official materializer, qualify its exact source,
artifact/backend/Layout and every owning Arrow alias/error; the word Complete
is not a substitute for Hudi snapshot semantics. Existing Delta/Iceberg fixture
hooks and test-support profiles grant Hudi no production row authority.

## Verification and delivery

Use a separate worktree from the concurrent Delta/Iceberg work. Preserve both
root lockfiles, unrelated changes and the tracked canonical Parquet fixture.
Check disk before heavy builds; remove only identified disposable build output
when needed, preserving active builds and evidence. The owner explicitly permits
cleaning `target` for space.

Each PR records its tested source, exact commands, results, independent review,
dependency/base and material limits. Documentation checks include local links
and `git diff --check`. Leaf parser changes need Rust format, meaningful unit
tests and strict Clippy. Dependency changes need locked builds/tests and joint
manifest/lock review. Application/plugin changes need the repository's full
affected Rust/frontend/wire/registration/import/selection/Host/Worker gates.

Bridge/backend and user-visible changes need fresh native acceptance from
[LOCAL_ACCEPTANCE.md](LOCAL_ACCEPTANCE.md), including the real confined Worker.
Browser Mock proves presentation only. Check all appearance modes and the
400×270 window. Test denied writes, malformed/budget/unsupported failures,
source-change/new-Open recovery, cancellation, retained evidence, actual
File/Run/FD/Session release and unchanged Parquet behavior. No CI run, fixture
probe or old acceptance is relabelled as new native evidence.

## Execution ledger

- 2026-10-26: H0 starts from `main` at `21ed0d91` in a managed Hudi worktree.
  The owner's existing Delta/Iceberg checkout is kept separate. Approximately
  108 GiB was available; no cache deletion was necessary. Official-source
  research and independent plugin/source design reviews run in parallel.
  This checkpoint introduces no application capability or dependency.
- H0: all local Markdown links in the eight changed/new documents resolve;
  `git diff --check` passes. Independent review found no actionable correction
  and spot-checked the research's exact official metadata/loader/manifests.
  No earlier ADR body changed. The persistent goal covers H0–H6; no Rust,
  application or native result is claimed for this documentation slice.
- H0 published as [#741](https://github.com/prisena/prisena/pull/741), source
  `7c265d80`, exact tree `4a1573ef`. Git transport failed on this host; the
  authenticated Git-data API published the identical local commit/tree.
- H2a adds the dependency-free `prisena-hudi` workspace leaf. It parses bounded
  Java InputStream properties evidence, preserving ordered duplicates, original
  source spans and caller interruption. Unpaired UTF-16 surrogate code units
  are an explicit refusal. This source is not a Hudi table validator or plugin;
  it reads no filesystem, chooses no instant and enables no Preview/Query.
  The root lock changes only by this new local package; no external identity
  or feature changes. Focused qualification is recorded with the code PR.
  The [properties qualification](research/hudi-properties-verification-20261026.md)
  records 21 integrated units, strict Clippy, format/lock checks and the tracked
  14,394-case Java oracle. No native or application integration is claimed.

- The owner authorized merging completed stage PRs on 2026-10-26. H0 merged
  as `34877bb5`; dependent PRs are retargeted to main and retain both their
  original verified source and any separately checked merge resolution.
- H1's [isolated probe](../spikes/hudi-readonly-cohort/README.md) selects the
  exact official `cc5365b5` archive for investigation, with a complete
  686-entry source/mode inventory, exact 12-path patch and independent lock.
  It retains DF55.1.0/Arrow-Parquet59.3.0 without selecting Lance, Arrow58,
  RocksDB or prost-build. Locked metadata, source check, harness format and
  strict Clippy pass; five fresh official-fixture/control tests pass, including
  COW updates/replacement and MOR snapshot rows different from read-optimized.
  Independent review reproduced source/patch/metadata and checked the oracle
  rows and final command/log bindings. Its fixture-cache provenance finding was
  fixed before final qualification. Earlier cache-based results remain labelled
  historical. The macOS linker warning and all adoption/authority/native limits
  remain explicit; this does not adopt an application provider or enable rows.
- H1 compatibility probe merged in [#744](https://github.com/prisena/prisena/pull/744)
  as `05a80f7c`, preserving its independently reviewed and executed probe inputs.
- H1b packages the independently reviewed caller-source/reader-hook preparation
  as a [separate reproducible probe](../spikes/hudi-readonly-cohort/caller-source/README.md).
  Fresh exact-H1 extraction plus the immutable supplemental patch reproduces
  all 539 files and 686 path/mode entries; manifests/licenses and the resolved
  H1 graph remain unchanged. Eight routing regressions, the five original
  compatibility controls and strict harness Clippy pass. Actual Task identity
  is tested only on COW; generalized factory temporal semantics, original P/W,
  frozen membership, checked decoding and application/native adoption remain
  unqualified. Root engine pins, manifest and lock are unchanged.
- H1b routing probe merged in [#751](https://github.com/prisena/prisena/pull/751)
  as `ba3f67ab`; it grants no application provider or row authority.
- H2b prepares an Open-only plugin over one literal properties member. The
  existing declaration requires a metadata Function for `metadataPreview`, so
  this inline slice declares only Open/recognize and carries all properties,
  original hex and Bytes pages in the Open Document. It uses no deferred
  request, new Tauri permission, Hudi provider or property-directed source path.
  Worker registration is generated and the development selection keeps ordinary
  Parquet Query/Generate. The canonical Parquet fixture is unchanged.
- The actual native source passes 14 units and strict all-target Clippy,
  including requested-Layout error/Document observers and bounded provenance
  regressions. Independent review's derived-fact provenance finding was fixed.
  The final frontend build and 2,403 Bun tests pass. Host/conformance8, strict
  Worker Clippy, actual Worker recording1, wire98/schema2, engine-free Host and
  Hudi-only/development/default bundle gates pass. Only Hudi recordings are
  added; 223 original recordings remain hash-identical. Browser presentation
  checks cover System/Light/Dark, Properties/raw/Bytes, final-byte navigation
  and a scrollable400×270 CSS viewport. See the
  [Open source record](research/hudi-properties-open-verification-20261026.md).
  The full workspace/Worker matrix and confined/native acceptance remain
  pending. These checks do not complete H2 or Hudi snapshot/Query acceptance.
- The later source `c64fb874` adds one actual post-Seatbelt spawned Hudi gate;
  it passes exact inline Open, five refusal classes, same-process recovery and
  final process reaping. Full workspace 1,626/0 (24 ignored), strict workspace
  Clippy/format and all 30 Worker test/strict selections pass at the same clean
  source. The first OS-sandbox setup failures and unchanged-source successful
  reruns remain distinct. No product code was changed to hide denied setup.
- The exact paired debug app/Worker at `c64fb874` completes scoped native
  properties Open, directory-picker cancel, original Bytes, source mutation/
  missing/refusal/recovery/new Revision, System/Light/Dark and native 400×270
  scrolling. Both Hudi File Tabs release all source FDs on the same live
  Worker. Parquet Preview/COUNT/Run and new nation Generate/query 25/300 pass;
  all source REG FDs drain before normal Quit, then the original Host and both
  Workers disappear. The [native record](research/hudi-properties-native-verification-20261026.md)
  binds exact artifacts and limits. H2's timeline/snapshot and H3/H4 row gates
  remain unfinished; the persistent full read-only goal stays active.
- H2b properties-only Open merged in [#747](https://github.com/prisena/prisena/pull/747)
  as `b4a40340`; its original `c64fb874` native acceptance remains source-bound.
- H2c [#750](https://github.com/prisena/prisena/pull/750), source `7e0a02bb`,
  adds pure bounded timeline-name declarations, preserving
  every source occurrence, raw textual times, unknown evidence and explicit
  unavailable legacy completion. Its complete name/work prevalidation precedes
  the sole Vec reservation; requested-Layout regressions cover the independent
  review finding and correction. All 38 integrated leaf tests, strict Clippy,
  format and all 48 names in three exact official archives pass. The
  [verification record](research/hudi-timeline-names-verification-20261026.md)
  binds source/logs and the [leaf guide](../crates/prisena-hudi/TIMELINE.md)
  owns the profile. No native directory capture, payload, snapshot selection or
  row authority is added; H2's semantic/capture work remains incomplete.

- H2d adds pure bounded v6 commit/replacecommit JSON declarations in
  [#762](https://github.com/prisena/prisena/pull/762), source `47281367`,
  squash merge `384af331` with an identical qualified tree.
  The fixed staged decoder and neutral shared JSON extensions preserve baseline
  APIs and tests; Hudi 56, JSON 21 and unchanged Paimon 51 units, strict focused
  checks, source/fixture bindings and independent review pass. Full locked workspace checks pass: 1,715 tests (including one doc test),
  zero failures and 24 ignored, strict workspace/all-targets Clippy and format.
  No source, snapshot or row authority is granted.
- The next active-metadata source uses only literal `.hoodie` / `.hoodie/timeline`
  with fixed declared profiles. It retains complete bounded namespace evidence
  and selected raw payloads, without payload interpretation or state reduction.
  Initial focused native 25 units pass, including Document shape/window/hex
  evidence and requested-Layout/cancellation prefixes. Actual factory Host
  checks cover nonempty v6/v8/v9 sources and unsafe/limit/recovery cases.
  Clean source `4fc02769` passes full workspace 1,862/0 (28 ignored), strict
  workspace/all-targets, Bun 2,406/0, frontend/generated/wire/Host gates and all
  34 Worker selection tests/strict checks. An actual confined matched Worker
  passes 1/0. The packaged native pair passes v6/v8/v9/raw/Bytes, empty and
  8,193-byte windows, System/Light/Dark at native 400×270, source-change
  refusals and same-Worker recovery/release, Parquet Preview/COUNT/Plan/Profile/
  read-only/cancel/recovery/Generate regression and normal Quit/reap with scratch
  cleanup. The [new record](research/hudi-active-metadata-native-verification-20261027.md)
  binds source/artifacts and all scope limits; older properties-only evidence and
  unqualified shared-target attempts are not reused. Later docs-only changes
  preserve every compiled input. This completes only H2e, not H2/H3–H6.

- H2f adds the source-neutral `cow_selection` module: completed state grouping,
  narrow v6 COW UPSERT/overwrite reduction and immutable owned source locators.
  Allocation-free prior quotes cover actual constructor/decoder families,
  cumulative requests and borrowed-to-owned overlap. The exact seven original
  ZIP selections, Hudi 84/JSON 21 units, strict focused checks and independent
  Standards/Spec review pass. The current gate hashes all 66 Hudi/JSON/build
  inputs; both default fixture gates refuse a current decoder mutation, while
  the preserved recorded56 source has an explicit historical-only mode. The
  [verification record](research/hudi-cow-selection-verification-20261026.md)
  binds exact source/fixture hashes, limits and tests. Original source/Required
  closure, actual native capture/payment, schema/physical admission and COW/MOR
  Preview/Query rows are not supplied by ordinary leaf inputs or locators.

- H2g production source now composes the reviewed selector with one actual SDK
  table capture: bounded complete Discovery tree, Required empty metadata-relative
  archive, selected Required held descriptors/full witness comparisons, original
  builder/leaf quotes and covered Session/Revision publication. Unsupported
  semantic profiles retain labelled raw metadata; actual failed/unsafe source
  attempts refuse. v8/v9 raw behavior stays unchanged. The
  [native guide](../plugins/formats/hudi/native/README.md) owns the exact finite
  policy, ownership and focused source/factory gates. This is implementation
  with Native33/Host21 plus the real seven-ZIP held-recipe gate, strict focused
  checks and independent Standards/Spec review0. The published SDK/main merge
  preserves reviewed runtime bytes and reruns those focused gates; the
  [verification record](research/hudi-frozen-cow-recipe-verification-20261026.md)
  binds sources, original quotes/payment and remaining scope. Full current-source,
  confined/paired native acceptance, checked schema/physical, Preview/Query and
  MOR rows remain pending.

- 2026-10-27 H3 source preparation: the reused isolated Hudi worktree combines
  the reviewed COW recipe and canonical Query interface, then adopts the exact
  optional GZIP candidate. Existing default/GZIP-only helper profiles retain
  their earlier type/collection subsets. An explicit `hudi_v6_cow` option adds
  the inventoried scalar and collection profile, full-schema admission before
  projection, exact decimal precision checks and repeated-entry alignment.
  The [helper guide](../crates/prisena-parquet-admission/README.md) and
  [full-member fixture record](../crates/prisena-parquet-admission/checks/hudi_v6/README.md)
  own these finite contracts. All 23 original Parquet members in seven bound
  ZIPs (8,858,682 bytes) pass the bounded source verifier; this is physical
  fixture provenance, not a logical Hudi snapshot or native row result.
- Independent source reviews of GZIP, the v6 helper, schema payment, scalar
  buffer ownership and private read-allocation payment have no remaining
  actionable findings. The GZIP full-output/empty-block codec defect and local
  fixture-coverage false success were preserved and repaired; only the Python
  regression has executed. Actual Rust RED/GREEN, both helper feature modes,
  requested-Layout/native ownership checks and complete application acceptance
  remain required. Offline dependency resolution adds only native local edges;
  all 718 external locked version/source/checksum tuples remain identical.
- Native source/value wiring is now present as candidate source. Exact Open source root,
  source reference and Revision are now retained under original C with prior
  clone payment and actual-capacity audit. Private range facades keep Weak
  read-state allocation identity and original payment; actual reads borrow the
  covered Session/current Job through the SDK. No source-capable Session or
  runtime enters the value-only hold. Provider policy, actual source drain,
  final Required verification and original P/W/last-alias/native row gates are
  not yet qualified. The declaration now exposes Open, Data Preview and Query;
  capability presence does not establish acceptance. H3/H4/H6 and the persistent
  goal remain incomplete.

- Historical H3 schema-preparation checkpoint (2026-10-27): a [bounded latest-schema leaf](../crates/prisena-hudi/COW_SCHEMA.md)
  and a private native comparison of the actual latest captured commit token
  against all checked physical fields. Sixteen leaf and six comparison tests
  are uncompiled/unrun; independent static reviews cover their exact sources.
  Source integration replaces the unconditional schema refusal with this real
  admission, preserving original-P quotes. Missing schema, incompatible
  evolution, non-null defaults, unsupported fields and incompatible nullability
  refuse; no virtual Hudi metadata column or Arrow schema normalization is
  fabricated.
- Historical H3 binder checkpoint (2026-10-27): the private binder derives fixed P/W and cumulative read limits from the actual
  Session. One planning and two full scan windows share the same input counters;
  further scans can refuse without fresh credit. Its final Required verification
  uses a blocking task on the same actual Query runtime and retains original P
  through actual task cleanup. SDK receiver/activity stop now precedes native
  closed state to preserve cooperative cancellation. This is source-only work,
  not a successful Rust/Layout/Some-profile/native row gate.
- Historical H3 routing checkpoint (2026-10-27): source connects the actual generated Hudi factory to shared
  Query and the private Preview callback. A nonempty frozen-recipe page exposes
  `hudi.preview` with no inferred columns/total; Open itself reads no Parquet rows.
  Preview selects Some only for `hudi.preview.v1`: 512 MiB, one active local Job,
  one executor thread/partition and batch size 1,024, with spill disabled. Windows have
  limit 1–100 within the Job allowance and offset+limit at most 2,097,152; actual
  source/work/result caps may refuse earlier. It validates ordinary read_table
  Snapshot origin and uses the original Task/runtime. The same original pure
  ProviderPayment enters the real unwind slot before source work; schema/buffer
  payment and source/runtime/account retirement remain separate.
- Historical H3 declaration checkpoint (2026-10-27): the declaration contains `open`, `dataPreview` and `query`, and ordinary
  success-conformance test source has been added. All new H3 Rust tests, actual
  success/failure/cancel, both helper feature modes, GZIP RED/GREEN, original P/W
  and requested-Layout/alias/error/panic checks, Some-slot/backend/account-zero,
  current full automated/Worker matrix, real closed-Worker SQL/Preview and paired
  GUI/release/reap checks remain unrun. H2e's `4fc02769` metadata-only native
  acceptance and H2g's ffd workspace record retain their original scopes.
  COW H3, MOR H4 and integrated H6 are not complete.

- Historical COW publication checkpoint (2026-10-27): the candidate is [#797](https://github.com/prisena/prisena/pull/797),
  initially published at `401b38ee`, based on the separate Query lifetime
  prerequisite [#772](https://github.com/prisena/prisena/pull/772). It combines
  the unaccepted H2g native recipe and H3 row implementation, superseding and
  closing intermediate draft #781 without deleting its branch or relabelling
  its original component results. One current-source cohort will qualify COW
  capture, Preview and SQL together; all new H3 Rust and native gates remain
  pending. Frontend build/Bun 2,418/0 and source/format/generated checks pass.
- The [H4 primary-source research](research/hudi-mor-bounded-implementation-research-20261027.md)
  inventories actual log/control encodings, distinguishes Java log precombine
  from final merge and the exact Rust reference, and proposes finite framed-log,
  checked raw-datum, keyed-merge and native stages. It implements no MOR path
  and grants no source, payment or row authority.

- H4 pure foundation candidate: `log_framing` and
  `mor_parquet_declarations` compose against the existing main timeline API and
  the one test-only requested-Layout observer. They add no dependency, engine,
  source grant or native caller, and do not depend on the separate H3 schema
  candidate. The first module checks format-1 original-byte framing; the second
  checks a deliberately finite v6 declaration profile and returns only borrowed
  embedded-Parquet candidates. A Parquet envelope is not checked footer/pages,
  Avro/logical schema, records, key uniqueness or a merged snapshot. Original
  fixture bytes, licenses and bounded source checks accompany the code. The 34
  new cases and expected main Hudi 118 / JSON 21 unit totals are source inventory,
  not executed results. Actual integrated tests/strict and all MOR capture,
  source/payment, aliases, merge/deletes, Preview/Query and native gates remain
  pending; earlier component or COW evidence is not relabelled for this slice.

- The same H4 pure foundation draft now composes bounded MOR deltacommit JSON
  declarations and finite legacy key-index selection, with a shared finite name
  getter. Missing schema, a null metadata parent and an explicit null schema
  retain distinct evidence. The selector rejects duplicate log changes and all
  deletions before callbacks, and does not compare base/log ordering in the
  pinned overwrite-latest profile. At that source-preparation checkpoint, Hudi151/JSON21 tests and strict were
  UNCOMPILED/UNRUN; the later qualification is recorded below. No native Row/Some, P/W or snapshot authority is enabled.

- Pure H4 foundation source `2f6cc97b` now passes a genuinely cold, unseeded
  Hudi151/JSON21 run, both actual executable listings and strict all-target
  Clippy. The [qualification record](research/hudi-mor-foundation-verification-20261027.md)
  preserves the earlier counter-type compile failure and six-lint strict failure,
  exact source/origins and finite resource window. Main dependency alignment
  remains pending before merging #810. This qualifies no native MOR source,
  checked records, deletes, snapshot or Preview/Query; H4 remains incomplete.

- Historical MOR integration checkpoint (2026-10-27): the branch composes the frozen COW/Query bases
  with the qualified pure foundation, then imports borrowed inner schemas,
  metadata-range framing, typed Delete V3 declarations and a shared-core
  delete-aware selector. This combined implementation has only source/format
  checks; all new Rust, actual records, C/P/W, snapshot and native gates remain
  unrun. Existing qualified sources retain their original labels. COW #797 and
  Query prerequisite #772 keep separate frozen verification worktrees.

- Historical MOR routing checkpoint (2026-10-27): the branch connects ordinary candidate Open, actual original-P
  metadata/profile/latest/writer/full physical schema preparation and a complete
  original-W snapshot producer to the common Preview/SQL factory. Typed Delete V3
  and one input-wide legacy overwrite selection precede all output; selected
  addresses emit full original rows with same-P schema and same-W slice/alias/error
  holds. A separate Document Rows operation has no invented columns/count/Open
  Snapshot. Two real raw-compatibility Host functions are registered. Exact
  source maps and finite ceilings live in the native [planning](../plugins/formats/hudi/native/MOR_PLANNING.md),
  [producer](../plugins/formats/hudi/native/MOR_ROWS.md) and
  [source map](../plugins/formats/hudi/native/MOR_CANDIDATE.md) guides. All combined
  Rust/allocator/Some/closed/native execution remains UNCOMPILED/UNRUN; H3–H6 and
  full MOR compatibility remain incomplete. Older component passes keep their
  original source labels.

- Historical MOR source checkpoint (2026-10-27): `253ba673` plus intentional provenance-bound original Parquet
  fixture commit `3a338f92` now has source review closure for budget/unsupported
  error classes and original-row typed classifications. The frontend production
  build, 2,418 Bun tests and 14 generated registration checks pass at `3a338f92`.
  These are frontend/source results only. The real generated-factory spawned
  MOR row gate is now registered under the existing COW row harness, including
  two exact original ZIPs, independent full-row/DELETE oracles and source/FD/
  recovery/shutdown assertions. Its initial unordered-query completeness blind
  spot was fixed before qualification. All new Rust/allocator/Some/closed/native
  gates remain UNCOMPILED/UNRUN; no H3–H6 acceptance is inferred.

- Historical H5 source-preparation checkpoint (2026-10-27): the source first added five paged COW declaration/evidence catalogs
  and one latest declared logical-schema TreeTable. Observed filesystem facts,
  selected recipe declarations and schema declarations retain distinct labels
  and original Raw links. MOR emits an explicit absence for COW-only catalogs;
  its Rows operation is unchanged. One original-C count-before-encode seam
  bounds the entire validated result by the frozen Job allowance and 2 MiB;
  the existing 256-page/1,024-outline limits remain. This source has independent
  composition review and direct format/diff checks at that checkpoint only.
  Its33 new tests and Worker/native gates were then uncompiled/unrun. Later213
  compiled/recorded/native results and94 repair qualification are recorded in
  the current state table and source record; this is not today's gate status.

- Historical main-synchronization checkpoint (2026-10-27) preserved the complete Query/SDK runtime already
  incorporated by #738; #836 preserves the original7393 verification history,
  and #772 is closed as superseded. The combined Hudi source also adds two
  bounded MOR observed-member/Required-held association catalogs; their links
  name original associated BASE declarations, never log content or a merged
  Snapshot. Their13 new tests/native presentation were unrun at that checkpoint;
  they are not reported as unrun in the current213/94 state.
  The earlier reconciled helper default29/physical187 and its preserved
  Map-fixture failure keep their original source labels. The later coherent
  components03 run passes868/0: Hudi275+JSON21+helper195+native-plugin211+SDK166.
  All five libraries pass all-target strict03; helper default29 and strict also
  pass separately. These component results do not qualify Some/backend, closed
  Worker or matched App/native row behavior. Current Preview source
  now uses the actual receiver/fixed writer/mint and two once-only W scopes on
  the same original P/task/account: exact staging for at most100 rows/nonempty
  batches, then a pure borrowed typed-graph invoice before encoder construction.
  Physical source W and original schema P remain separately owned. The SDK's
  nine new invoice cases, full166/0 and strict pass after the source-bound
  FlatBuffer correction; they do not qualify the actual native/Some path.
- Current schema comparison treats false `hoodie.populate.meta.fields` as a
  value-population flag: either an actually stored exact-five prefix or data-only
  physical fields may match; all user names/order/types/nullability remain strict.
  The explicit Hudi helper additionally handles canonical List<flat Struct>
  and exact INT64 DECIMAL(10,5); default/GZIP-only subsets remain unchanged.
  The new helper195/native-plugin211 component tests pass, and final independent
  Decimal source review has zero actionable findings. Earlier physical187 is
  not relabelled as testing these extensions. The first Some-observation gate
  failed an identity assertion; that RED is preserved. The corrected actual
  Some02 gate passes its four COW callbacks (success, typed empty, checked-data
  failure and recovery), requiring original account-zero and dead Task/pool
  Weak observations immediately at each terminal. It remains an in-process
  callback gate. Closed Worker and matched App/native acceptance were pending
  at that checkpoint; source213 and94 actual observations are recorded below.
  Earlier source-preparation bullets retain their checkpoint scope.

## H5 historical feature reconciliation

This classifies every row of the existing [H1 archived V1 matrix](../spikes/hudi-readonly-cohort/README.md#archived-v1-reconciliation), whose [ten source inputs](../spikes/hudi-readonly-cohort/ARCHIVED_FEATURE_INPUTS.json) bind archive commit `ba586c9175ae472aae8860a2ce224dc9df6dca9b`. No archived adapter, UI, fixture, action tree, source wrapper or acceptance is restored. The current route is the generic development plugin under [ADR-0213](decisions/0213-reintroduce-local-read-only-hudi-plugin.md); Parquet remains the default product. “Implemented” below means current source with its separate component evidence, not completed current Worker/App/native acceptance.

| H1 historical feature | Current disposition and finite boundary | Current implementation / owner |
| --- | --- | --- |
| Exact selected completed Instant; two-Open drift | **Replaced.** Open retains one captured Session/recipe and source Revision. Later commits do not advance it; Open Latest creates a fresh Session. COW selection and finite MOR candidate completion use actual positive completed input. Unsupported/incomplete history never selects an older/base-only row fallback. | `source_capture`, `cow_capture`, `timeline_capture`; [COW selection](../crates/prisena-hudi/COW_SELECTION.md); [MOR candidate](../plugins/formats/hudi/native/MOR_CANDIDATE.md). |
| Contract, requested/completion/action/state, schema/key/partition/precombine facts | **Implemented as labelled evidence.** Properties retain occurrence order, decoded values, duplicate-last lookup and original spelling; table/key/partition/precombine values remain declarations. Latest captured v6 JSON schema has a strict declared logical-schema TreeTable and original source link. It is not physical schema or row admission; absent/unsupported interpretation remains explicit with Raw. | `document.rs`, `document_timeline.rs`, `document_schema.rs`; [schema subset](../crates/prisena-hudi/COW_SCHEMA.md). |
| Timeline occurrences, Instant metadata, partitions, groups/slices, artifacts, log-block lists | **Replaced in part; remainder explicitly deferred.** Captured active names/states and canonical original payload windows are paged. COW has selected partition declarations, selected groups/slices, observed inventory and captured transitions linked to original metadata. MOR has observed native-member inventory and Required-held base/log associations; parent text is not a typed partition, and a log's origin link denotes its associated BASE declaration. Full history, semantic layout2 records, and per-log-block Inspection pages are not supplied. Open has not captured log block content; Query-local P/W parsing is not an Inspection block catalog. | `document_timeline.rs`, `document_evidence.rs`, `document_mor_evidence.rs`; [native guide](../plugins/formats/hudi/native/README.md). |
| Raw values, provider inventory, typed resource account | **Replaced/retired by role.** Generic Raw Code/Bytes preserve original captured properties and instant bytes; paths/native lengths remain observations. Current SDK Job/Run/source/P/W ownership replaces the old resource-account model. No official Hudi-provider inventory or fabricated memory/read/row metrics panel is presented; current Query uses its real checked StreamingTable and shared evidence. | `document.rs`, `document_timeline.rs`, `document_encoding.rs`, `row_source/query.rs`; [plugin contracts](PLUGINS.md). |
| Active Parquet child structure, Preview, page-introspect | **Physical child inspection deferred.** Table snapshot Preview is implemented separately. A held base recipe and checked row helper do not create a Parquet child Inspection Document, Page-detail permission or physical-schema page. Retaining this older feature needs a separately admitted neutral held-member inspection seam. Embedded log bodies stay Hudi blocks, not ambient Parquet files. | Current `document_cow`/`preview`/checked helper; no child Open/Page-introspect operation in the [Hudi declaration](../plugins/formats/hudi/plugin.json). |
| V6 COW snapshot SQL | **Implemented finite source.** Version6/layout1 COW, bounded closed active history/empty archive, completed `commit/UPSERT` and `replacecommit/INSERT_OVERWRITE_TABLE`, actual selected held Parquet members, strict latest/physical schema and complete checked rows. Preview and read-only SQL use shared original Task/P/W/Query/Run; no footer-count shortcut. Other actions/profiles or schema evolution refuse. | [COW selection](../crates/prisena-hudi/COW_SELECTION.md), [native guide](../plugins/formats/hudi/native/README.md), `row_source/{query,scan,logical_schema}`. |
| V6 MOR Avro updates/deletes/rollback | **Partial replacement, explicit refusals.** Current finite snapshot source admits format1 type5 Parquet data and type1 dedicated Delete-v3, DeltaCommit operations bound to actual completed members, legacy OverwriteWithLatest and the two explicit id/longField/byteField or uuid/ts/city profiles. Complete checked records/merge precede filters/output. Limits include one eligible block per slice, one change per key and no log-only keys. AvroData type3 and rollback/Command/compaction controls remain refused; this is not restored general Avro MOR. | [MOR planning](../plugins/formats/hudi/native/MOR_PLANNING.md), [MOR rows](../plugins/formats/hudi/native/MOR_ROWS.md), `mor_identity`, `delete_v3`, `merge_selection`. |
| V9 MOR log-only, compacted-block deduplication, reader2 | **Deferred/refused for rows.** No reader1 fallback, log-only/base-only snapshot shortcut or compacted-block deduplication claim. Properties/raw active metadata may remain available where ordinary capture completes. | Native finite v6 candidate/row gates; broader [H4 research](research/hudi-mor-bounded-implementation-research-20261027.md). |
| V8/V9 layout2 COW basic Open | **Metadata-only replacement.** Existing bounded properties/active-name/canonical raw capture remains available for fixed8/2 and9/2 profiles; source-labelled earlier metadata-only acceptance is retained. Semantic OCF/Avro timeline/schema/file-slice interpretation and rows are not restored. New H5/row acceptance does not inherit that earlier result. | `timeline_capture`, `document_timeline`; [earlier scoped record](research/hudi-active-metadata-native-verification-20261027.md). |
| V8 MOR, packaged MDT/HFile, Lance/ORC, archive history, CDC, unproved schemas/orderings | **Explicitly unsupported/deferred.** No typed snapshot/provider authority follows from names or dependency presence. Current row closure requires its fixed empty archive and supported physical/schema/payload/ordering profile. Eligible capture/read errors abort rather than silently downgrading; unsupported raw compatibility exists only in its declared capture branches. | [MOR candidate](../plugins/formats/hudi/native/MOR_CANDIDATE.md), [COW selection](../crates/prisena-hudi/COW_SELECTION.md), [scope plan](HUDI_PLUGIN_PLAN.md). |
| Contained local store, revision inventory, mutation denial, no-follow access | **Replaced.** Host-delivered descriptor-relative/no-follow SDK capture, covered Session, actual Required held members/witnesses, cumulative reads and final source fence; shared read-only SQL and Worker confinement. Display paths never grant reads. No V1 ObjectStore or old listing race is restored. | `source_capture`, `row_source/{ranges,query}`; [plugin authority contracts](PLUGINS.md). |
| Remote mounts/Silo, generation/lease refresh | **Out of this local scope.** No remote-source composition or credential/lease route is inherited. Fresh Open/source Revision is the local refresh behavior. | ADR-0213 and [declaration](../plugins/formats/hudi/plugin.json): localDirectory only. |
| Generator | **Retired/out of scope.** Archived declaration already had no Generator; ADR-0147 retired Hudi generation. Current declaration offers Open, Preview, Query and recognition only. Writes and maintenance remain absent. | ADR-0147 historical classification; ADR-0213; [declaration](../plugins/formats/hudi/plugin.json). |
| DF54/Arrow58 vendor/source packaging | **Superseded reference.** Current application remains DataFusion55.1/Arrow-Parquet59.3. H1's inventoried official Hudi-Rust compatibility probes are research, not a production provider selection; current Hudi native code uses repository-owned bounded leaf/checked helpers and SDK. No V1 dependency or old native result is restored. | [H1 cohort](../spikes/hudi-readonly-cohort/README.md), application Cargo/lock policy, ADR-0155/0213. |

Historical classification is complete for this finite implementation: each original feature has a current replacement, partial boundary or explicit deferred/out-of-scope disposition. This does not claim complete Hudi compatibility or restoration of every archived feature. Source213 has375 actual Worker recording files with independent audit0 and completed scoped native navigation/Bytes/themes/minimum-window/lifecycle observations. Its failed matrix exposed the schema Properties routing omission, fixed at94 with native212/Hudi-only70/strict/frontend PASS. Source94 retains its own native delta and failed strict result. Later source752c runtime checks and83 BrowserMock appearance qualified that prior main66f checkpoint, without relabelling earlier results. Currentc0 qualification is recorded separately above. The current joint256-page/1024-outline/2MiB Document ceiling is unchanged, with bounded16-row catalogs and captured raw windows; maxima do not promise all maximum text products fit.

### Prepared-delete declaration correction

The original trips DELETE_PREPPED metadata produced a real confined Open
refusal: the fixed JSON contains the prepped-input string marker and a nonzero
numDeletes declaration. The exact original-fixture regression first failed
with both source spans. The correction admits the marker only for already
supported prepped operations and the unsigned delete count only for a
DELETE_PREPPED log stat; neither grants row authority or supplies output counts.
Actual full leaf tests now pass282/0 and JSON21/0, including the original fixture,
negative controls, requested-Layout/allocation failures and exact cancellation.
The first281/1 test run retained an unrelated test-fixture instant mismatch;
only that original base instant was corrected. Source213 subsequently passes
the matched Worker/closed MOR gate and finite MOR App observations; the failed
213 matrix remains failed; the94 repair/native delta is complete but its two
strict test-only failures and latest-main integrated qualification remain open.
Scoped213 native lifecycle is closed.


### Prior main66f accepted checkpoint —752c runtime and83 frontend

Source83 changes only the shared documentIcons production fix and its test;
173 selected Worker inputs remain exact to752c. Actual Rust/Worker executions
at `752cbaf9241fe9d89425f5e950161acef1305dcc` pass
2945 workspace tests (32 ignored), workspace
all-target strict, wire, Host graph, frontend and both DuckDB leaf modes. The official gate covers
38 Worker selections plus isolated SDK/native/generator
checks; its command aggregate is4779/0 (398 ignored). Fresh Some/COW/MOR gates and the exact matched
Hudi+Parquet App complete the source752c finite native workflow;83 adds its
separately qualified frontend/BrowserMock appearance. Both are described in
[the integration record](research/hudi-cow-mor-integration-verification-20261028.md).

Original213/94 failed/canceled checks and native observations retain their
source labels; no old cohort is relabelled as a new execution. This accepts the
implemented finite local v6 COW/MOR scope only. Deferred/refused historical
families, remote/write/Generate and broader schema/history semantics stay
outside this acceptance.

## Held base-file footer pages — 2026-10-28

`hudi.physical` ([ADR-0233](decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md);
[table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md) S5) draws a held
Parquet base file's footer through the shared footer leaf: the data file, its
physical schema, its Row Groups, each Row Group with its Column Chunks, and
each Column Chunk. It is Hudi's first metadata Function, so the declaration
gains `metadataPreview`. The Open links each held base file from the COW
recipe, each COW file slice page and each MOR association window's Base rows,
and pays for those links in its existing Document quotes.

The LiveRead shares the Preview's local profile, admits its own P on the
actual Task and reads only footer Metadata of the selected member, under the
helper's Hudi v6 footer profile. It grants no row, merge, log or profile
authority, and the c0/f7 qualification does not cover it. The
[footer ledger](../plugins/formats/hudi/native/FOOTER_INSPECTION.md) owns its
request, funding, refusals and checks. COW has Rust, Host, conformance and
confined checks on a branch-built `hudi-development` Worker. The MOR rows gate
reads each held base file's footer too, but needs the inventoried hudi-rs
archive and has not been run with this change. Native acceptance is
outstanding.

## SQL metadata tables and column hints — 2026-10-28

S6c of the [table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
(ADR-0234, D14/D15) registers three tables beside `data` when a Query admits
rows (a frozen COW recipe with selected base files, or a MOR candidate with
base origins):

| Table | One row per | Columns |
| --- | --- | --- |
| `timeline` | active timeline member, in the timeline page's order | ordinal, name, requested and completion times, action, state, native kind, observed bytes, whether its payload was captured |
| `properties` | decoded `hoodie.properties` occurrence | ordinal, key, value, source start and end, whether it is the effective (last) occurrence |
| `files` | held file: a COW recipe's selected base files, or a MOR candidate's held base and log files | inventory ordinal (the footer read's `file`), path, kind, observed bytes, COW instant, MOR base file |

- **Sources.** Rows are read from the retained capture, with no source read.
  A timeline row's times, action and state are its name's declaration,
  re-read without allocating by the leaf's `timeline_name_declaration`;
  instant times stay text, as Hudi compares them.
- **Open.** Open states the tables in `query_tables`. When the meta columns
  are stored (MOR, or `hoodie.populate.meta.fields` absent or `true`), it also
  states `query_columns`: the five `_hoodie_` columns, then the declared
  schema's top-level fields, parsed again under their own working quote. A
  Host test checks them against `data`'s actual columns. Open keeps no
  overview in the Session, so nothing new is retained.
- **Rows hint.** The landing's snapshot Rows block names the same columns,
  each kind by its declared family (S7d, D23), priced in the same Query-hints
  quote. A declared name the hints leave out leaves the block with no hint.
  The Host test checks the hint's names and kinds against `data`'s.
- **Funding.** The Query's P is a composed quote, so the binder adds the
  tables' bill to it: each provider and schema, four full scans of each table
  at the Query's batch size, their vector, and the value owner joining their
  schemas to `data`'s values, which the guard returns. The local Preview
  binding registers no tables and pays nothing for them.
- **Checks.** Rust, Host and spawned confined checks pass on a branch-built
  `hudi-development` Worker for COW. MOR's column names have unit coverage
  over the authentic latest deltacommit; the MOR rows gate needs the
  inventoried hudi-rs archive and was not run. Native acceptance is
  outstanding.

## File-slice Preview — 2026-10-28

S6d2 of the [table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
(D16) gives each COW file slice page its own rows.

- **Read.** The slice page holds a "Rows of this file slice" block and offers
  "Preview data" before its footer action. The request names the slice,
  `{ "slice": n }`, the recipe's selected base file `n`. Required
  verification and schema admission still cover the whole recipe; the scan
  then reads that one base file.
- **Header.** The rows state the slice as their scope, by the slice page's
  title. Every row is annotated with its base file (`baseFile`), whose one
  target is the footer page the slice page also opens.
- **Funding.** The binder adds the window's fixed bill to the Preview's
  original P: one crumb, one annotation with at most 100 values, and the
  footer descriptor. It builds them from the frozen recipe after admission.
  The shared nested quote prices them in the encoding W (S6d1).
- **Not covered.** D8 drew the slice tree over the COW evidence only, so MOR
  has no slice pages. A MOR slice request refuses (`slice-profile`), and MOR
  slice rows wait for MOR slice pages. The whole snapshot's rows state no
  file annotation: the engine's plan keeps no row's member, so it is absent
  rather than guessed.
- **Checks.** Rust, Host, the spawned footer gate (now also reading a slice's
  rows) on a branch-built `hudi-development` Worker, Bun and the Browser Mock
  recording. The MOR refusal has no automated coverage: every MOR fixture
  needs the inventoried hudi-rs archive. Native acceptance is outstanding.

## Plugin guide development checkpoints

This checkpoint preserves the source and acceptance notes from the shared plugin guide. Dated records describe their named revisions and cohorts.

Hudi has an approved local read-only development scope under
[ADR-0213](decisions/0213-reintroduce-local-read-only-hudi-plugin.md).
Its [plan](HUDI_PLUGIN_PLAN.md) separates implemented source, qualification and
remaining COW/MOR acceptance. Current development source declares `open`,
`dataPreview` and `query`. Open captures literal `.hoodie/hoodie.properties`;
fixed declared profiles 6/1, 8/2 and 9/2 also capture bounded active names and raw
payloads. Property paths never direct I/O. Completed canonical metadata is
Required; pending payloads and namespaces are Discovery. Inline properties,
catalog and original-byte pages need no metadata callback. Open reads no Parquet
rows and derives no row schema/count from declarations.

The narrow v6/1 COW path additionally captures a complete bounded Discovery
tree, a Required empty `.hoodie/archived` directory and selected Required held
base members. The owned reduction freezes an actual completed instant and
recipe; unsupported semantics remain labelled raw metadata, while actual unsafe,
failed or limited source operations refuse Open. Later ordinary commits do not
advance that Session. Required changes fail subsequent verification; Open Latest
captures a new recipe/Revision. The [native guide](../plugins/formats/hudi/native/README.md)
owns its exact capture bounds and source/quote contracts. The raw 8/2 and 9/2
profiles remain metadata-only for row operations.

Candidate Preview/Query use the same private held-source binder, original
planning P and actual producer W. Before table binding, every selected physical
schema must agree and satisfy the original latest commit's bounded logical
declaration, including ordered user names/types/nullability. An absent or true
`hoodie.populate.meta.fields` requires the exact five stored metadata fields;
false permits either that complete observed prefix or data-only fields. The flag
controls value population, not whether the writer stored the prefix. No prefix
is fabricated and user-field comparison stays strict. There is no missing-field
fill, virtual column,
cast or schema evolution. Binding admits complete topology; executed scans check
full rows before projection. The StreamingTable supplies no admitted row statistics. Empty
recipes lack an admitted physical schema and refuse rows. The helper's explicit
[v6 physical subset](../crates/prisena-parquet-admission/README.md#explicit-inventoried-hudi-v6-physical-option-source-implementation-unbuilt)
and [logical subset](../crates/prisena-hudi/COW_SCHEMA.md) bound compatibility.

The combined H4 source also captures a narrow v6/1 MOR candidate through the
same original Open C/input. Open admits no merged Snapshot. The common binder
chooses the full MOR path, preparing metadata/profile/latest/writer/physical
schemas under original P, then complete checked records, typed Delete-v3 and one
input-wide legacy overwrite merge under actual W before output. Every failure
aborts without base-only fallback. A separate Rows operation has no inferred
columns/count. [The native planning and producer guides](../plugins/formats/hudi/native/MOR_CANDIDATE.md)
own source, work, shared read and alias limits. Combined MOR source is not yet qualified; earlier pure/native metadata
results do not qualify its original P/W, Some or row behavior.

Candidate H5 inspection adds generic paged COW partition/group/slice/inventory/
transition catalogs and a strict latest declared logical-schema TreeTable.
Every value remains labelled as a declaration, selection or observed source
fact; original Raw links retain source-member/token offsets. Unsupported schema
syntax remains inspectable as unavailable plus Raw, while source, cancellation,
allocation and budget failures fail Open. The same original Open C pays the
projection and one whole-result count-before-encode pass within the existing
2 MiB/256-page/1,024-outline ceilings. Source213 has 375 real Worker recording
files with independent audit0 and scoped native presentation/lifecycle evidence.
The source94 Properties route repair has its own matched-pair native delta.

`hudi.preview.v1` selects a candidate local Some profile: 512 MiB, one active
Job, one thread/partition and batch size 1,024. The held footer read
`hudi.physical.v1` shares it; its [footer ledger](../plugins/formats/hudi/native/FOOTER_INSPECTION.md)
states its own funding. It uses the actual context/Task/runtime
and ordinary read_table Snapshot. Rows windows accept limit 1–100 within the Job
allowance, with offset+limit at most 2,097,152 and total None; the actual reader,
work or result bound can refuse earlier. A nonempty recipe page offers the Rows
operation without fabricated columns/counts. Each COW file slice page offers its
own rows (S6d2): the request names the slice (`{ "slice": n }`), the scan reads
that one base file, and the rows header states the slice as its scope and
annotates each row with the base file whose footer page it opens. Query uses
the shared read-only SQL/Run path and `data` binding. The private Preview
binding returns the same
original P. Two once-only W scopes on that P/task/account separately prepay the
bounded staging Vec (at most 100 rows/nonempty batches) and new encoder scratch.
The latter invoice borrows the actual staged typed graph before constructors;
physical buffers retain their original source W. The actual prior-paid receiver
writer receives the existing Rows/IPC frame directly and mints the nominal
result; no legacy result Vec is returned. Ordinary success/error paths drop
execution aliases and await source cleanup/final Required verification before
minting. Panic requests stop and follows central owning-error/runtime cleanup;
it claims no successful final fence. Original schema/buffer last-Drop and central
account-zero remain separate obligations.

Current c0/f7 qualification is recorded in [the source record](research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.

Declared capabilities and source conformance cases are not runtime acceptance. Scoped active-metadata native qualification at
`4fc02769` ([record](research/hudi-active-metadata-native-verification-20261027.md))
and properties-only `c64fb874`
([record](research/hudi-properties-native-verification-20261026.md)) remain
historical, separately scoped evidence. They qualify neither this frozen recipe
nor Preview/SQL. H3/H4/H6 were incomplete at those historical metadata-only
checkpoints; current finite qualification is recorded separately above.
Generate and writes remain absent.
