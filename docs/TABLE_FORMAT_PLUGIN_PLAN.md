# Delta Lake and Iceberg plugin migration

Approved on 2026-10-22: complete local read-only development plugins through
incremental PRs, merging each after verification and independent review.
[ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)
owns scope; [PLUGINS.md](PLUGINS.md) owns the current plugin contracts.

## Outcome and boundaries

Deliver local Delta Lake and Iceberg inspection, bounded Preview and read-only
SQL through the existing Inspection Document and Query/Run path. Preserve the
default Parquet selection. Remote stores, catalogs, Generate and product
promotion are deferred by the owner's explicit scope choice. The completed
ORC/Avro work remains recorded in [its own ledger](FORMAT_REINTRODUCTION_PLAN.md).

The archive `archive/v1-formats-20260926` supplies algorithms and regression
cases, not adapters to restore wholesale. Inventory and classify every local
historical feature during P1; carry supported behavior forward or state its
exact restriction. A metadata-only slice is intermediate delivery, not
completion of this migration.

## PR sequence

Start each dependent slice from verified merged `main`. Split stages further
when a dependency, authority change or decoder warrants separate review.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope decision, this plan and current-document routing | Facts, links, immutable ADR bodies, independent review, diff check | Merged [#693](https://github.com/prisena/prisena/pull/693) |
| P1 | Independent exact-cohort dependency and semantic probes for both formats; historical local feature inventory | Locked tests and strict Clippy; DF55.1/Arrow59.3 graph; real snapshot/deletion/mapping tests; rejected capabilities recorded; application manifests unchanged | Merged [#694](https://github.com/prisena/prisena/pull/694) |
| P2 | Generic directory recognition, bounded descriptor-relative member discovery, truthful table summary and confined source-access proof | Generated contracts; no-follow/traversal/FIFO/overflow/cancellation tests; real spawned confined Worker; all affected automated gates and native smoke | P2a affected native smoke verified in [#695](https://github.com/prisena/prisena/pull/695); remaining slices below |
| P3 | Delta bounded log/checkpoint capture, immutable Version evidence, metadata-only generic plugin and development selection | Replay/extent/path/budget/source-change tests; paged Documents and real recordings; native Open/navigation | Planned |
| P4 | Delta snapshot-correct Preview and Query, admitted local detail capabilities | Add/Remove, checkpoints, deletion vectors, mapping, partitions/schema evolution, fresh scans, SQL guard, exact Results/Plan/Profile, cancellation and revision fences; native smoke | Planned |
| P5 | Iceberg bounded metadata/manifest capture, immutable Snapshot evidence, metadata-only generic plugin and selection | Snapshot/schema/spec IDs, manifests/entries/statuses, metrics/deletes/path/budget tests; real recordings and native Open/navigation | Planned |
| P6 | Iceberg snapshot-correct Preview and Query | Position/equality deletes and sequence rules, field IDs/schema evolution, partitions, repeated scans; exact Results/Plan/Profile, SQL guard, cancellation/revision fences; native smoke | Planned |
| P7 | Complete format-owned structure/detail presentation and local feature reconciliation | Each historical local feature classified and tested or explicitly limited; all appearance modes and 400×270; no invented evidence or format branches in shared UI | Planned |
| P8 | Combined selection, full acceptance and documentation closeout | All automated selections; confined/native workflow at recorded commits; Parquet regression; clean diff and explicit remaining limits | Planned |

## P1 questions and evidence

P2 is split into reviewable prerequisite slices: P2a source-lifetime read-only
extensions and bounded member discovery; P2b declarative directory recognition;
P2c truthful optional file summary; P2d explicit metadata-file/root selection.
P2a's security contract is [ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md).
No table plugin is advertised until its required slices pass.

- Archived Delta uses a DF54 provider and an older kernel. Investigate an
  exact published DF55-compatible successor first, with caller-owned,
  mutation-denying storage and snapshot-aware scans. Exercise JSON replay,
  Remove/Add, V1/multipart/V2 checkpoints, DV paths and malformed vectors,
  logical/physical mapping, partition/stat pruning and additive evolution.
  Inventory the historical CDF leaf and local child-file detail separately;
  inspection must distinguish current rows, historical metadata and CDF.
- Archived Iceberg uses an immutable DF54 upstream route. Probe a current
  exact source/provider against the application cohort. Exercise static
  metadata selection, manifest lists/entries, v1/v2, position/equality deletes,
  sequence applicability, field IDs and evolution; classify v3/Puffin/DV,
  non-Parquet data and encryption explicitly before claiming support.
- Compare complete bounded logical results with independent official-reader
  fixtures/oracles where available. A `MemTable` roundtrip or a plain Parquet
  `ListingTable` proves neither format's snapshot semantics.
- New fixtures need deterministic tracked generators or immutable upstream
  provenance and small bounded copies. Preserve canonical Parquet data and
  existing historical reports. Keep spike locks/targets separate.

## Source, evidence and implementation seams

Current authority already represents `TableRoot` / `TableRootWithMetadata` and
the runtime opens known relative members below a delivered directory FD. It
does not yet offer bounded member listing or directory-marker recognition;
current file suffix/magic rules cannot be relabeled as directory recognition.
Iceberg may accept explicit metadata selection; directory selection must
resolve a unique authoritative metadata candidate or fail with an actionable
ambiguity error. Never infer authoritative latest metadata from an arbitrary
lexicographic filename or directory timestamp.

Prove member opening/listing in a spawned Seatbelt-confined Worker, including
renamed roots, symlinked intermediates, escapes, special files and concurrent
replacement. Do not broaden the profile to all files to make a probe pass.
Retain the exact member descriptor/witness for admitted evidence; whole-table
Revision checks need positive and negative metadata observations and selected
Version/Snapshot identity, not directory mtime alone. Bound before allocation,
collection and decompression, with cancellation and deadlines throughout.

The current Overview requires a numeric file size and the UI labels it as
such. P2 must represent a directory target honestly with a generic summary
contract, updating Rust-generated wire types and consumers together. Tables
can state measured captured-metadata bytes and declared active-data bytes as
separate, provenance-bearing facts; neither is a fabricated single-file size.

Each table leaf owns its format semantics. Each adapter owns its Document,
Session and provider handoff through `prisena-plugin-sdk`; no second executor
or Run renderer is needed. The Worker graph gate currently forbids depending
on another declared format's leaf. Review any narrow table-container reuse
(for example checked Avro manifests) explicitly, retaining plugin-crate and
Host engine isolation. Do not bypass that gate with hidden duplicate decoders.

Open admits a complete capture within stated source, decoded, retained,
entry-count, depth, string and deadline bounds, or fails. Retained projections
perform no I/O. Paged deferred Documents and lazy Outline listings use current
generic limits. Preview stops incrementally at row/cell/payload limits; Query
reserves working memory, uses fresh source-backed scans, drains readers and
checks the frozen Revision before publishing. Feature/protocol refusal must
remain distinguishable from source changes, cancellation and budget refusal.

## Verification and merge discipline

Every implementation PR follows the [repository matrix](../AGENTS.md#verification-matrix)
and [native checklist](LOCAL_ACCEPTANCE.md), with exact commands/results,
tested source commit and limitations. The repository has no CI: an empty check
list proves nothing. Run format, locked workspace unit tests and strict
Clippy; Bun tests/build; generated wire/plugin/mark checks; import/selection
and engine-free Host/Worker gates as affected. Recheck the inventoried ORC/Avro
source gates if their handoffs change.

Changes to Host/runtime/protocol additionally run ignored spawned-Worker unit
tests and native GUI acceptance. Real Worker recordings support Browser Mock
visual checks only. Check light/dark/system, minimum window, source mutation,
Open Latest, read-only SQL refusal, held-Query cancel/recovery, Session close
and Worker loss/retry. Record exact expected fixture rows and aggregates.

Read the complete diff and obtain an independent review. Resolve actionable
findings, then merge using the verified head SHA and confirm resulting main
before starting a dependent slice. Never merge an unverified implementation
or mark this goal complete while a required native gate remains outstanding.

## Execution ledger

- P0 began from clean `main` at `0af5bbfc` on 2026-10-22. No open PR targets
  this work. The owner explicitly selected local read-only development scope
  and authorized sequential merges after verification and review.
- Initial source audit found the P2 recognition/listing/Overview gaps above.
  Historical Delta and Iceberg engine cohorts are incompatible with today's
  application. Candidate upstream compatibility is still a probe requirement,
  not an admitted application dependency. No implementation or new native
  acceptance is claimed by P0.
- P0 merged as `826892e0` in [#693](https://github.com/prisena/prisena/pull/693).
  Local links and diff checks passed; ADR-0155's original body was compared
  byte-for-byte. Independent review found missing decision-index routes,
  corrected before merge. P1 starts from this verified main commit.
- A disposable forked-process mechanism probe on 2026-10-22 applied the exact
  current local Worker Seatbelt profile, without source extensions. Delivered
  file `pread`, directory `fstat` and both Python and libc descriptor-based
  listing succeeded. Direct and nested member `openat` failed with `EPERM`;
  no-follow symlink opening failed with `ELOOP`. Unrelated path reads remained
  denied and the separate allowed scratch control succeeded. This identifies
  a P2 containment prerequisite; it is not Host/Worker or native acceptance.
- P1 adds isolated [Delta](../spikes/delta-plugin-reintroduction/README.md) and
  [Iceberg](../spikes/iceberg-plugin-reintroduction/README.md) probes. Delta
  uses published `deltalake`/core 1.1.2 and published kernel packages, without
  Git dependencies. Iceberg uses the official integration's new
  `apache/datafusion-iceberg` repository at immutable `b641e5eb`, with its
  matching official core at `5b82ab99`. This is compatibility evidence only;
  application adoption and any Rust-floor change require a dependency ADR.
- Both independent locks preserve DataFusion 55.1.0 / Arrow and Parquet
  59.3.0. Standalone checkers verify Delta's 47 shared package identities and
  three exact new protobuf helpers, and Iceberg's 46 engine packages plus its
  two immutable Git identities. Application `Cargo.toml` and `Cargo.lock`
  remain byte-identical to P0's merged revision.
- Delta's 13 locked tests pass: real Remove/Add/DV rows and `COUNT(*) = 8`,
  name/id/nested mapping, schema evolution, partition/stat pruning, V1 and
  V2/sidecar checkpoints, protocol/catalog/foreign-DV refusals and write
  denial. Its 66 immutable fixture payloads total 133,757 bytes, with complete
  file-set, length/hash and no-symlink checks. Independent physical decoding
  established V1's exact values `[0,0,1,2,3,4,5,6,7,8,9]`; the provider returns
  that complete vector (11 rows, sum 45). The V2 fixture returns sum 990.
- Iceberg's seven locked tests pass: v1/v2, explicit historical and empty
  Snapshots, field-ID rename, position/equality deletes, projection/filter/limit
  and partition evolution with sequence/partition association. The generated
  deletion fixture returns exactly `(1,east)` and `(4,west)` through a
  caller-filled frozen storage inventory. Unknown reads, every mutation
  method and deserialized authority fail; no default backend participates.
- Independent review found incomplete Delta fixture-set validation and
  post-read fixture bounds, corrected before merge. The complete selected
  inputs and shared engine identities are now checked. Historical local
  feature inventories explicitly retain CDF/detail and broader malformed-input
  work for P4/P7. These probes establish neither application source/budget
  enforcement nor a confined Worker, generic UI or independent-oracle pass.
- P1 final verification passes for both independent workspaces: rustfmt,
  locked tests (20 total), all-target warnings-denied Clippy, cohort checkers,
  local links and diff checks. Independent review confirms the corrected
  complete fixture inputs and evidence claims, with no remaining actionable
  findings. macOS emitted the existing large-test-binary compact-unwind linker
  notice; Delta also reports a transitive `proc-macro-error2` future
  incompatibility. Both linked test suites execute successfully. Neither
  notice is suppressed or treated as native acceptance.
- P1 merged as `e6b6a681` in [#694](https://github.com/prisena/prisena/pull/694).
  P2a starts from that verified main revision.
- A second disposable confined-process probe on 2026-10-22 issued the exact
  read-only source-root extension of ADR-0189. Member/nested reads and listing
  succeeded only after consumption; raw write/create/truncate/rename/delete
  and outside-root reads were denied. Final release denied new member opens;
  previously opened descriptors still supported `pread`. The scratch control,
  unchanged-source audit, child timeout/output bounds and reaping passed.
  This is mechanism evidence only, not production source-decode, supervision
  or native GUI acceptance.
- P2a adds ADR-0189's coupled Host grant preparation, source-lifetime read-only
  extension, redacted native protobuf and complete bounded member discovery.
  The ordinary runtime suite passes 133 tests (five ignored), including eight
  new boundary/failure regressions; core/contract/Host targeted suites pass
  214/46/68 tests. Workspace tests pass 1,104 tests, with 24 ignored.
- The ignored production runtime mechanism proof passes 37 checks in a real
  re-executed confined child. It uses the production descriptor inbox/source
  decoder, independent Rust directory listing and member helpers; its parent
  issues fixture tokens directly, so it proves neither Host startup/admission
  nor table semantics. Checkpoints, capacity limits, missing-versus-denied,
  FIFO/symlink/traversal, raw OS write/outside denial, overlapping grants,
  explicit release and final Drop are covered. In the post-issue moved-root
  case, source installation succeeds and member opening returns
  `SourceChanged`; replacement bytes are never delivered.
- Frontend build, 11 selected-bundle flavors, 2,367 Bun tests, plugin/mark
  generation and engine-free Host graph checks pass. The first sandboxed Bun
  run could not reach the existing Icon Composer `actool` service; rerunning
  with native test access passes the full suite. Application dependencies and
  the root lock remain unchanged. Final Rust/Worker/native gates remain
  pending until recorded below.
- P2a final automated checks pass: workspace rustfmt and warnings-denied
  all-target Clippy, regenerated/current 96 wire schemas and both generated
  TypeScript outputs, all Worker feature/library/catalog combinations, and a
  fresh default Worker build. All six ignored spawned-Worker tests pass under
  real confinement, covering Open/Preview/Query, Generate, timings/diagnostics,
  Worker loss/retry, shutdown and cleanup. The final runtime rerun passes
  133 ordinary tests plus the 37-check confined proof. Native GUI regression
  remains pending. Existing macOS compact-unwind linker notices are retained.
  The sandboxed Worker gate was blocked only by its existing Generate token
  issuer; the complete rerun with native access passed. A permission-literal
  Clippy finding in the new test was corrected before the final pass.
- P2a implementation is `bf6ae6c4`, published in draft
  [#695](https://github.com/prisena/prisena/pull/695). A clean standard
  `bun run app:build --debug` produced a paired debug Host / optimized Worker
  bundle from that commit. All six spawned tests also pass against the actual
  bundled Worker, and the optimized runtime mechanism proof passes all
  37 checks. These strengthen backend evidence; they do not replace GUI
  acceptance. The computer-use tool reports the Mac locked and unable to
  unlock automatically, so GUI regression and merge remain pending the owner's
  manual unlock. Independent P2b–d preparation continues in a separate managed
  worktree from verified P1 main, keeping the P2a acceptance source clean.

- P2a native source/runtime smoke completed on 2026-10-22 after manual unlock,
  using the paired app built from `bf6ae6c4` (Host/Worker hashes and actual startup
  build `812d712eb4f20b37` recorded). [The native record](research/table-source-native-acceptance-20261022.md)
  covers real Open/Preview/structure/Bytes, exact Query Results/Plan/Profile,
  read-only refusal, cancel/recovery, source-change fences and fresh Open Latest,
  Worker epoch loss/Retry/Reopen, Generate/output Open/cancel and FD/quit cleanup.
  The first unsuccessful Generate-cancel attempt is distinguished from the later
  canceled unpublished task. Retained Bytes are distinguished from a newly
  refused unheld window. No full historical GUI matrix or table-plugin support
  is claimed. Minimum native size was not achieved; P2a has no visual change
  and P7 keeps the real formats' minimum-window gate. This closes #695's
  affected native gate; final evidence review and exact-head merge follow.
