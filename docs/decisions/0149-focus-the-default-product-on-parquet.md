# ADR-0149: Focus the default data engineering product on Parquet

- **Status:** Accepted on 2026-09-21 at the owner's request.
- **Partially supersedes:** ADR-0148's all-format default composition and
  product presentation. Its build-selection grammar, module boundaries,
  single Worker, source/receipt verification, and explicit development
  configurations remain unchanged.

Prisena is a desktop data engineering application. Its current supported
format is Parquet; ORC, Avro, CSV, Paimon, Iceberg, Delta Lake, and Hudi are
under development. Focusing the default application on one format lets the
product develop a coherent inspection, query, and test-data workflow without
presenting every implementation in the repository as current support.

The tracked `build-configs/default.json` selects `formats: ["parquet"]`,
`query: true`, and `generate: ["parquet"]`. The application build compiles the
Worker with `--no-default-features` and only `format-parquet`, `query`, and
`generate-parquet`. Ordinary frontend builds and browser previews read the
same default configuration. Unselected standalone targets, recognizers,
writers, and frontend registrations are absent from that composition.

Keep the other format implementations, contracts, fixtures, and tests for
development. Explicit alternative configurations remain available to
contributors and do not imply product support. The full catalog and direct
Bun test fixtures continue to describe the development universe; workspace
tests may compile formats that the default application excludes. Private
engine/shared dependencies are not promised to disappear.

README, package descriptions, and living product/build documentation must
distinguish current Parquet support from other formats under development.
Preserve dated implementation and acceptance records as historical evidence;
they do not override the current default. Re-enabling a format as a supported
product capability requires a deliberate scope decision and its applicable
verification gates. The local-only development status and separate native,
remote, signing, and notarization boundaries remain.
