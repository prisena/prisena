# ADR-0214: Reintroduce local read-only Paimon through the generic plugin path

- **Status:** Accepted on 2026-10-26 under the repository owner's request to
  plan, establish a goal and implement through incremental pull requests.
- **Date:** 2026-10-26
- **Supersedes in part:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  decision 1's continued exclusion of Paimon. Its V1 removal and generic
  architecture remain in force.

Reintroduce Paimon as a local read-only development plugin for bounded
inspection, Preview and SQL through the existing Inspection Document and
shared Query/Run runtime. Parquet remains the default product. Writing,
Generate, remote stores, catalogs and default-product inclusion are outside
this work. This records scope authorization, not an implementation, dependency
adoption or native acceptance.

Bind each Session to one selected Snapshot, its exact Schema, complete
metadata closure and Required member witnesses. Derive every read from the
Host-delivered confined local source. Retained evidence survives later live
read refusal; Open Latest obtains a new Session. Preserve bounded admission,
cancellation, original Query source P/W ownership, final source verification
and the central read-only SQL guard.

Rows must represent that Snapshot's logical table. The final milestone covers
ordinary append and primary-key deduplicate merge-on-read, including admitted
sequence/row-kind/delete/DV and schema-evolution behavior. Append-only SQL may
land first as an explicit intermediate profile. Unsupported merge engines,
physical encodings, options and evolution combinations refuse rows with an
actionable limitation while admitted metadata remains inspectable. A raw
physical-file union or metadata-only plugin does not complete this scope.

Keep the pinned application DataFusion/Arrow cohort and lockfile. Probe exact
official readers/providers independently before selection; any required pin,
vendored/checked source or authority change needs a separate decision and
source/cohort gates. Archived implementations and fixtures supply algorithms
and regression oracles only. Their adapters, frontend state, retired pins and
old native acceptance do not return as current behavior.

[The execution plan](../PAIMON_PLUGIN_PLAN.md) owns staged PRs, supported
profiles and source-bound evidence. Declarations advertise only implemented
capabilities. Each slice requires independent review and its applicable
automated/native checks before claiming support; the current request does
not authorize automatic PR merging.
