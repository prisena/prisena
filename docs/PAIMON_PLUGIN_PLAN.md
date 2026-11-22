# Paimon read-only plugin

Approved on 2026-10-26 by the repository owner's request to plan, establish a
goal and deliver incremental pull requests. [ADR-0214](decisions/0214-reintroduce-local-read-only-paimon-plugin.md)
owns scope; [PLUGINS.md](PLUGINS.md) owns the generic implementation contract.
P0 was planning only. P2 implements bounded metadata protocols and fixtures;
P3 completes the metadata-only declaration, source capture, Document and scoped
local native acceptance at `aa5f78ce`, refreshed at `2af3261e` after main's
Host ownership changes ([record](research/paimon-metadata-main-integration-acceptance-20261026.md)).
Finite append Query has scoped acceptance at `ed2a1203`. Normal finite PK Query and ordinary Preview are implemented. The
[current record](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
composes14 Rust gates at `78af00ae`/`ade0edb7`, wire checks and a fresh ordinary
Worker with2 Paimon/7 shared confined checks. The
[4719 finite native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
completes the listed local development P4/P5/P6 scope, including the512 MiB/K1
Preview operational profile and source/Run/FD/Quit lifecycle. Unsupported
profiles keep explicit shortfalls; writing, remote/catalog/default-product and
release distribution remain outside this acceptance.

The development Worker reports classified local refusals with static
Developer Detail and retains the original Query and read accounting.
[Paimon failure evidence](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-paimon-failure-evidence)

## Paimon legacy cause reductions

Query setup retains fixed explanations for the actual planning, metadata
provider and source declaration refusals. Source retirement checks the
recorded held-read failure first, then the producer fault. Only the fallback carries the final
drain or verification-claim detail. Preview and the held footer classify
local context and funding failures. Bounded field projection distinguishes
byte-limit, allocation and serialization refusals. The footer still
reports the original receiver failure first.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Paimon | 128 → 0 | 0 → 17 | 0 → 0 | 0 → 85 |
| Repository | 128 → 0 | 346 → 363 | 7 → 7 | 524 → 609 |

The final O5 slice leaves the regional limits file with comments only.
The cause gate matches 979 reviewed exceptions and zero legacy sites.
[O5](https://github.com/prisena/prisena/issues/1066)

The exact native source `cea8c5e55` passed all four scoped Worker selections
with 844 tests across ten executions and strict Clippy. The existing
bounded field projection test passed with Developer Detail enabled. It
covers exact-capacity success, refusal with the established labels and
static detail, and borrowed deletion-vector field projection.

The actual paired development Worker had SHA-256
`b1c6a30ffebaebf9ffff3e7542e2bdc2190d917cff2ccc603fcf245e1af232bb`.
All three A3c Paimon probes and a Parquet Document, Preview and Query
regression passed on macOS 27.0.1 arm64. They exercised the existing
failure codes and subjects, Job, Session and Epoch attribution, retained
metadata navigation, ordinary rows, Required-input refusal, same-Worker
recovery, account retirement, descriptor release and process reap.

The Cargo fingerprint chain bound that Worker through the Paimon plugin,
leaf and zstd-safe to the verified native-minimal zstd-sys artifact. The
native certificate SHA-256 was
`213e8a86db4ef26ba22012f4c2ed9851d9e803b4aea8edca574e24024adae88c`.
The pinned CLT clang reproduced all eleven selected C objects. Native
and ASan guard suites each completed 6,111 native calls. The measured
static context was 95,968 bytes and the selected C stack frame sum was
34,752 bytes. The five checked Mach-O symbols and load commands confirm the Worker's
bundled static Zstandard link.

Both locked Paimon leaf modes passed 163 and 183 tests and strict Clippy.
The exact Arrow Avro source check and locked independent OCF harness
passed. Its 89-package graph retains five Arrow 59.3.0 identities, and
its two tests cover 50 archived metadata files with 79 decoded records
and the record budget refusal. The archived fixture verifier matched 97
files across four exact Git trees. The current official Java corpus has
77 files. The independent Java PK replay matched eight files, 14 rows,
two deletion-vector frames and 32 sort cases.

The supplemental recheck of the unadopted Paimon Rust 0.4.0 upstream
archive hit a download timeout. Its original source comparison remains
in the [P1 source probe](../spikes/paimon-reintroduction/SOURCE_PROBE_REPORT.md).
The earlier 4719 Native record keeps its original artifact binding.

## Paimon retained projection memory audit

The M4 decision is **no-go** at the original-payment and adapter reduction
gate. Paimon's only retained Function, `paimon.page`, runs as
`paimon.page.v1`, uses the captured Session and constructs its Page or
Outline directly. The shared encoders
validate and serialize it into an ordinary Vec. The decoded-field writer's
`try_reserve_exact` is a Vec capacity request under the existing 256 KiB
bound. The retained model, validation and output paths acquire zero
projection-ledger leases. The result enters the existing framed transfer
with ordinary ownership of its Vec.
[Stage #1202](https://github.com/prisena/prisena/issues/1202) ·
[ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md#m3-go-or-no-go)

| Path | Existing bound or owner |
| --- | --- |
| Callback admission | Claimed Session, 1 MiB request and four shared callback slots |
| Page and Outline model | Captured Session, bounded windows and normal Document validation |
| Decoded-field and original-byte windows | 256 KiB decoded field, 8 KiB original bytes and 16 KiB continuous hex |
| Encoded result | Original Vec lifetime and 2 MiB response gate before framing |
| Open, Preview and Query | Separate capture, LiveRead and Query accounts |

The inventory finds zero prior model and validation reservations to replace.
`lib.rs` and `document.rs` stay at a combined 3,964 lines. The ordinary
Paimon selection keeps its Worker ceiling unset. This stops the ordered
rollout before a Paimon candidate, paired A/B performance or enabled
Paimon pressure outcome can qualify.
[Measured rollout outcomes](FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#m4-measured-outcomes)

### Current-path measurements

The fixed baseline is `a5f6f3aa252f6b11ac7336788bd9c9d30fa0a2e8` with
lockfile SHA-256
`a0f2f8f7a47e9f8c77699ff08577feeb43475bf87895dce6946b8b474240cf96`.
The selected append fixture uses Snapshot 2 and Zstandard OCF manifests,
Git tree `756e289679c3222ab2d7d79063f500feb838fcfb`. The Host fixture
helper and native smoke each copy that directory byte for byte.
[Fixture source](../test-data/paimon-standard-v1/append)

Eight Page and Outline requests to `paimon.page.v1`
returned frames through the real gRPC adapter. The same eight
requests returned the original bytes after removing the disposable
manifest directory. An invalid request gave
`privateSchemaMismatch (paimon-page)`, and a foreign member gave
`invalidWindow (paimon-raw-member)`. The Host checks Window and Session
ownership before dispatch, so a foreign Window with invalid JSON still
gets `OwnerMismatch (session-handle)`. For a dispatched request the
adapter decodes JSON, checks the 64-byte field-name bound and resolves
the Session before selecting a member. A long field name with a foreign
member gives `invalidRequest (paimon-field)`. The 2 MiB response gate
runs after Document validation and encoding, before framing.

An observer held four genuine callbacks after they constructed their
responses. The ledger then reported four operations and zero reserved
bytes, peak bytes and leases. The four frames arrived unchanged.
After delivery it had zero operations, bytes and leases. A one-second
transport deadline canceled the actual gRPC token while the observer
held the callback. That call returned no frame. After releasing the
observer, the same Session returned its original bytes and the ledger
drained. The temporary observations are separate from the adapter source.

### Non-Rust allocations and watchdog

The admitted Paimon Open path uses the caller-owned static Zstandard
context. The fresh native-minimal certificate reproduced all eleven
selected C objects byte for byte. The measured context is 95,968 bytes
and the selected C frame sum is 34,752 bytes within the 64 KiB native
stack reservation. The native and ASan exercises each complete 6,111
calls. The initial Xcode artifact used a 27.2 C deployment target and
the certificate rejected it. The tested Debug Worker uses the selected
CLT 27.0 SDK and the pinned Apple clang 21.0.0
(`clang-2100.3.34.2`). The retained projections read captured metadata
and the admitted Parquet data route uses the uncompressed and Rust Snappy
subset.
[Static Zstandard source procedure](research/paimon-zstd-native-qualification-20261026.md)

| Artifact | SHA-256 |
| --- | --- |
| CLT Debug Worker | `9f898e5766e4582a0860618b209eaaed55228e741ec6527c1d87e9e759086379` |
| Ordinary Release Worker | `6fa1ee1c1cf2d79ae5eca32bcee5e9cda5fd5cf3d833de716c52807c86414575` |
| Selected CLT static archive | `9aa14e01a55eda466e68279577aa1e141dbcfc726147783314f320868c42be3e` |
| Native-minimal certificate | `d29e0eebee40d6b5c4e6f142900cc3c593246625f181240869f8b47a1bc15cbb` |
| Signed native Host | `e88c986d0fec7d7d82d68a23ee3829e5edb4eaa92a1972abdc7fbce15637b672` |
| Signed CLT Worker | `14d966fe80c67376cb3c09768d356471383d649ad742432cb15936f7144a05dd` |

Both ordinary Workers completed eight confined Open, retained page,
Preview and Query workflows. Each read the four logical rows. The V4
Libproc sampler requested a 2 ms interval for the exact supervised
child. The Debug run observed 14,615,176 bytes of peak footprint in
188 samples, with a 3.043 ms maximum gap. The Release run observed
13,877,824 bytes in 100 samples, with a 3.025 ms maximum gap.

The independent C allocation child uses the M0 watchdog source
`437de11c90f70e8e9544fda03baf8b0ce9b5d701` with the 2 ms trial and the
96 MiB threshold selected. It exercises the actual signal and reap
boundary. Each of
these ten trials crosses before its 512 MiB touch cap and stays within
the 64 MiB margin. These are independent watchdog trials, alongside
footprint observations of the ordinary Paimon Workers.

| Trial | Crossing interval ms | First overshoot MiB | Post-signal lifetime overshoot MiB | Touched at detection → reap MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 3.016 | 6.58 | 6.70 | 100 → 100 |
| 2 | 3.021 | 40.55 | 40.72 | 132 → 132 |
| 3 | 3.015 | 47.02 | 47.19 | 140 → 140 |
| 4 | 3.014 | 43.19 | 43.38 | 136 → 136 |
| 5 | 3.008 | 37.77 | 37.89 | 132 → 132 |
| 6 | 3.012 | 45.81 | 45.92 | 140 → 140 |
| 7 | 3.016 | 48.31 | 48.48 | 140 → 140 |
| 8 | 3.014 | 33.88 | 33.98 | 128 → 128 |
| 9 | 2.103 | 1.17 | 1.30 | 92 → 92 |
| 10 | 2.981 | 3.97 | 4.09 | 96 → 96 |

The signed App opened Snapshot 2, listed two Manifests and seven
captured metadata members, expanded the Outline and drew the selected
manifest-list's original hexadecimal bytes. Native Query on the same
table returned 4 for `SELECT COUNT(*)` and showed four Plan phases. The App
quit normally.

The strict native adapter passes 121 tests and warnings-denied Clippy,
including the exact decoded-field byte boundary. The selected Worker
passes 55 in-process tests and three
separate confined checks. The latter cover metadata/navigation and
source-free retention, ordinary Query and source refusal/recovery, and
typed failure attribution. The leaf passes 163 plain and 183 static
Zstd tests and warnings-denied Clippy. The immutable Avro source,
97 archived fixture files and locked OCF harness with two tests also
pass. The named frontend build and live native checks use the
ordinary Paimon development configuration.

## Outcome and scope

Deliver a local read-only `paimon` development plugin with bounded inspection,
Preview and SQL through the Inspection Document and shared Query/Run path.
Keep Parquet as the default product. Writing, Generate, remote stores,
catalogs and product promotion are outside this goal.

The final milestone includes ordinary append tables and primary-key
deduplicate merge-on-read tables, with sequence/row-kind/delete correctness,
partitions and admitted schema evolution. Append-only SQL is an intermediate
slice. Every other merge engine, deletion-vector variant, bucket mode,
physical format or schema conversion gets an explicit tested support/refusal
entry. Missing row support must remain visible while admitted metadata is
inspectable. Metadata-only Open or a directory-wide file scan cannot complete
this goal. Deletion-vector application is a required target for the ordinary
primary-key profile, subject to exact reader/admission gates.

## PR sequence

Each row is a reviewable slice; split further when a source change, dependency
policy or native gate warrants it. Open dependent PRs against their predecessor
when it is unmerged; record that dependency in the PR. The owner's subsequent
instruction authorizes commits, pushes and PR creation, and permits completed,
verified PRs to be merged in dependency order, including future stages.
The repository permits squash merges only; the final integration retains
reviewed source commits and stage links in its PR history and this ledger.
This changes publication procedure only; independent review and every stage's
applicable automated and native completion gates still apply. The earlier
no-automatic-merge statement in ADR-0214 remains its original historical body.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope ADR, this plan, official-source research and current-document routing | Facts/links, immutable prior ADR bodies, independent review and diff check | Squash-merged [#740](https://github.com/prisena/prisena/pull/740) at `d2a13ec2` |
| P1 | Isolated exact-cohort dependency and semantic probes; historical feature/oracle inventory; choose the checked read implementation | Independent lock; DF55.1/Arrow59.3 identities; append/PK/delete/schema/codec oracle and failure evidence; original sources/licenses; no application dependency change | Initial probes squash-merged [#743](https://github.com/prisena/prisena/pull/743) at `500cb9ec`; bounded metadata route selected in ADR-0215; the finite checked row cohort is qualified by P4–P6 below |
| P2 | Pure bounded `prisena-paimon` capture/reconciliation leaf and reproducible fixtures | Snapshot-first/exact schema; complete manifest closure and active identities; JSON/OCF/type/path/extent limits; malformed/one-over/cancellation tests | P2a protocol/fixture prerequisite squash-merged [#746](https://github.com/prisena/prisena/pull/746) at `f4bd8278`; P3 closes finite metadata capture funding and accepting-artifact follow-up; Query/row P/W remains separate |
| P3 | New generic metadata plugin, local development selection and retained Document pages | Generated registration/wire/selection/conformance gates; no-follow held members; atomic capture/publication; fresh confined/native Open/navigation | Complete; scoped metadata native verification at `aa5f78ce` ([historical record](research/paimon-metadata-native-acceptance-20261026.md)) and fresh main-integration verification at `2af3261e` ([record](research/paimon-metadata-main-integration-acceptance-20261026.md)); [#749](https://github.com/prisena/prisena/pull/749) records publication status |
| P4 | Admitted fixed-Snapshot ordinary append Preview/Query through the actual shared runtime | Fresh scans, empty/multiple/partitioned data, schema identity, read-only SQL, original P/W funding and source fences; real Host/native Results/Plan/Profile/cancel/recovery | Complete for the listed finite local append Preview/Query profile: actual Rust/ordinary/confined and paired native source4719 results, including the512 MiB operational profile. Earlier ed2a append evidence retains its source ([record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)). |
| P5 | Primary-key deduplicate MOR, deletes/DV and admitted schema evolution; reconcile all historical local features | Independent logical oracles across levels, sequence and row kinds; post-merge filters; delete-only/compaction/schema changes; each unsupported profile explicitly refuses rows; native Query acceptance | Complete for the admitted finite MOR/DV/sequence/row-kind/partition/evolution profiles listed in the native guide and source4719 record. Unadmitted combinations retain explicit metadata-only refusals; this is not all Paimon feature support ([record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)). |
| P6 | Complete bounded presentation, combined selection and final acceptance | All affected automated gates, three appearance modes/400×270, native Open/Preview/Query/lifetime and Parquet regression; tested commits and precise limitations recorded | Complete for the listed local development scope at4719: actual Preview paging/Query/source recovery, retained Run/FD/Quit lifecycle, Parquet regression and System/Light/Dark400×270. RuntimeOS27.0.1/deploy26; no OS26 runtime or release-distribution claim ([record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)). |

P1 selected the bounded metadata and checked physical-reader route from measured
evidence. Official `paimon-rust` v0.4.0 remains an unadopted alternative;
the [research record](research/paimon-read-only-plugin-research-20261026.md)
tracks its immutable source, engine mismatch and semantic risks. A dependency
pin, source patch or new shared authority contract needs its own decision and
reproducible source/cohort gates. Retain the application's existing pins and
lockfile until that choice is recorded.

## Implementation seams and source rules

- `crates/prisena-paimon` owns pure schema/Snapshot/manifest interpretation and
  the selected active-file recipe. It owns no native source, Session or Query
  runtime. Use bounded neutral JSON/OCF/physical helpers where qualified; the
  Worker leaf-isolation gate prevents depending on another format's leaf.
- `plugins/formats/paimon/plugin.json`, its SDK-based `native/` crate and
  optional `i18n/` catalog are the plugin. Add the Worker's optional dependency
  and `plugin-paimon` feature, a development build configuration, generated
  registration and conformance fixtures. The plugin test entry owns ordinary
  Host-path cases and observers at the SDK adapter's callbacks. The Worker
  owns probes that instrument the privately assembled runtime or inspect a
  supervised process. Declare only implemented capabilities. Shared
  Host/Workbench code remains format generic.
  [Test ownership and mapping](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b3e-paimon)
- Discover the current Snapshot first, then capture its exact referenced
  Schema and complete manifest-list/manifest closure. An empty table with no
  Snapshot needs a separate valid metadata/zero-row recipe. Never select a
  newer unreferenced Schema or silently fall back from malformed selected
  metadata. Base and delta manifests are both authoritative for a batch scan.
- Reconciliation uses the format's complete file identity, including level
  and auxiliary identities; filename-only or occurrence-order deletion is
  insufficient. Snapshot record counts remain declarations, not measured
  logical row totals. PK rows require merge/sequence/row-kind semantics;
  filtering raw versions before merge must not change the logical answer.
- All discovery/reads derive from the delivered table-root descriptor and
  existing read-only confined extension. `TableInputCapture` freezes selected
  metadata and held members. Latest discovery uses Discovery observations;
  selected metadata/data/delete/index inputs and necessary negative
  observations use Required observations. Reject escapes, links, special
  files, foreign authorities and unsupported external paths before I/O.
- Freeze the Snapshot/Schema and exact member witnesses into the Revision.
  New commits do not silently advance a Session. Changed/expired Required
  inputs refuse live reads; retained projections continue from captured
  evidence. Open Latest acquires a fresh Session. Document tables and raw
  bytes use the existing paged/windowed contracts.
- Query binds the retained Session using the actual `QueryTableRequest`,
  central Task/runtime and original planning/execution P/W accounts. Providers
  receive checked readers, never display paths or SQL. Source constructors,
  schema/value/error storage, readers and aliases keep their original payment;
  shutdown joins actual source activity before final Required verification.
  Use the shared read-only guard, exact executed plan and Run transport.
- Before capture/row adoption, the owning leaf/source guide must specify
  numeric ceilings for discovery, metadata bytes/members, JSON/OCF/schema
  work, decoded records, active files, source handles, row/codec working
  storage and retained evidence. Limits must precede allocation/I/O and have
  exact/one-smaller or one-over tests. A parser/provider success alone does
  not qualify complete source accounting or containment.

## Semantic and acceptance matrix

P1 inventories archived cases as reference evidence and regenerates small
fixtures with a pinned official writer plus independent expected logical
rows. Preserve fixture provenance and the canonical Parquet fixture.

| Family | Required checks |
| --- | --- |
| Snapshot/metadata | Exact referenced Schema, base+delta manifests, ADD/DELETE identity, compaction/level changes, empty/no-Snapshot, missing/corrupt selected member and history coverage |
| Append | Multiple files/buckets/partitions, empty data, duplicates retained, schema evolution and supported physical codecs/types |
| Primary key | Deduplicate MOR, sequence ties, insert/update/delete row kinds, old/new levels, DV/compaction, predicates after merge; explicit refusal of unadmitted partial-update/aggregation/first-row modes |
| Extended declarations | Avro/ORC data, changelog side files, dynamic bucket/HASH index, data evolution, row tracking, managed blobs, external paths and other options classified as implemented-and-verified or explicitly limited |
| Source/limits | Symlink/traversal/FIFO/non-UTF8, metadata/decompression/schema limits, FD limits, Required in-place mutation/replacement/expiry, new commits and Open Latest |
| Query/lifetime | Repeated SELECT/count/filter/projection/aggregation/LIMIT/self-join, SQL write rejection, cancellation/recovery, shared concurrency, final source fence, retained Runs and last-owner FD release |

Use normal-factory sources through the real Host/Worker path. Fixture hooks,
standalone probes and Browser Mock establish only their named test scope.
The [local acceptance workflow](LOCAL_ACCEPTANCE.md) owns the native gate.
Record commands, actual tested Git commits, artifact selection and remaining
limitations separately for each PR. Use independent review before publication;
fix actionable findings and re-run affected checks.

Application changes require Rust format, locked unit tests and warnings-denied
Clippy, frontend build/Bun tests, wire and plugin generation/import gates,
frontend selection, engine-free Host and Worker feature/conformance gates.
Source/dependency changes also require their exact inventories and locked
independent harnesses. Native changes require fresh paired/confined Open,
inspection, Preview/Query, cancellation/source change, Session/Run/FD retirement
and Parquet regression. Visual changes cover system/light/dark and minimum
400×270 windows. Documentation-only slices use facts, links and diff checks.

## Execution ledger

- P0 starts from clean `origin/main` `21ed0d918a7777f78e4bc76eec1809847a4bef29`
  in the dedicated `paimon-readonly` worktree. The active Delta/Iceberg stack
  ([#731](https://github.com/prisena/prisena/pull/731),
  [#734](https://github.com/prisena/prisena/pull/734),
  [#736](https://github.com/prisena/prisena/pull/736),
  [#738](https://github.com/prisena/prisena/pull/738)) remains separate.
  Any later reuse must name its merged or stacked dependency and requalify
  the combined cohort. Initial free space is approximately 107 GiB; target
  cleanup is unnecessary at this checkpoint.
- The P0 document checks resolve all 344 relative links in the nine changed
  Markdown files, preserve the original ADR-0155 bytes after removing only
  its new preface, and pass `git diff --check`. Independent review found one
  conflicting research-stage table; it now links this canonical plan and the
  reviewer confirmed the finding resolved. No application or native check
  is claimed for this documentation-only slice.
- P0 was first published as [#740](https://github.com/prisena/prisena/pull/740)
  at `9353dd45`, then squash-merged on 2026-10-26 as
  `d2a13ec2630c5f60a8ecbadef68a92fd12c37393`. The initial-probe slice
  [#743](https://github.com/prisena/prisena/pull/743) was then squash-merged as
  `500cb9ec6a638911050179fe623303b946dbcdd3`; it remains a partial P1
  delivery: [source candidate report](../spikes/paimon-reintroduction/SOURCE_PROBE_REPORT.md),
  complete archived fixture identities/literal oracles, and
  [current OCF compatibility](../spikes/paimon-reintroduction/ocf-probe/README.md).
  Both official source archives match across938 files/17,639,161 bytes.
  Original source no-deps metadata succeeds; full metadata does not resolve
  and no official provider compile is claimed. The separate89-package OCF
  probe passes two tests and strict Clippy over 50 Zstandard files/79 decoded
  records. It uses the existing legacy checked reader, not Complete admission.
  An [independent official Java2.1 writer](../spikes/paimon-reintroduction/java-writer/README.md)
  also passes ten literal per-commit append/PK/delete/DV oracles while preserving
  default Zstandard metadata. Default Zstandard Complete admission, finite
  application table semantics and native acceptance remain explicit next gates.
  Independent cross-review covers the source probe, historical fixtures,
  checked OCF tests and current Java writer. Findings on scratch-path writes,
  lock-change exit status and malformed oracle evidence are fixed and
  rechecked. This P1 probe slice changes neither root manifests/locks nor
  production sources.
- The concurrent DuckDB plan had independently allocated ADR-0210. Paimon scope
  is now ADR-0214, with its accepted body preserved byte-for-byte below the
  corrected heading and a navigation notice at the old path. The numbering
  follow-up `f5fda9ce` updates [#740](https://github.com/prisena/prisena/pull/740);
  [#743](https://github.com/prisena/prisena/pull/743) includes it at `5d63c284`.
  At that numbering checkpoint no PR had been merged; the later P0/P1 merges
  are recorded above. ADR-0215 records this task's bounded-reader choice.
- P2a adds the shell-free metadata leaf and the
  [static-codec source guide](research/paimon-zstd-metadata-admission-20261026.md).
  The root lock adds only this local package; all existing package records,
  source identities/checksums and engine pins are unchanged. Optional
  `metadata-zstd` uses the existing registry versions with experimental static
  bindings, not a patched or ambient library. It grants no native profile.
  The leaf consumes every admitted record/field through exact block tails;
  schema callbacks and codec permission also apply to empty members.
  A shared per-member decode budget does not reset at block boundaries.
- Current official-writer fixtures preserve77 original files/88,880 bytes under
  `test-data/paimon-standard-v1`. The reproducible Java observer invokes
  official `FileEntry.mergeEntries` over base+delta occurrences and independently
  checks logical rows. It records complete metadata-active identities separately
  from planned DataSplits. Ten current Snapshot recipes match Rust by every
  identity component plus schema/size/physical-row/sequence/delete/key evidence.
  The initial representation-comparison RED is retained in the observer record:
  Java `BinaryRow.toBytes()` is memory evidence, while official
  `SerializationUtils.serializeBinaryRow` supplies the original Avro wire
  representation, including arity. Neither source bytes nor LATEST changed.
- At the P2a checkpoint, verification passed 67 tests with `metadata-zstd` and 51 without
  default features; neither run ignores a test. All94 current/reference OCF
  members normalize; all87 nonempty frames have unknown FCS and decode under
  fixed caller capacities. Tests include exact/one-smaller output,256/257 native
  internal blocks, hidden dictionary-ID-zero dependency, checksums, typed
  cancellation and complete selected metadata recipes. Warnings-denied Clippy
  passes both modes; workspace formatting passes. Independent cross-review
  resolved the empty-OCF codec permission bug and reviewed the static unsafe
  wrapper and independent oracle. No application/native/data-row gate is
  claimed by this component slice.
- P2a was published in [#746](https://github.com/prisena/prisena/pull/746),
  initially stacked on #743, then retargeted to main and squash-merged on
  2026-10-26 as `f4bd827812b23c9b26004265d5970f7a7ad2767c`.
  The tested protocol/fixture source is `d80f3d24`; its
  publication-ledger follow-up changes documentation only. That checkpoint left
  original capture-wide admission and the normal native metadata plugin to P3;
  the unchanged Preview/Query and PK/delete/DV completion gates remain later work.
- P3's [native acceptance record](research/paimon-metadata-native-acceptance-20261026.md)
  separates the complete Eb GUI workflow, final `aa5f78ce` eight-stage automated
  suite/source-artifact binding, and the fresh aa5 paired-process GUI follow-up.
  All eight stages and 123 logged Cargo commands returned 0. Workspace tests pass
  1,710 with 24 ignored; matrix counts are 1,916 per-command passes/285 repeated
  ignored counts across 30 selections, not additional distinct workspace tests.
  Explicit confined Paimon 1/Parquet 7, wire 100 schemas/2 outputs and both macOS
  Host/schema dependency graphs pass; x86_64 was a graph check, not compilation.
  Frontend build, 2,399 Bun tests and 16 selection gates pass on the same source.
  The actual final rebuild and C certificate bind 124 Worker/82 Host source files
  and 718 unchanged external lock records; leaf/sys/safe reuse is explicit.
  Three appearances, actual 400×270 Raw, selected-source refusal/recovery,
  empty/link/stale-hint cases, Parquet regression and retained-Run/FD/normal-Quit
  observations have their own exact executable/process identities. This closes
  only P3's finite metadata Open original payment/publication/source gates.
  P4/P5/P6, Paimon Rows, whole Query P/W and release acceptance remain incomplete.
  No P4 branch tests are counted here. #749 was Draft at record preparation;
  GitHub records subsequent review and publication actions.

## P4 prerequisite follow-up — 2026-10-26

- [#766](https://github.com/prisena/prisena/pull/766) implements the separately
  prepaid Query result owner, exact Task Arc borrow and settlement unwind order.
  Its 72 focused lifecycle/funding/source tests and affected strict checks pass;
  the integration retains the same four Rust files. Broader current-base and
  native Query qualification remain required before publication is complete.
- [#767](https://github.com/prisena/prisena/pull/767) implements the finite
  partition BinaryRow/path protocol with 108 real Java observations (104 inside
  its finite profile and four deliberately refused DATE cases), plus two actual
  Java path refusals. Its original isolated 67/84 leaf suites pass; the later
  append composition below has its own expanded tests and source evidence.
- The new shell-free `append::plan_append` consumes the exact selected Schema
  and every selected base+delta entry, then reconciles internally. It produces
  a finite relative-member recipe or an explicit metadata-only row refusal.
  Partition measurement/rendering shares the original parser and sizes all
  recipe vectors/paths and cumulative work before their constructors. It
  neither opens sources nor adopts a native provider or production P/W policy.
- New [official Java append reference fixtures](../test-data/paimon-append-read-v1/README.md)
  contain 28 whole table files and six real official batch-reader observations:
  two schema-only empty cases, unpartitioned Snapshot1/2 with 6/11 rows and
  partitioned Snapshot1/2 with 3/6 rows. Actual non-contiguous field IDs/order,
  escaped paths, duplicate/null values, signed extrema, complete active file
  identities and physical Parquet footer evidence are preserved. An empty
  official commit created no Snapshot; no committed-empty fixture is invented.
- This composition passes 78 no-default and 96 metadata-Zstd leaf tests,
  both strict all-target Clippy modes and formatting, with no ignored tests.
  The exact six-source and five-log hash record is
  `/private/tmp/prisena-paimon-append-leaf.BlW7sa/final-b4ubb9_6/final-verification.json`
  (`e0495ab5de560430871185cde3875c9571eb0a1fd5e0b55afd146975fe727d22`).
  The small leaf build and independent Java checks grant no C/ABI, native
  source, whole Query P/W or row qualification. The separate native Arrow
  forwarding and held-source modules are still work in progress, outside this
  component's source/test claims.

The refreshed P3/main integration at `2af3261e` contains the new Host descriptor
and scratch ownership. Its separate verification is in progress; the earlier
`aa5f78ce` native record is not relabelled as verification of that integration.
P4 actual append Preview/Query, P5 primary-key merge/sequence/delete/DV/evolution
and P6 combined/final acceptance remain required.

### P4 finite append Query implementation checkpoint

The native append reader and Query wiring are implemented in a separate P4
slice, with original-Open held members, exact Task/pool P/W, field-ID mapping,
manifest partition constants, real scans and Required final fences. Its
[component guide](../plugins/formats/paimon/native/README.md) states finite
ceilings, ownership, completed component/actual Host tests and remaining gates.
The expanded [component verification](research/paimon-append-query-component-verification-20261026.md)
passes 56/57 native tests, 51 selected Worker tests (8 explicit ignores), scoped
source-constructor requested-Layout and actual FD/failure/retirement checks.
The 9 semantic Query cases remain included. That component checkpoint alone
does not qualify a spawned Worker or native GUI. The later exact `ed2a1203`
[append Query native record](research/paimon-append-query-native-acceptance-20261027.md)
passes ten actual spawned checks and paired native Open/Query, source refusal,
cancellation/recovery, FD retirement and Quit during execution. Its source/C/ABI/
Host/Worker binding is explicit; release distribution remains unverified. These
scoped measurements are not whole-process/RSS or universal fixture-peak claims.
Preview and all P5 PK/sequence/delete/DV/evolution work remain required.

## P5 oracle prerequisite — 2026-10-26

The new [official Java PK reference oracle](../test-data/paimon-pk-oracle-v1/README.md)
and its [record](research/paimon-pk-reference-oracle-20261026.md) are prepared as
an isolated source slice above the append prerequisite #768. They record actual
official2.1 reads of eight existing PK Parquets/14 physical rows, two original
Bitmap32 DV frames and32 sort/merge cases with literal inputs, engine/options
and actual outputs. All77 original table files remain byte-identical.

The current nonblocking-input runner has fresh source-fenced canonical and
five-variable poison replays matching the frozen JSON byte-for-byte; all nine
JARs,14 loaded API resources and48 exact source blobs are checked. Fifteen
refusals preserve inputs/sentinels and existing output. FIFO preflight now
refuses immediately without child/FD leaks. Earlier observer/compiler-env
replays and independent RED findings remain historical evidence, distinct from
the current source. Source facts, actual JAR
observations, derived retract projections and the proposed finite-profile
`UnsupportedAmbiguousEqualSequence` annotation remain explicitly distinct.
DV associations are read from official Snapshot/index-manifest APIs, not copied
from the previous metadata-oracle summary. Current Bitmap32's true stored span
includes its4-byte prefix and4-byte CRC beyond the declared length.

This source slice changes no checked INT8 reader, lock/dependency, ABI, native
implementation, Query capability or original P/W policy. It runs no Cargo or
native acceptance. The oracle is a prerequisite, not P5 application behavior;
bounded MOR, required DV application, admitted schema evolution, all original
source/payment/fence gates and P6 combined acceptance remain incomplete.

## P5 checked INT8 helper prerequisite — 2026-10-26

[ADR-0223](decisions/0223-admit-explicit-flat-signed-int8-range-reading.md)
selects the source-neutral named
`RangePreparedParquet::reader_with_flat_signed_int8` method. It adds only flat
physical INT32 with explicit signed `INTEGER(8,true)` and validates every PLAIN
value and dictionary entry before Arrow Int8 narrowing, including unused
entries. Legacy-only, nested INT8, unsigned8 and signed16 remain refused.
Ordinary range, captured-owned and borrowed readers keep their original types;
all numeric/source/working limits and the dependency graph remain unchanged.

The 16 behavior tests call the public method, including all eight original
Java-observed PK files/14 physical rows and fresh scans of all five columns.
An external-crate doctest checks availability from the ordinary non-test
library. Public-source verification is recorded separately in
`/tmp/prisena-paimon-p5-int8-public-validation-20261026/summary.json`.
The earlier private prototype at `42e2d8f0` and its summary SHA-256
`065bff5d68d48accbc1eca99b0312d23cd1976eb4a51029c8be987808955d74f`
remain predecessor evidence, not public-method or native qualification.

This component supplies no native 66-column PK mapping, merge/sequence/row-kind
semantics, delete/DV application, admitted evolution, original native P/W total
or closed-Worker/native acceptance. P4/P5/P6 remain required.

## P5 pure deduplicate protocol prerequisite — 2026-10-27

The shell-free `merge` component selects logical winner indices from complete,
caller-admitted borrowed versions with one non-null signed INT32 key and bounded
BOOLEAN/INT/BIGINT/STRING values. It preserves signed internal sequence and all
four hidden RowKinds; an optional single non-null BIGINT user sequence precedes
internal sequence, with direction applying only to the user field. Default
deduplicate and explicit ignore-delete are admitted. Maximum-rank unequal add
ties refuse, matching the official observer's order/engine-dependent physical
winners; equivalent adds have no unique physical representative. Snapshot
ordering, compound/other keys, unsupported user sequences, partial update,
aggregate and first-row remain unsupported.

A pure requested-storage quote precedes caller allocation of three index
buffers. The core uses no heap and a fallible bounded sort; every STRING
comparison is charged before equality. Independent limits narrow rows, columns,
logical bytes, requested Layout and cumulative work. Failure/interruption leaves
output unchanged, and the final bounded copy follows the last checkpoint.
Input construction and native original P/W remain caller-owned obligations.
The [leaf guide](../crates/prisena-paimon/README.md#pure-pk-deduplicate-prerequisite)
owns the exact API/profile and its exclusions.

All 32 literal official sort observations and eight actual PK reader cases are
used as protocol oracles. DV cases project input with the independently observed
mask; a separate negative case exposes the row resurrected without that mask.
This is not a DV parser, native reader or source-completeness qualification.
Filtering and LIMIT must occur after complete global merge. Supplied-row counts
remain distinct from Snapshot declarations and measured logical populations.

The 21 new merge tests pass in full leaf suites of 99 without default features
and 117 with `metadata-zstd`, with no ignored tests. Both warnings-denied
all-target Clippy modes and formatting pass. Source-fenced logs and the initial
behavioral RED are retained under
`/tmp/prisena-paimon-p5-merge-validation-20261026/`; they bind only the pure leaf
units. The 152 protected helper/decision/fixture/manifest/lock files and all 718
external lock records remain unchanged.

This prerequisite does not change the checked INT8 helper, dependencies, SDK,
native plugin, Query capabilities, fixture bytes or source authority. P5 native
MOR/sequence/delete, required DV application, admitted schema evolution, original
P/W and closed-Worker/native gates, plus P4/P6 acceptance, remain incomplete.


## P5 Bitmap32 prefix prerequisite — 2026-10-27

A separate pure-leaf follow-up adds `inspect_bitmap32_prefix` for the caller-held
eight-byte length/magic prefix. It confirms Bitmap32 before deriving length+8;
full `admit` shares that geometry and remains the sole checked-view constructor.
The scalar result grants no CRC, physical-row, source or native authority.
No-default 127/metadata-zstd 145 units and both strict modes pass; actual
source/artifact bindings and unchanged original inputs are recorded in the
[prefix verification record](research/paimon-bitmap32-prefix-geometry-20261027.md).
Open DV association, actual EOF masking, original Query funding and native
acceptance remain separate P5 work. This prerequisite activates no rows.


## P5 selected-DV association prerequisite — 2026-10-27

A pure borrowed association now distinguishes complete/absent/uncaptured roles,
checks the finite seven-option profile and ADD-only lifecycle identities, binds
unique ranges to original active entries, and checks conditional Bitmap32
coverage. Active DV Level 0 refuses according to the verified default batch
visibility rule; no implicit merge-on-read is enabled. It owns no source or
second PK recipe. Both pure feature suites 143/162 and both strict modes pass;
the [verification record](research/paimon-dv-association-verification-20261027.md)
keeps actual bindings, the first strict failure/static quote repair and fixed
source identities separate. Native source/DV masking, actual EOF and original
funding/aliases remain incomplete. This prerequisite activates no rows.


## P5 pure conditional PK recipe prerequisite — 2026-10-27

The pure `pk::plan_primary_key` recipe composes complete base+delta
reconciliation, the selected field/key profile, bounded partition paths and
conditional DV association. It retains one recipe with bounded owned containers
and borrowed original declarations. The five-option MOR base and exact
seven-option DV branch remain distinct; original-file field-ID compatibility,
physical validation, partition merge groups and user-sequence values belong to
later reader integration. The [leaf guide](../crates/prisena-paimon/README.md#pure-conditional-pk-recipe-prerequisite)
owns the exact API, limits, error and original-payment obligations.

A genuinely absent Snapshot has explicit `snapshot_id=None`, the real Schema
and zero files only after complete absent-role checks. A captured empty Snapshot,
net-zero active manifests, complete empty index manifests and empty DV payloads
retain their separate meanings. Conditional DV geometry supplies no body, source
or measured-row admission. The independent pure #806 cohort passed 163 no-default and 183 `metadata-zstd`
units and both all-target strict modes; its
[verification record](research/paimon-pk-recipe-verification-20261027.md) binds
that source/artifact cohort and retained post-audit. The predecessor frozen PK
validation tree separately passed 163 no-default and 183 metadata-zstd leaf
units plus both all-target Clippy modes. Those leaf component results and the
private Native89/Worker24 results do not qualify this changed normal-entry cohort.

This component changes no native routing or PK capability. Source/FD ownership,
actual DV masking and EOF, original P/W/aliases, closed Worker/native Query and
P5/P6 acceptance remain separate required work.

## P5 normal-entry finite PK Query source — 2026-10-27

Normal `create()` now chooses append or PK from the captured selected Schema.
There is no test selector in that route and a rejected PK profile never falls
back to append. Finite MOR includes typed partition groups, one BIGINT user
sequence and the admitted field-ID mappings. Standard DV remains narrower:
unpartitioned, internal-sequence, same-original-Schema and no active L0.
The [native guide](../plugins/formats/paimon/native/README.md#finite-primary-key-query-source)
owns exact limits, original P/W and source/alias/final-fence obligations.

The [production record](research/paimon-production-pk-query-verification-20261027.md)
retains the `f3260699` source inventory as a historical checkpoint and adds the
[current shared-source integration](research/paimon-production-pk-query-verification-20261027.md#current-shared-source-integration--2026-10-27).
The current main integration preserves those shared interfaces and checks the
ordinary Query Job witness before native binding; Local Preview explicitly
uses None with its actual local context. The [latest layered results](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
compose14 Rust gates, current wire checks and ordinary2 Paimon/7 shared confined
checks without relabelling earlier `171b9dab`, private or append results.
The five-Function ordinary declaration selects `paimon.preview.v1` with the
finite512 MiB/K1/thread1/partition1/batch256 operational profile. The
[4719 finite native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
closes its named payment/backend, paired App/native and lifecycle gates for the
listed local P4/P5/P6 scope. ADR-0206 remains Proposed as a historical mechanism
record; its status/body are unchanged. This finite completion does not promote
Paimon to the default product or qualify unlisted profiles/release distribution.

## Held data-file footer pages — 2026-10-28

`paimon.physical` (ADR-0233; [table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
S5) draws a held data file's Parquet footer through the shared footer leaf:
the data file, its physical schema, its Row Groups, each Row Group with its
Column Chunks, and each Column Chunk. Only files the Open's append or PK
admission holds are linked, from their page under Data files; a metadata-only
table has none. The LiveRead shares the Preview's 512 MiB/K1 local profile,
admits its own P on the actual Task and reads only footer Metadata of the
selected member. It grants no row, provider, path or profile authority.

The [footer ledger](../plugins/formats/paimon/native/FOOTER_INSPECTION.md)
owns its request, funding, refusals and checks. Rust, Host, conformance and
spawned confined checks pass on a branch-built `paimon-development` Worker.
Native acceptance is outstanding; the 4719 record does not cover this Function.

## SQL metadata tables — 2026-10-28

S6b of the [table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
(ADR-0234) registers four tables beside `data` when the Open admits append or
PK rows:

| Table | One row per | Columns |
| --- | --- | --- |
| `snapshots` | the selected Snapshot (none before the first commit) | ids, version, commit kind, user, identifier and time, next row ID, watermark, the three manifest lists and the index manifest |
| `schemas` | captured schema, the selected one first | ids, version, field, partition-key, primary-key and option counts, comment, schema time |
| `manifests` | manifest-list record, in the Manifests page's order | list role, file name, declared bytes, added and deleted files, schema ID, whether its body was captured |
| `files` | active data-file declaration, in the Data files page's order | manifest entry ordinal, kind, file name, bucket, level, schema ID, declared records (`NULL` for Paimon's −1), declared bytes, sequence bounds, creation time, declared delete records |

- **Sources.** Rows are read from the retained inspection, with no source
  read. Record totals stay out (D2). Partition values are not columns: the
  static column lists cannot follow each table's partition keys.
- **Retention.** Open states the tables in `query_tables`. Paimon keeps its
  overview in the Session, so these names are retained, and the overview
  audit now counts them exactly; a database catalog is still refused.
- **Funding.** The Query's P is exact, so the binder adds the tables' bill to
  it: each provider and schema, four full scans of each table at the Query's
  batch size (`metadata_scan_bytes`), the value owner that joins their
  schemas to `data`'s, and a guard wrapper that returns it. A statement that
  needs more than that P holds refuses the scan.
- **Checks.** Rust, Host and spawned confined checks pass on a branch-built
  `paimon-development` Worker. Native acceptance is outstanding; the 4719
  record predates the tables.

## Data-file Preview and row annotations — 2026-10-29

S6e of the [table Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
(D16) brings an append table's data files into its rows.

- **Whole table.** Every Preview row of an append table names its data file
  (`dataFile`), whose page each target opens. The scan reads the bound files
  in order and refuses a file whose rows differ from its declared count
  before the next one, and the Preview reads to EOF before encoding. A row's
  file therefore follows from the declared counts. If a file declares none,
  or the counts do not add up to the rows read, the annotation is left out.
- **One file.** Each held append file's page holds "Rows of this data file"
  and offers "Preview data" first among its actions. The request names the
  file by its manifest entry ordinal (`{ "entry": n }`). Required
  verification still covers the whole recipe; the scan then reads that file
  alone. Its rows state the file as their scope, and every row names it.
- **Primary keys.** A merge's rows stay whole-table, with no annotation (D16).
  A file request refuses (`paimonPreviewFileUnavailable`), and no PK file
  page offers rows.
- **Funding.** The facts are built in the Preview's original P before the
  source runs, with each kept row's value at the largest entry. The encoding
  W quoted before the source therefore covers the values settled after it.
  The worst-case requested-layout witness counts them and still fits the
  512 MiB profile.
- **Checks.** Rust, Host on the four-file partitioned corpus, the spawned
  confined Query gate (now reading each file's rows) on a branch-built
  `paimon-development` Worker, Bun and the Browser Mock recording. Native
  acceptance is outstanding; the 4719 record predates this.

## Plugin guide development checkpoints

This checkpoint preserves the source and acceptance notes from the shared plugin guide. Dated records describe their named revisions and cohorts.

The `paimon-development.json` configuration selects the intermediate `paimon`
declaration. Its retained `paimon.page` Function serves section/member/field
windows; requests come from the engine-free `prisena-plugin-paimon-wire` crate.
Finite append and the implemented normal-entry PK classifier use the existing
`paimon.query` EngineExecution declaration and held-member source path. The
ordinary Preview declaration exposes `paimon.preview` as the fifth Function
and selects `paimon.preview.v1` with 512 MiB/K1, thread 1, partition 1 and
batch 256. For an append table, its rows name their data files and each held
file's page reads that file alone (`{ "entry": n }`); a primary-key merge
stays whole-table (S6e). The sixth, `paimon.physical`, shares that profile: a held data
file's Parquet footer pages through the shared footer leaf (ADR-0233), with
its funding in the [footer ledger](../plugins/formats/paimon/native/FOOTER_INSPECTION.md).
No frontend module is introduced. Unsupported row profiles retain
inspectable metadata and refuse row execution. The [adapter guide](../plugins/formats/paimon/native/README.md)
states limits and component/actual Host evidence. The
[exact `ed2a1203` native record](research/paimon-append-query-native-acceptance-20261027.md)
passes confined Worker and paired native Query for this finite profile, including
source refusal, cancellation/recovery and FD/shutdown cleanup. The normal PK
route has a [current shared-source integration record](research/paimon-production-pk-query-verification-20261027.md#current-shared-source-integration--2026-10-27):
the latest [verification](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
composes14 Rust gates at `78af00ae`/`ade0edb7`, current wire checks and a fresh
ordinary Worker with2 Paimon/7 shared confined checks. The later
[4719 finite native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
closes the listed Preview/Query/profile and lifecycle scope. The changed route is not covered by
the append acceptance or by private Native89/Worker24 components. Its
MOR partition/user-sequence/field-ID subset and narrower unpartitioned,
internal-sequence, same-Schema DV subset are owned by the adapter guide.
Shared #798/#802 sources and the Paimon caller updates are integrated in the
current main integration. Paimon converts its existing payloads to the shared carrier,
keeps the optional QueryCatalog absent and rejects unaudited populated catalogs,
and calls `bind_current_source` before Query binding. The ordinary Query caller checks its borrowed actual Job witness before
Session/source binding, while Local Preview explicitly supplies no Query
witness to the shared funded binder. This source integration adds no Paimon
catalog. Its Rust/ordinary-child and finite paired-native results are recorded
separately, without inferring process/RSS or other-profile qualification.
The [Paimon plan](PAIMON_PLUGIN_PLAN.md) tracks admitted profiles, source-bound
acceptance and remaining limits.
