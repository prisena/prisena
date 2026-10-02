# ADR-0144: Build one default Format Worker with the application

> [!WARNING]
> **Superseded by [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the Application Build Plan, receipts, source manifest, atomic staging and per-plugin package admission are replaced by a single build identity exchanged in the Worker Hello, one Worker binary and the Tauri CLI build. The body below is preserved verbatim as the historical record and is not a current instruction.

> **Default product follow-up:** [ADR-0149](0149-focus-the-default-product-on-parquet.md)
> selects only Parquet inspection, Query and generation. Other formats are
> under development. The all-format composition below records the original
> cutover and is not the current product default.

> [!WARNING]
> **Fixed product composition partially superseded by
> [ADR-0148](0148-select-first-party-format-capabilities-at-build-time.md).**
> The application retains one engine-free Host, one first-party Rust Worker,
> exact package admission, source/receipt proof and atomic staging. An explicit
> build configuration may now select public inspection formats, Query and the
> six Rust Generate capabilities. The historical all-format/no-selection
> clauses below remain as the cutover rationale.

> [!WARNING]
> **Generate/helper composition partially superseded by
> [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md).**
> The default Worker still owns all eight inspection adapters. ORC and Hudi
> Generate Functions and their bundled C++/JVM helpers left the application;
> the remaining six Rust writers stay. The engine-free Host,
> source manifest, atomic staging and receipt principles remain in force.

> **Application Worker Cutover implemented on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322).** `prisena-core` and
> the Tauri package carry no Cargo feature; `compatibility-all`,
> `selected-worker`, every `embeddedMigration` provider/schema/path and every
> per-format Tauri command are deleted, and the single host composition lives
> in `crates/prisena-core/src/host.rs` behind the generic Job/Session command
> surface. The cutover shipped a complete eight-format
> `prisena-default-worker` with both helper closures; [#353](https://github.com/prisena/prisena/pull/353)
> then removed ORC/Hudi generation helpers, and
> [#355](https://github.com/prisena/prisena/pull/355) made the Worker capability
> set build-selectable. Rollback is an exact source revert plus a rebuilt prior
> artifact/receipt through the build plan, never an in-process fallback.

> **Helper runtime ownership follow-up accepted in
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> At cutover, only the Worker could verify/launch/reap the packaged ORC/Hudi
> helpers for matching Generate Jobs. [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md)
> retired both helpers; Worker ownership of the six Rust writers, Host build
> graph and phase-complete receipt rules remain.

> **Application Build Plan implemented on 2026-09-19 by
> [#321](https://github.com/prisena/prisena/issues/321).** Its fixed V2 plan
> staged the complete Worker and wrote prepared/development/application
> receipts. After [#355](https://github.com/prisena/prisena/pull/355),
> `prisena:*` resolve one configuration-bound V3 plan, stage the selected Rust
> Worker and assemble the exact per-target `.app`; normal/build host edges are
> still checked on both macOS targets ([contract](../APPLICATION_BUILD_PLAN.md)).
> The host cutover itself landed with [#344](https://github.com/prisena/prisena/pull/344).

> **Frontend availability follow-up accepted in
> [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> The frontend compiles registrations from the selected build, while the
> verified Worker catalog and live Availability drive callability. The default
> build retains the complete format set;
> [#356](https://github.com/prisena/prisena/pull/356) checks reduced bundles.

- **Status:** Accepted on 2026-09-16. The owner directed the map to adopt the
  recommended design without another per-question approval round. The fixed
  Application Build Plan landed in #321 and the product cutover merged on
  2026-09-20 as [#344](https://github.com/prisena/prisena/pull/344)
  (`cfc058d86664e585b28075a3fcdc2aef885c9e4c`). The cutover passed the
  two-target host dependency gate, 760 Rust and 1,849 frontend tests, a
  prepared receipt (`d4ab74e6…`), an application receipt (`9dc91173…`),
  shipping-exclusion audit and required-size light/dark/four-Alignment Browser
  Mock matrix. Its [rollback record](../research/application-worker-cutover-rollback-20260920.md)
  restored 1,389/1,390 artifacts byte-identically; `Assets.car` remained
  nondeterministic under unchanged `actool` input. The pinned Silo CI gate
  passed, but real native WKWebView checks and an x86_64 application receipt
  were unverified. Signing and notarization remain unaccepted. ADR-0147 and
  ADR-0148 subsequently changed the default Generate set and selected
  composition; their newer receipts replace the cutover receipt for current
  builds.
- **Decision ticket:** [Decide worker packaging and the build model after the
  redirect](https://github.com/prisena/prisena/issues/296)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0139](0139-track-format-worker-availability-independently.md),
  [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md) and
  [ADR-0143](0143-route-query-by-target-kind-and-capability.md).
- **Supersedes:** ADR-0137's selectable format builds, selected-versus-all
  performance gates and migration profiles; ADR-0138's two cohorts, per-format
  cutovers and `embeddedMigration` retirement sequence. The implemented source
  manifest, cache, receipt, staging, exact admission and lifecycle foundations
  remain useful implementation evidence, with the corrections below.

## Context

The old plan optimized builds by selecting `format × {inspect, query,
generate}` groups and migrating one format at a time. Its public build surface
contains `--select`, `--function`, `--all`, `--host-only`, `--test-worker` and
`--compatibility-all`. The compatibility composition is still the application
default; all eight production format definitions remain marked not migrated,
so no production selected Worker can currently be prepared.

That direction conflicts with the redirect. The destination has one default
Worker that owns all existing Inspection Sessions, DataFusion execution and
generation, while the host owns Windows, Workspaces, Connections, Settings and
opaque handles. A later external engine is a different Query-only Worker, not
another feature inside the default binary. Format selection no longer changes
the shipped product or runtime inventory.

Several old mechanisms solve problems that still exist. A cache may reuse
compiler work across branch changes, but cannot prove that an artifact matches
current dirty source. A closed source manifest and exact receipt can prove that
relationship. Atomic staging can prevent a host from seeing a mixed package
tree. Those mechanisms should become deeper fixed-build infrastructure rather
than be deleted with the selection model.

Current implementation evidence also reveals two gaps. The existing receipt is
archived before the host and frontend build, so it does not cover either one or
the final `.app`. The existing host graph check covers the `selected-worker`
normal dependency tree, not final normal/build edges on both supported target
architectures. This ADR does not treat either foundation as complete proof of
the new package.

## Decision

### Ship one fixed Worker package

Every ordinary development or application build contains exactly these native
roles:

| Role | Package and responsibility |
| --- | --- |
| Desktop shell | `prisena` / `src-tauri`: Tauri commands, native windows, pickers, Keychain presentation and application lifecycle. |
| Host module | `prisena-core`: format-neutral Workspace, Settings/Connection authority, Worker supervision, opaque owner/session/job routing and bounded display records. |
| Common contract/host/runtime | Existing format-plugin contract, host and Worker-runtime modules, rewritten for the accepted gRPC, catalog and lifecycle semantics. They contain no format implementation or execution engine. |
| Default Worker | A new `prisena-default-worker` package producing one `prisena-default-worker` executable. It owns DataFusion, all eight format adapters, Inspection Sessions, Query, Preview/Introspect and Generator execution. |
| Frontend | One Vite/React bundle containing all first-party format, evidence and editor profiles. Live catalog/availability decides what can be called. |
| Private helper resources | The verified ORC native writer and Hudi JVM/JAR runtime used only when the default Worker runs those generation functions. |

The fixed startup inventory contains one production Worker package in this
effort. Its package manifest declares all eight formats and every currently
supported Inspection, Query and Generator capability. ADR-0139 may start that
Worker lazily; lazy start is process timing, not package selection. A damaged
package makes only its functions unavailable under the accepted availability
rules and never activates a host implementation.

Keep the existing root Cargo workspace, one root `Cargo.lock`, pinned
`rust-toolchain.toml`, root `bun.lock` and exact upstream dependency policies.
DataFusion remains a workspace dependency at version 54.1.0, but only Worker
packages may reach it through normal/build dependency edges. The host does not
parse SQL, construct an engine context, register a provider or apply an engine
setting.

Do not rename the common contract/host/runtime or build crates merely to make
the redirect appear larger. Their interfaces and schemas change where the
accepted contract requires it. `prisena-format-plugin-build` and its
`prisena-format-build` executable remain the implementation module for
planning, building, staging and verifying first-party Worker packages and the
application. Keeping the names is not a compatibility path; their obsolete V1
selection interface is removed rather than wrapped.

### Use format features as an internal adapter seam

The default Worker library has eight private Cargo adapter features:

```
format-parquet  format-orc      format-avro    format-csv
format-paimon   format-iceberg  format-delta   format-hudi
```

`all-formats` expands to exactly those eight features. The production binary
requires and is built explicitly with `all-formats`; it cannot be staged from
an isolated feature check. Each adapter feature includes that format's complete
currently supported Inspection, Query and Generator implementation plus its
mandatory table-child closure. It does not introduce separate
`inspect/query/generate` product features. Format capabilities remain catalog
declarations rather than Cargo switches.

The library has no default format feature. Non-shipping checks can compile its
library with `--no-default-features --features format-…` to keep the adapter
seams honest. Table-format checks may include their declared Parquet/ORC/Avro
child closure. These checks are architecture and dependency tests, not smaller
Prisena applications, runtime selections or release artifacts.

DataFusion is an unconditional private dependency of the default Worker, not
an `engine-datafusion` toggle. A future engine gets its own binary package and
cache cohort, sharing only the common contract/runtime modules. It may declare
Query implementations without Inspection features under ADR-0143. Cargo
feature unification must never link several execution engines into one binary
or make the host choose between them. Adding that package, its Connection and
selection UX requires a separate accepted external-engine effort.

Existing leaf crates remain shell-free implementations. The default Worker's
feature-gated adapters compose them; this preserves their format-native types,
dependency pins and direct leaf tests. Moving ownership into the Worker does
not merge the eight format modules into one universal adapter or permit them to
call each other beyond already accepted private table-child reuse.

### Replace selection with one Application Build Plan

Retain the `bun run prisena:plan`, `prisena:prepare`, `prisena:verify`,
`prisena:dev` and `prisena:build` entry points. They resolve the same fixed
application composition for the current supported macOS target and the chosen
`dev` or `release` profile. Remove `--select`, `--function`, `--all`,
`--host-only`, `--compatibility-all`, migrated-format flags and
`FormatNotMigrated`. Fine Function IDs and Worker availability do not change
native compilation.

Move the lifecycle test Worker to its own explicit verification command/test
lane. It may reuse the common build implementation, but is never a product plan
mode, staged production package or generated frontend availability record.
`format-host:check` remains a separate required dependency/interface gate.
Low-level Cargo/Tauri/frontend commands may remain developer tools, but only
the `prisena:*` path creates a verified development or packaged build claim.

The versioned **Application Build Plan** is deterministic, has no user
selection, and records:

- target platform and build profile;
- root Cargo/toolchain/Bun/package-manager identities;
- host, one frontend and the exact fixed production Worker packages;
- each Worker's executable, feature topology, operation/catalog/schema and
  compiled frontend profile identities;
- helper/resources and their owning Worker functions;
- closed source-input roots, cache cohorts, staging destinations and required
  verification lanes.

The plan has no requested/implied groups, selected/not-selected formats,
migration state or compatibility mode. A future accepted engine Worker changes
the fixed plan and inventory source; it is not discovered from a directory,
environment variable or renderer request at runtime. V1 plans and receipts are
not upgraded or accepted by V2; ignored local caches can be rebuilt.

### Keep cache reuse separate from artifact proof

Retain worktree-local caches below `.scratch/format-build/`, with distinct
roles for the host, default Worker, frontend and prepared helpers. Each Worker
package owns a separate target/cache cohort. A future engine Worker therefore
does not force its engine graph into the default Worker's target.

A cache-cohort identity includes target platform, toolchain, Cargo profile,
root lock, package/feature topology and relevant grouping. It excludes Git
revision and source content so compatible compiler artifacts can be reused
across branch changes in the same worktree. Targets remain unshared across
worktrees. Cache state and Cargo `Fresh` are performance observations, never
proof that the active package matches current source.

The closed source manifest continues to enumerate tracked and non-ignored
untracked ordinary files under every declared host, Worker, frontend, helper,
manifest and build-script input root. It records normalized path, mode, size and
digest, rejects symlinks/special files and detects changes during a build. A
build script must declare every input it reads. The fixed plan broadens the
manifest to the whole actual composition instead of pretending an unselected
format is irrelevant.

### Make receipts phase-complete and staging atomic

Replace the old Format Build Receipt schema with a versioned **Application
Build Receipt**. Every receipt names its phase and cannot prove a later phase:

| Phase | Required proof |
| --- | --- |
| `prepared` | Current source/plan plus the exact current-platform Worker package, inventory, operation/private schemas and helpers in the active staging tree. |
| `development` | Prepared proof plus the exact host development executable and frontend inputs/output used for the launched session. |
| `application` | Prepared proof plus the host executable, compiled frontend and complete assembled `.app` tree before any separate signing/notarization step. |

The receipt binds the canonical worktree, complete plan, closed current source
manifest, commands/toolchains, artifacts by role/path/mode/size/digest, and
their exact contract/catalog identities. It records all Worker/helper/frontend
and host artifacts actually produced; absent work is represented only when the
named phase does not require it. Reports retain command, wall/CPU/RSS, Cargo
unit/Fresh, cache, helper and size observations without turning them into
artifact truth. A final receipt is written only after the full phase succeeds.

`prepare` continues to construct a sibling tree, validate it and atomically
replace one fixed `staging/active` tree. Before activation it rechecks source
and every artifact. Unbundled development reads only that verified fixed tree.
`build` copies exactly its current-platform Worker package and helper resources
into the `.app`, rejects missing/extra/wrong-architecture entries, then hashes
the complete assembled result for the `application` receipt. The build-time
receipt remains outside the shipping resource tree; runtime independently
validates inventory, package, artifact, catalog and Worker Hello.

The orchestrator, not `tauri.conf.json`, owns the target-specific Worker/helper
copy. It must not copy both architecture trees into one thin application or
select a tree through an ambient environment variable. macOS aarch64 and
x86_64 builds each carry only matching executables and resources. A universal
application is not accepted by this decision and would need an explicit
multi-slice assembly and verification contract.

Because the default Worker declares all existing Generator functions, ordinary
application builds prepare and package both the ORC and Hudi helper closures.
They start only inside their owning Worker when used. Missing, mismatched or
wrong-architecture resources fail the build/package declaration rather than
silently removing a function. Exact helper launch/reap/output behavior remains
with [Decide worker-owned generation and helper processes](https://github.com/prisena/prisena/issues/298).

### Enforce an engine-free host as a graph invariant

Extend `format-host:check` to inspect normal and build dependency edges for
both `prisena-core` and the final Tauri package with the final featureless host
composition. Resolve the graph for macOS aarch64 and x86_64, and run real checks
on the native target. Reject:

- DataFusion, Arrow execution/data crates and engine provider integrations;
- every format leaf, capture, Query, Generator or default/other Worker package;
- the Worker-side runtime/adapter implementation and private helper clients;
- any host/Tauri feature or build dependency that restores such a path.

Common model/contract and host supervision modules remain allowed. Host-owned
generic Connection/credential/discovery dependencies are allowed only when
they contain no format or execution implementation. The gate checks package
identities and dependency edges through structured Cargo metadata/unit reports,
not only display-name text from one native normal tree.

The completed graph has no `compatibility-all` or `selected-worker` feature in
`prisena-core` or Tauri. Their single default source graph is the host. Delete
the mutually exclusive feature guards, static format/engine/writer dependencies
and direct format command facade. A private Worker/format edit must schedule no
host/frontend compiler unit and leave the prior host artifact identity
unchanged. A common contract change may rebuild every participant whose exact
identity changes.

### Cut over once, after the full Worker is ready

Implementation may land common contract/runtime, the default Worker library,
feature-isolated adapters and non-shipping tests while the existing application
remains the current baseline. Those foundations do not create selectable
shipping formats or a fallback. The application switches only after the
default Worker supports all eight formats and the complete automated/native
matrix required by the implementation chain is ready.

One direct cutover then:

1. makes `prisena-core` and Tauri the single engine-free host composition;
2. stages and packages the complete default Worker and helpers;
3. removes both cohort features and all `embeddedMigration` provider/schema,
   tracked inventory and runtime paths;
4. removes per-format host dispatch, engine/writer dependencies and old build
   selection/migration state; and
5. makes the fixed `prisena:*` commands the authoritative application build.

No merged application state mixes host and Worker providers for a format,
offers runtime fallback or performs eight product cutovers. Rollback is a
source/receipt/artifact revert followed by process restart. Do not retain a
compiled static oracle, compatibility alias, dual command facade or dormant
`embeddedMigration` kind after the cutover. Historical tests/fixtures are moved
to Worker or interface tests rather than kept alive by production dependencies.

## Verification and performance policy

The final implementation chain must prove:

1. Host graph checks for both supported architecture resolutions and native
   compilation, including negative fixtures that inject an engine, format,
   Worker runtime or helper through normal/build edges.
2. The default Worker library under each of eight isolated adapter features,
   allowed table-child closures, and the exact `all-formats` production binary.
   An isolated build cannot be staged as an application.
3. Exact fixed catalog/inventory/contract/frontend profile identities; all
   eight local and contained-remote Inspection/Query paths, generation, helper,
   multi-owner, loss/restart, Job, settings and teardown gates inherited from
   the accepted ADRs.
4. V2 plan/source/receipt/report validation, dirty/untracked/source-race cases,
   wrong phase, cross-worktree reuse rejection, branch cache reuse and atomic
   active-tree replacement under missing/extra/mixed artifacts.
5. Development and application assembly for macOS aarch64 and x86_64, exact
   per-target Worker/helper copy, a receipt covering host/frontend/Worker/app,
   and updated artifact audit rules. Signing, notarization and remote release
   acceptance remain separate and unclaimed.
6. Absence of `compatibility-all`, `selected-worker`, `embeddedMigration`, old
   selection flags, migrated-format state and runtime package-directory search
   from the final source, generated schemas and built application.

Retire ADR-0137's 70%/85% selected cold-build ratios, 180/220-second selected
limits, selected-versus-all 50% edit ratios, per-format selection matrix and
`embeddedMigration` fallback. They measure a product topology this ADR removes,
and none has production-Worker passing evidence. Do not convert the historical
705 MiB debug application or component sizes into new limits; splitting one
executable changes their meaning.

Keep build timing, CPU/RSS, compiler-unit, artifact-size and cache observations
in reports. During implementation, record three serial trials for cold full
application, unchanged build, private Worker edit and Worker-plus-frontend
vertical edit on the reference machine, plus complete application/host/Worker/
helper logical sizes. These establish a new baseline only. This redirect has no
wall-time or byte-size merge gate until a later evidence-backed decision sets
one. Structural isolation remains a hard gate: private Worker edits perform
zero host/frontend compilation and do not change the host artifact; a vertical
frontend edit may rebuild the frontend but not the host.

## Consequences and alternatives

One default Worker gives Prisena the requested clean host/engine seam without
claiming that eight separately linked binaries improve build time. It accepts
that a private format edit can relink the large default Worker. Feature-isolated
library checks keep future splitting possible, and a later engine package does
not force Cargo to unify unrelated engines.

Fixed builds are easier to explain and verify than a selection language. They
always package the ORC/Hudi resources, increasing application size; that cost
already follows from shipping all existing Generator capabilities. Cache
separation still prevents Worker edits from rebuilding the host, while exact
receipts prevent branch reuse from activating stale output.

Rejected alternatives are preserving the two cohorts, cutting formats over one
at a time, keeping static code as fallback, one binary per format now, putting
future engines behind features in the default Worker, deleting receipt/staging
integrity with selection, and retaining performance thresholds for artifacts
the destination never builds. A bare Cargo feature matrix is test evidence, not
the product architecture.

[Archive superseded decisions and revise the glossary](https://github.com/prisena/prisena/issues/299)
owns the full historical/document rewrite.
[Hand off the implementation chain that replaces #269 and #273 to #283](https://github.com/prisena/prisena/issues/300)
must divide the fixed plan/receipt, default Worker/adapters, host cutover,
resource packaging and acceptance work into reviewable branches without
shipping a mixed provider state. Revisit process grouping only after a measured
need or a real second engine establishes another Worker package; do not revive
format selection merely to reduce compilation time.
