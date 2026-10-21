# ADR-0184: Reintroduce local read-only ORC and Avro through generic plugins

- **Status:** Accepted on 2026-10-21 under the repository owner's request to
  plan, implement and merge the work in incremental pull requests.
- **Date:** 2026-10-21
- **Supersedes in part:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  decision 1's removal of ORC and Avro, for new implementations through its
  generic plugin path. The archived V1 integrations remain historical.

Prisena will reintroduce local ORC files and Avro Object Container Files as
read-only development plugins, ORC first. They use the existing Inspection
Document, shared Preview grid and Query runtime. The default product remains
Parquet; default inclusion is a later product-scope decision after native
acceptance. [The execution plan](../FORMAT_REINTRODUCTION_PLAN.md) separates
approved scope, implemented behavior and verification evidence.

Each format owns its parser, bounded capture, Session evidence, Document pages
and guarded DataFusion table provider. Its pages follow the current figures,
picture and details grammar with format-native subjects: ORC Stripe, Column
and Stream; Avro Header, Writer Schema and Data Block. A custom renderer is
optional. The shared Workbench acquires no format-specific routes, state or
decoders. Source reads use the Host-delivered descriptor and retain the source
Revision, cancellation and admission rules.

Dependency compatibility and decoder hardening are an implementation gate.
The engine remains the published DataFusion 55.1.0 / Arrow 59.3.0 cohort of
[ADR-0161](0161-upgrade-the-published-engine-and-toolchains.md). Probe candidate
readers outside the application workspace before adoption, comparing the
archived allocation, decompression and framing protections recorded in
[#198](https://github.com/prisena/prisena/issues/198). A successful ordinary
read does not prove those protections. Any necessary fork, vendored source or
immutable pin needs its own dependency decision and reproducible gates before
entering the application graph; this record adopts no decoder dependency.

Generate, remote sources, table formats and restoration of the V1 plugin
machinery are outside this work. [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md)
continues to govern ORC generation. Existing historical tests and acceptance
reports are reference material; every new native path must be verified again.
