# ADR-0147: Retire non-Rust ORC and Hudi generation

> **Default composition partially superseded by
> [ADR-0149](0149-focus-the-default-product-on-parquet.md), 2026-09-21:** only
> Parquet inspection, Query and generation are enabled by default. Other
> formats are under development. The retirement of ORC/Hudi writers and the
> dated implementation evidence below remain unchanged.

> **Working-tree implementation evidence, 2026-09-20:** the managed Function
> Catalog and both production Worker adapters omit ORC/Hudi Generate; their
> Rust Open/Query tests pass. The six retained writers pass real output and
> typed validation tests. The native Generator panel shows six formats, while
> ORC/Hudi remain listed as inspection targets. The fixed build's prepared,
> development and release receipts share one source identity; both unsigned
> `.app` trees have no helper resources. The locked workspace tests, feature
> closure gate, frontend build, and strict Clippy pass. Signed/notarized and
> remote release acceptance remain separate.

- **Status:** Accepted on 2026-09-20 by the owner. Implementation is tracked by [Remove non-Rust ORC and Hudi generation and helper toolchains](https://github.com/prisena/prisena/issues/352). No native or application-build acceptance is claimed by this decision alone.
- **Decision map:** [Simplify Rust built-in plugins with configurable build-time capabilities](https://github.com/prisena/prisena/issues/346).
- **Partially supersedes:** ADR-0089's ORC/Hudi writer options, ADR-0091's eight-format Generator claim, ADR-0093's bundled C++ ORC writer, ADR-0144's complete Generate Function/helper closure, and ADR-0146's ORC/Hudi helper ownership and execution. Their historical context, decisions and dated evidence remain intact.

## Context

Prisena's current application has one Rust Default Format Worker and eight inspection adapters. Six Generator writers are implemented in Rust. ORC generation uses an Apache C++ helper and Hudi generation uses a bundled Java/JVM helper. Their preparation also introduces Python, CMake and Maven toolchains into the application build.

The owner clarified that built-in plugin implementations are Rust and that Generate is an optional capability. Preserving ORC/Hudi generation through non-Rust helper implementations contradicts that product direction. The current admitted Rust writer dependencies do not reproduce those two complete Generator profiles. Existing ORC/Hudi sources remain useful for inspection and Query, including table member files.

## Decision

Remove the public `orc.generate` and `hudi.generate` Functions, their Worker operations, writer implementations, helper executables/resources, build preparation and user-facing Generator choices. The supported default application continues to include all eight Inspection target kinds and their current read-only Open, retained structure, Preview, Introspect and Query paths where each format has an honest counterpart. Parquet, Avro, CSV, Paimon, Iceberg and Delta keep their current Rust Generate implementations.

A selected format does not imply that every capability exists. The managed Function Catalog and each Worker declaration must agree on the actual set. The build plan derives coarse build groups from declared Functions and stages only declared artifacts. The application must not package an old helper or reuse a receipt produced for the earlier composition. Build-time configuration of the remaining format and Generate choices belongs to the subsequent wayfinding decisions; this removal itself does not introduce that configuration interface.

Keep the generic Worker Generate Job, Delegated Output Authority, bounded result, cancel/drain, no-replace publication and current Window output-binding semantics for the six retained writers. Remove helper-only dispatch, child-process wrappers and resource verification after their last production use. Do not change the root Cargo.lock policy, pinned inspection readers, format-native evidence or read-only source authority merely to avoid the helper toolchains.

The React/TypeScript frontend remains the presentation shell. This decision concerns plugin implementations owned by the Rust Worker; it is not a repository-wide ban on operating-system bindings or transitive codec internals.

## Consequences

Users will no longer be offered ORC or Hudi in the Generator. Previously created ORC files and Hudi tables remain inspectable and queryable through their existing Rust adapters. No opened or generated user data is migrated or deleted.

The application bundle and its prepared tree become smaller and no longer need the ORC C++ writer or Hudi JVM resources. Any compile-time or size improvement must be measured before being claimed. The historical C++/Java writer tests cease to prove an active capability; retained native tests must still cover ORC/Hudi Open/Query and the remaining Rust generators.

This is a deliberate reduction in Generator scope. It does not assert that Rust can never implement these writers. A future reintroduction requires a new accepted profile and dependency-policy decision plus independent format-native output verification.

## Alternatives and revisit

Retaining both helper implementations was rejected because the owner chose Rust plugin implementations. Adopting an incomplete Rust writer while silently dropping decimal, index, statistics or business-key behavior was rejected because it would misrepresent generated data. Removing the entire ORC/Hudi inspection adapters was rejected because their read-only implementations do not depend on the generator helpers.

Revisit ORC or Hudi generation only when a reviewed Rust implementation can satisfy an explicitly accepted output profile under the existing source, dependency and lifecycle rules. The dated writer research in the related issues is input for that future decision, not an implementation prerequisite for this removal.
