# Format Plugin production migration

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

> [!WARNING]
> **Archived and superseded on 2026-09-16 by
> [ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md).**
> Do not follow this cohort/cutover sequence for new work. Current
> [composition](FORMAT_PLUGIN_COMPOSITION.md) uses independent complete Parquet
> plugin packages plus the selected aggregate development Worker, with no
> Compatibility/Selected Worker cohorts, per-format product cutovers or static
> fallback. That single Application Worker Cutover landed on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322): `compatibility-all`,
> `selected-worker`, both cohorts and `embeddedMigration` no longer exist in
> the source tree. The body remains only as historical planning and evidence
> for the foundations implemented by the previous chain.

Historical status: accepted implementation handoff for [Decide the migration sequence and
supersede static format composition for implementation
handoff](https://github.com/prisena/prisena/issues/252). ADR-0138 records the
staged supersession. All four shared foundations are implemented by #270
through #273; none of the format cutovers described here is implemented yet.

## Destination

The migration is complete when the default macOS development application has:

- one format-neutral host and one frontend bundle;
- only the requested `format × inspect/query/generate` Worker Groups and their
  declared private closure;
- complete local and contained-remote behavior for all eight existing formats;
- one exact startup inventory, Build Receipt and selected-only resource tree;
- no Format Plugin implementation, DataFusion provider, format writer, or
  format helper linked into the host;
- no `embeddedMigration` provider, legacy per-format native command arm, or
  unconditional Generator resource preparation;
- passing native, Silo, correctness, lifecycle and ADR-0137 performance gates.

This remains the local macOS inspection prototype. Completing the migration
does not establish signing, notarization, remote release acceptance, a
third-party SDK, runtime install/uninstall, or an official Apache project.

## Migration cohorts

Two separately built application cohorts coexist in the repository during the
migration:

1. **Compatibility Cohort** — the current all-format static application. It is
   the behavior oracle and source-level rollback point.
2. **Selected Worker Cohort** — the format-neutral host plus only requested
   formats that have completed their worker migration.

A single process never combines the two providers for one format. A format not
yet migrated is unavailable in the Selected Worker Cohort; it cannot silently
fall through to the Compatibility Cohort. The Compatibility Cohort makes no
selective-build claim and remains the existing all-format product/bundle
default until all eight Format Cutovers and final acceptance complete. After
Parquet cuts over, `prisena:dev` is the official opt-in selected-development
path and keeps ADR-0137's Parquet default.

Each format migration lands behind the explicit selected command. Its PR makes
that format available in the Selected Worker Cohort only after its complete
definition of done passes. Other formats remain unchanged in the Compatibility
Cohort. This permits real selected-build measurements early without removing
the existing all-format oracle.

During migration, existing `bun run tauri dev` and `bun run tauri build` remain
the Compatibility Cohort entry points. ADR-0137's `bun run prisena:*` commands
build the Selected Worker Cohort; `--all` means every format migrated at that
revision and prints that exact set. After retirement, the ordinary development
and build entry points delegate to the selected orchestrator and
`--all` means all eight formats.

Rollback is a source/artifact transition followed by restart:

- before merge, keep the worker package out of the selected inventory;
- after a format migration, revert that format's whole migration PR and rebuild
  the exact receipt;
- after Static Composition Retirement, revert the retirement change and rebuild
  the Compatibility Cohort if rollback is required.

There is no runtime fallback, mixed provider, automatic retry into embedded
code, or adoption of an earlier worker handle. Published user output remains
user-owned through every rollback.

## Target module composition

The final Rust dependency direction is:

```text
src-tauri
  -> prisena-core                    format-neutral Workbench host
  -> prisena-format-plugin-host      build receipt, admission, ports, workers
  -> prisena-format-plugin-contract  common startup/operation envelopes
  -> prisena-model                   common lifecycle/value vocabulary

selected worker binary
  -> prisena-format-worker-runtime
  -> selected prisena-<format> adapters
  -> selected query/generator/child/helper closure
```

`prisena-core` keeps its name and owns Workspace, Window-independent Session
records, Open admission, process-wide execution/generation permits, source and
output bindings, candidate claims, Retained Accounts, successful Run
publication and close/shutdown coordination. It must stop importing concrete
format evidence, providers, DataFusion, writers, and helpers.

During migration only, one `compatibility-all` Cargo feature retains the
current concrete composition and per-format command facade for the
Compatibility Cohort. Selected builds disable it. Do not create per-format
legacy features or call this feature a selective implementation. Static
Composition Retirement deletes the feature and its code.

`prisena-format-plugin-contract` expands its exact identity from startup to the
common operation envelope, operation classes, candidate/commit controls,
source/output/accounting ports, cancellation/drain, Session/Run handles and
bounded failure vocabulary. Format-private request and response schemas remain
inside the matching package identity.

`prisena-format-plugin-host` owns multiplexed worker connections, epoch fencing,
local fd and descriptor-relative directory grants, contained-remote range/list
brokering, reservations/settlement, output transactions, helper supervision,
candidate audit/commit/abort and Build Receipt verification.

A new `prisena-format-worker-runtime` hides common framing, request scheduling,
source clients, accounting, candidate storage, Query Runtime ownership,
Generator tasks and shutdown from format adapters. A selected worker binary has
optional build-group dependencies and registers only adapters selected by the
Format Build Plan. One selected binary is the default; grouping may change
without changing format identity.

Existing `prisena-parquet`, `prisena-orc`, `prisena-avro`, `prisena-csv`,
`prisena-paimon`, `prisena-iceberg`, `prisena-delta` and `prisena-hudi` remain
the format-native implementation modules. They expose worker adapters without
turning their structures into a universal DTO. Table adapters statically own
their admitted file-format children.

`prisena-generator` is split so common TPC-H/specification/lifecycle code is
optional to a selected generate group and every writer dependency lives behind
its owning format adapter. The host retains output authority and publication;
the worker owns row production and writing. ORC and Hudi helpers stay separate
package resources.

The frontend remains one React/CodeMirror build. All eight
`FormatFrontendModule` registrations stay statically bundled, while the
admitted function snapshot decides which routes and actions exist. A generic
source adapter sends an operation key and bounded format-private payload through
the host; strict format decoders remain in their format modules.

## Shared foundation sequence

The four foundation changes land before any Format Cutover.

### 1. Build planning and selected staging

**Implemented by [#270](https://github.com/prisena/prisena/issues/270).**
ADR-0137's command parser, Format Build Plan resolver, cache cohorts,
closed source-input manifest, Build Receipt, selected helper preparation and
atomic active staging now cover host-only, a real non-shipping test worker, and
the unchanged Compatibility Cohort. Each successful preparation also archives
the exact plan/source/receipt and a command, cache, Cargo Fresh, helper,
frontend, wall/CPU/RSS report.

Before Parquet migrates, a default Parquet selected launch reports
`formatNotMigrated` rather than falling back; `--host-only` and the test worker
are the runnable Selected Worker foundation profiles.

Acceptance includes invalid selections, table child closure, generate-only
plans, branch/dirty-source invalidation, same-worktree cache reuse,
cross-worktree rejection, exact selected-only trees and reproducible reports.

### 2. Production operation contract and worker runtime

**Implemented by [#271](https://github.com/prisena/prisena/issues/271).** The
exact common operation identity, multiplexed bounded framing,
operation registry/classes, worker runtime, fd/directory/remote source ports,
output/helper ports, reservation settlement, cancel/drain and shutdown now
form one production-shaped connection primitive.

No format payload becomes a common structure schema. The test adapter exercises
private JSON/schema dispatch, malformed frames, saturation with reserved control
capacity, source revocation and worker epoch failure.

The primitive accepts already-connected control/data sockets. It does not yet
replace `prisena-core` dispatch, launch a production format adapter, or publish
a Session; foundations 3 and 4 own those compositions and lifecycle proofs.

### 3. Format-neutral Workbench and Tauri dispatch

**Implemented by [#272](https://github.com/prisena/prisena/issues/272).**
Concrete format dispatch is excluded from `prisena-core` and `src-tauri` for the
Selected Worker Cohort. The host stores common Session/Run ownership plus opaque
worker handles and bounded private payloads. Tauri exposes generic format
operations; native pickers, menus, Window identity and settings remain host
commands.

The Compatibility Cohort continues using current static behavior through the
one transitional `compatibility-all` feature. Compile-time configuration must
prove the Selected Worker Cohort has no dependency on the legacy composed
kernel.

The landed host registry derives operation class, Window/Opening/Session/
Generation owner, required grants, claims, Session identities and Run
identities natively. Open prepare/commit/abort/release and one strict JSON
transport keep format payloads private to frontend modules. A private Open is
decoded before candidate commit, and a rejected Run payload triggers native
Run release before the decoder error escapes. Local Workspace listing retains
opaque, bounded single-use cursors plus the existing process-wide path-owner
rule: duplicate paths focus their owner and a new path from an occupied Window
opens another Window. Durable settings, Connection metadata and Keychain
handoff remain in the host. Run/Generation release and Window-destruction
retirement are generic host paths; a candidate or Session owner remains
retained until its worker acknowledges abort/release, so a failed RPC is
retryable. The selected dependency gate rejects every format leaf/provider,
DataFusion, Query, Generator, capture, and worker-runtime package and explicitly
formats both included cohort trees.

### 4. Multi-owner candidate and lifecycle proof

**Implemented by [#273](https://github.com/prisena/prisena/issues/273).** The
non-shipping lifecycle worker now passes:

- two active Opens plus a queue across several Windows;
- candidate measurement, host closeout, claim, commit acknowledgement and
  atomic Session publication;
- cancel before/after claim and lost/delayed acknowledgement;
- one Window closing while another retains a Session in the same worker;
- global Query/logical-Preview/Generator arbitration;
- retained Run survival and explicit epoch failure after worker loss;
- output helper crash, cancellation, cleanup and no-replace publication;
- normal application shutdown and forced descendant reap.

Its verified `worker.operation-catalog` artifact is connected through inherited
control/data sockets before startup publishes Ready. Host-minted Session
identities bind committed worker subjects, the process scheduler retains two
Open slots plus the existing execution and Generation gates, and Window/process
shutdown drains accepted work before releasing subjects or reaping the worker
group. Focused tests cover ambiguous commit acknowledgement, closed-owner late
completion, stale epoch rejection and zero host ownership after cleanup. The
test worker is not a shipped format provider and no production format is
available through this proof.

## Format Cutover order

Each format is migrated once, in this order:

| Order | Format | Why it is next |
| ---: | --- | --- |
| 1 | Parquet | Strongest fd/Query prototype and the common physical child for every table-format path |
| 2 | CSV | Smallest second top-level cohort; proves multi-format grouping and a no-substructure format |
| 3 | Avro OCF | Pure Rust Header/Block reader/writer with no external helper; proves another bounded binary format |
| 4 | ORC | Stripe/Stream/Introspect behavior plus the independently packaged C++ Generator helper |
| 5 | Paimon | Existing worker prototype and now-migrated Parquet/ORC/Avro private child implementations |
| 6 | Iceberg | Immutable metadata graph; preserves ADR-0082's first sibling-table ordering |
| 7 | Delta Lake | Log/checkpoint replay, CDF and deletion-vector provider behavior |
| 8 | Hudi | Timeline/File Slice/log semantics and the remaining JVM Generator helper make it the highest-risk cohort |

This preserves ADR-0082's relative Iceberg → Delta → Hudi order. Paimon moves
first among table formats because it has executable worker evidence and supplies
the mixed-child proof.

## Definition of one Format Cutover

One format PR supplies every currently implemented capability for that format;
it does not switch local inspection first and defer existing remote or
generation behavior.

The PR must:

1. map the complete fine Function catalog onto independently selectable
   inspect/query/generate groups and honest private closure;
2. build the adapter only inside the selected worker and prove the host has no
   dependency, symbol, compiler unit or resource for that format;
3. preserve local picker/Explorer Open, complete required capture, exact
   Revision, all native structure routes, Quick Look, Preview/Introspect,
   Open Latest and conditional independent member Open where applicable;
4. preserve contained-remote Open/Query behavior, Credential Generation
   reacquisition, positive/negative observations, revocation, endpoint-stop
   failures and the format's deterministic/Silo matrix;
5. execute Query in the worker with the exact provider, global host permit,
   complete drain, same-execution Plan evidence and bounded Run output;
6. implement the format's Generator group, options, TPC-H rows, helper/writer
   ownership, cancellation/cleanup, complete publication and generated-target
   readback;
7. pass candidate audit/publication, multi-Window/Session use, close, worker
   loss, stale completion and application shutdown tests;
8. register all format-native frontend routes/actions and prove excluded
   functions issue no native operation;
9. activate exactly one worker provider in the Selected Worker Cohort and
   reject the former embedded provider there;
10. pass the isolated and all-format correctness profiles, record build/package
    closure and show the host artifact stays unchanged for a private adapter
    edit.

A table-only selection keeps its private child navigation but does not compile
or advertise standalone child Open. The independent member-Open action appears
only when the matching top-level file-format open function is also selected;
both the unavailable and available combinations are acceptance cases.
Likewise, generate-only selection permits Reveal but not Open generated target.
Generated-target readback is tested in a selection that also includes the
matching inspect group; neither action expands the Build Plan silently.

Parquet and Paimon additionally must pass ADR-0137's three-pair cold/edit
numeric gates before their Format Cutover merges. Every other format records
the same measurements; a regression that makes selection slower than the
Compatibility Cohort returns for owner review even without a predeclared
absolute threshold.

Browser Mock remains presentation evidence. Each cutover requires a freshly
built native macOS debug bundle exercising the real picker or mounted Root,
Open, representative deep route, Preview/Introspect where applicable, Query,
Open Latest/member Open where applicable, Generator, close and restart. A
contained-remote format also requires its existing deterministic remote matrix
and compatible Silo gate. These do not establish signed distribution.

## Per-format parity focus

The shared definition of done is supplemented by:

- **Parquet:** footer/schema/Row Group/Column Chunk/Page capture, Page Detail,
  stored payload, scoped Preview, local fd accounting, remote ranges, exact
  Query and Parquet generation options.
- **CSV:** `csv-standard-v1` Header/contract, all-Utf8 rows, Preview/Query,
  newline/quoting Generator options and explicit absence of Introspect.
- **Avro:** OCF Header/schema/Blocks, retained sample and Block Detail,
  checked-reader terminal behavior, codecs and source-neutral local/remote
  readers.
- **ORC:** schema/Stripes/Columns/Streams, Row Index/Bloom and compression
  chunks, Preview/Introspect, pinned reader identity and C++ helper
  provenance/drain.
- **Paimon:** exact Snapshot/Schema, complete Current Revision, Manifest and
  membership/layout/index/DV evidence, logical Preview, provider inventory,
  Parquet/ORC/Avro children, directory/object closure and native writer.
- **Iceberg:** explicit metadata authority, bound Snapshot/schema/spec/sort,
  manifests/data/delete files, retained values, child routes and exact provider.
- **Delta:** bound Log Version/checkpoint replay, Protocol/Metadata,
  Add/Remove/CDF/tombstone/DV evidence, retained raw and exact provider.
- **Hudi:** completed Instant, table contract, Timeline, partitions/File
  Groups/File Slices, base/log artifacts, pending clean/MOR outcomes and Hudi
  COW Generator helper.

Unsupported source semantics remain typed source evidence. Migration may not
turn them into package failure or silently narrow the existing product claim.

## Final acceptance and Static Composition Retirement

> [!NOTE]
> The retirement described here was performed by
> [#322](https://github.com/prisena/prisena/issues/322) on 2026-09-20 as the
> single Application Worker Cutover of ADR-0144, not through the cohort
> sequence below.

After all eight Format Cutovers, build one `--all` Selected Worker Cohort and
run the complete ADR-0137 matrix plus:

- the complete local eight-format Open/Query/Generator round trip;
- all table child formats and adversarial containment fixtures;
- multi-Window/Open/Query/Generation arbitration and worker-group failure;
- every contained-remote deterministic matrix and compatible Silo lane;
- exact copied bundle resource and shipping-exclusion audit;
- three-pair Parquet and Paimon cold/edit performance cohorts;
- a private edit in each worker group proving no host/frontend compilation.

Static Composition Retirement may merge only when:

- all eight formats have one accepted worker provider and no selected-worker
  `embeddedMigration` entry;
- `src-tauri` and `prisena-core` compile without the eight format leaves,
  `prisena-query`, `prisena-generator`, DataFusion/provider crates, ORC helper or
  Hudi runtime;
- Cargo unit/dependency reports and the selected resource tree contain no
  excluded format or helper;
- all per-format Tauri commands and concrete native evidence imports have been
  replaced by generic dispatch;
- all frontend format operations pass through registered modules and the
  admitted snapshot, while the single bundle and native decoders remain;
- the Compatibility Cohort and its build hooks are no longer needed for parity
  or rollback acceptance.

The retirement PR switches the official development/default build to the
Selected Worker Cohort, deletes the Compatibility Cohort and global helper
preparation, removes every `embeddedMigration` role, updates historical ADR
statuses, and reruns the complete gates. Its rollback is an exact source revert
and rebuilt prior artifact, never an in-process fallback.

## Precise ADR supersession

Historical records remain unchanged except for status/cross-reference lines.
ADR-0138 schedules these clauses for supersession:

| Decision | Preserved | Superseded at Static Composition Retirement |
| --- | --- | --- |
| ADR-0039 | root workspace/lock, Tauri-free leaves, format-native ownership, published DataFusion policy | `prisena-core` composing every leaf/engine/Generator and table children; Tauri depending on the complete kernel and concrete evidence re-exports; rejection of a now-proven internal adapter seam |
| ADR-0070 | Session-shaped lifecycle, source-neutral leaves, native structures, no universal Structure tree | closed exhaustive native Session unions and compile-time host command arms; prohibition on startup registration; adding/removing a format through host recompilation |
| ADR-0082 | Iceberg/Delta/Hudi sibling semantics, exact revisions/accounts, static private children, relative migration order | `prisena-core` static top-level and child composition plus closed host/frontend dispatch; each table worker instead composes its own children |
| ADR-0091/0089/0092/0093 | Generator Activity/Tab, typed options, output authority, cancellation/publication, ORC/Hudi helper behavior | one all-writer `prisena-generator` graph and unconditional global helper preparation; writer/helper execution moves to the owning selected worker |
| ADR-0135 | one frontend, format-native modules/DTOs, Workbench ownership | representative Parquet/Paimon-only registration and remaining legacy operation switches |
| ADR-0136 | fixed exact inventory, one provider, startup failure/epoch rules | temporary `embeddedMigration` providers only |

ADR-0133, ADR-0134, ADR-0137 and this record remain the final worker,
capability, build and migration authority.

## Documentation and verification ownership

- `docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md` owns the shared operation,
  source/accounting, candidate, Query, Generator and teardown semantics.
- `docs/FORMAT_PLUGIN_CAPABILITIES.md` owns fine functions and private closure.
- `docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md` owns the one-bundle module boundary.
- `docs/FORMAT_PLUGIN_STARTUP.md` owns admission and failure operation.
- `docs/FORMAT_PLUGIN_BUILDS.md` owns selection, cache, receipt, matrix and
  numeric build gates.
- This document owns migration order, coexistence, cutover and retirement.
- Each existing format/product document continues to own its native evidence,
  options, fixtures and accepted limitations.

Every implementation PR updates its format's status and this migration ledger.
Only the final retirement PR changes historical ADRs to `superseded in part` or
`superseded`. Browser-only evidence never closes a native cutover. Remote and
distribution claims remain governed by their existing independent acceptance
documents even when the implementation has moved into a worker.

## Implementation handoff

The ordered issues are native sub-issues of
[Implement startup-selected native Format Worker
cohorts](https://github.com/prisena/prisena/issues/269). Each is blocked by its
predecessor:

1. [Implement the Format Build Plan, receipts, and selected staging](https://github.com/prisena/prisena/issues/270) — implemented
2. [Implement the production Format Worker operation contract and runtime](https://github.com/prisena/prisena/issues/271) — implemented
3. [Make the Workbench host format-neutral behind generic dispatch](https://github.com/prisena/prisena/issues/272) — implemented
4. [Prove multi-owner worker publication, cancellation, and teardown](https://github.com/prisena/prisena/issues/273) — implemented
5. [Migrate Parquet to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/274)
6. [Migrate CSV to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/275)
7. [Migrate Avro OCF to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/276)
8. [Migrate ORC to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/277)
9. [Migrate Paimon to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/278)
10. [Migrate Iceberg to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/279)
11. [Migrate Delta Lake to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/280)
12. [Migrate Hudi to the Selected Worker Cohort](https://github.com/prisena/prisena/issues/281)
13. [Pass the complete Selected Worker parity and performance gates](https://github.com/prisena/prisena/issues/282)
14. [Retire static format composition and switch the default application](https://github.com/prisena/prisena/issues/283)

Each issue owns one branch and one PR. Do not stack a later PR on an unmerged
predecessor. If implementation reveals a new architectural choice, stop that
issue and return to the migration decision rather than silently changing this
sequence.
