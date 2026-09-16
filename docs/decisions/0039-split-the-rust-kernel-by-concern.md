# ADR-0039: Split the Rust kernel by concern

> [!WARNING]
> **Top-level composition partially superseded by
> [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).**
> Preserve the root workspace/lock, shell-free leaf modules and dependency pins.
> The accepted target moves every format, DataFusion, writer and helper
> dependency from `prisena-core`/Tauri into one Default Format Worker at the
> Application Worker Cutover. The static composition below remains the current
> implementation baseline until that cutover.

- **Status:** Top-level core/Tauri composition partially superseded as design by
  ADR-0144 on 2026-09-16; accepted and still implemented baseline otherwise
- **Date:** 2026-08-10
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0003's `src-tauri/Cargo.toml` and
  `src-tauri/Cargo.lock` locations only
- **Preserves:** ADR-0003's published DataFusion `54.1.0` policy and
  ADR-0022's bounded Paimon dependency policy
- **Amended by:** ADR-0051, which adds the frontend-independent
  `prisena-capture` lifecycle Module without adding a universal format seam;
  ADR-0053/ADR-0054, which add application-settings, Connection-authority, and
  concrete S3 remote-access Modules inside `prisena-core` without adding a
  generic storage crate
- **Relates to:** ADR-0001's Tauri adapter, ADR-0026's Session seam, and
  ADR-0038's parked GPUI route
- **Scheduled partial supersession:** ADR-0138 preserves the root workspace,
  lock/pin policy and shell-free format ownership, but replaces complete
  `prisena-core` top-level/child composition and concrete Tauri evidence
  dependencies only after Static Composition Retirement passes.

## Context

Prisena's first native implementation kept file inspection, query execution,
Workspace discovery, Session state, and the Tauri command facade in one Rust
crate under `src-tauri`. Focused source files provided some locality, but their
interfaces were still private to the shell crate. A narrower Rust consumer had
to take Tauri with it, while changes to format evidence and changes to native
window lifecycle shared the same compilation and ownership module.

The implemented product now has two distinct concerns. Tauri obtains native
path authorization and hosts the application. A frontend-independent kernel
validates those paths, owns process-local state, inspects Parquet and Paimon,
and executes DataFusion. The seam between those concerns is real even while
Tauri remains the only maintained production shell.

The earlier GPUI evaluation proved that the Rust kernel can have another
adapter, but ADR-0038 parked that route and disposed of its implementation. It
does not justify freezing a speculative SDK or adding presentation-oriented
getters. The split should improve depth and locality for today's application
without pretending that a second maintained shell already exists.

## Decision

Make the repository root the Cargo workspace root. It owns one application
`Cargo.lock` and contains five frontend-independent library crates plus the
Tauri shell crate:

- `prisena-model` owns only shared data types and pure helpers. It contains no
  Session registry, shell lifecycle, path I/O, or format-engine metadata. Its
  format-neutral `FileStamp` conversion accepts metadata acquired by a caller.
- `prisena-parquet` owns the Parquet subject and its revision validation,
  footer loading, Overview and Schema evidence, bounded Row Group and Column
  Chunk paging, physical Page inspection, and inline-data preview.
- `prisena-paimon` owns the validated snapshot walk, containment evidence,
  manifest paging, pinned-table state, and walk-minted File References. It may
  depend on `prisena-parquet` because a Paimon Parquet data file reuses the
  Parquet footer loader and then enters the same drill-in interface. This is
  the only dependency between the two format modules.
- `prisena-query` owns DataFusion planning and execution, exact executed-plan
  retention, bounded result and Arrow summaries, and native Plan evidence.
- `prisena-core` composes those modules behind the `Workbench` Session kernel.
  It owns Workspace discovery, Session lookup and lifetime, target-kind
  dispatch, the process-wide query gate, and the union across formats. It
  selectively re-exports shell-facing evidence types so a full shell can
  depend on the kernel alone; a narrower consumer may depend directly on one
  leaf crate.
- `src-tauri` is the Tauri adapter. It owns the registered command facade,
  native pickers, managed state, and application lifecycle, but no inspection
  or query implementation.

Keep the format seam at the Session as decided by ADR-0026. Do not add a
universal structure-node interface or make the format modules call each other
through a generic adapter. The Paimon-to-Parquet dependency above represents a
physical fact about one data-file format, not a general cross-format hierarchy.

The canonical execution dependency remains the published crates.io DataFusion
`54.1.0` release, selected once under the root workspace dependency policy and
inherited by every engine-facing crate. The root `Cargo.lock` fixes the exact
application graph, including DataFusion `54.1.0` and its Arrow/Parquet family.
A path or Git override still requires an explicit dependency-policy decision.
The disposable fixture generator belongs to `prisena-core` because it creates
evidence used by the composed application and smoke-queries it against the same
locked engine graph. It is run with `cargo run -p prisena-core`.

Treat the crate split as a module and ownership decision, not a lightweight
dependency claim. The Tauri application depends on `prisena-core`, which
composes every leaf module, and ADR-0022 deliberately retains the Paimon
crates' default features. The complete application therefore still resolves
the complete engine and format graph. Selective dependencies benefit only a
real narrower consumer that chooses a leaf crate instead of the full kernel.

Evolve the external Rust interface from concrete consumers. Tauri's current
interface and tests are sufficient for the maintained shell. If a second real
consumer arrives, add the smallest typed accessors or returned values its use
case demonstrates, and test them through the same seam. Do not expose private
implementation details or add a speculative compatibility layer merely to
make the kernel appear UI-neutral.

## Consequences

Positive consequences:

- The Tauri adapter stays shallow in responsibility while the kernel and
  format modules retain behavior behind focused interfaces.
- Parquet, Paimon, and query knowledge gain locality: their implementation and
  verification can change without placing that knowledge in command wrappers.
- Rust code that needs only one leaf concern can avoid depending on Tauri and
  on unrelated Prisena modules.
- Root-level Cargo commands verify the same locked graph used by the
  application, instead of accidentally exercising only the facade crate.

Negative consequences:

- Cross-crate visibility and dependency declarations require deliberate
  maintenance; making helpers public merely to bypass ownership would make the
  modules shallower.
- The full application does not become smaller or materially cheaper to build
  simply because its source is spread across crates.
- The one root lockfile and root `target/` replace the former `src-tauri`
  locations, so scripts, documentation, and developer habits must use the
  workspace root.
- `prisena-core` is a composition module rather than a promise that every
  future consumer can use every result type without further interface work.

## Alternatives considered

### Keep all native code in `src-tauri`

Rejected because shell lifecycle and kernel behavior would continue to share
one ownership module, and any Rust consumer would inherit Tauri. Source-file
separation alone would not provide the independent kernel seam.

### Use one `prisena-core` crate plus the Tauri facade

This would provide the most important shell seam with fewer manifests. It was
not selected because Parquet, Paimon, and query execution have distinct
knowledge and verification, and a narrow consumer can use those leaf modules
without the complete Session kernel. Reconsider consolidation if the leaf
interfaces become pass-throughs rather than earning locality.

### Define a generic format trait and structure tree

Rejected by ADR-0026. Parquet Pages and Paimon manifests have different native
semantics; a universal interface would leak or erase those semantics and add a
hypothetical adapter rather than deepen either module.

### Publish a stable shell-neutral SDK now

Rejected because only the Tauri shell is maintained. The parked GPUI spike is
evidence that reuse is possible, not a second adapter whose exact needs should
freeze the kernel interface.

## Revisit conditions

Revisit this split when:

- a maintained second Rust consumer demonstrates missing or awkward kernel
  interface operations;
- another storage format creates dependency cycles or shows that the current
  Session seam no longer concentrates shared behavior;
- measurements show that crate boundaries materially harm build or test
  iteration without providing selective-consumer leverage;
- leaf interfaces become broad pass-through surfaces whose complexity would
  disappear if they were consolidated; or
- a DataFusion release-policy change supersedes ADR-0003 independently of this
  ownership decision.

Any revision must preserve Tauri-free kernel tests, verify the dependency
graph and root lockfile together, and keep format-native evidence behind its
own module interface.

## References

- [ADR-0001: Use Tauri with a Rust-native data implementation](0001-tauri-rust-react.md)
- [ADR-0003: Depend on published DataFusion releases](0003-published-datafusion-release.md)
- [ADR-0022: Adopt the Paimon crates under a bounded dependency policy](0022-adopt-the-paimon-crates-under-a-bounded-dependency-policy.md)
- [ADR-0026: Place the second-format seam at the Session](0026-place-the-second-format-seam-at-the-session.md)
- [ADR-0038: Park the GPUI-native Workbench route](0038-park-the-gpui-native-workbench-route.md)
