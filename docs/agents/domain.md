# Domain Docs

How the engineering skills should consume this repo's domain documentation when
exploring the codebase.

## Before exploring, read these

- `CONTEXT.md` at the repository root when it exists.
- [DESIGN_DECISION.md](../../DESIGN_DECISION.md) for the current contract entry
  point, surviving constraints and the retained records touching the change.
  Read the owning guide first, then only the relevant decision bodies.

Use `docs/decisions-archive/` for an explicit historical question, migration
audit or rationale missing from current records. Default codebase exploration
uses the current index rather than recursively loading the ADR corpus.
The root `.ignore` excludes the archive from default ripgrep searches;
`rg --no-ignore 'pattern' docs/decisions-archive/` explicitly searches history.

If a file does not exist, proceed silently. Domain-modeling skills create domain
documentation lazily when terminology or decisions are resolved.

## File structure

Prisena uses a single-context layout:

```text
/
├── CONTEXT.md
├── docs/
│   ├── decisions/          # retained bodies and minimal navigation notices
│   └── decisions-archive/  # obsolete bodies and archive reasons
└── src/
```

## Use the glossary's vocabulary

When output names a domain concept, use the term defined in `CONTEXT.md`. Avoid
synonyms that the glossary explicitly rejects.

If a needed concept is absent, reconsider whether it is project terminology or
note the gap for domain modeling.

## Flag decision conflicts

If proposed work contradicts a surviving constraint identified by the current
index and its accepted record, surface that conflict explicitly rather than
silently overriding it. Historical progress and acceptance statements describe
their recorded revision; consult the owning guide for today's implementation
and gates. A file headed "Archived record" is a navigation notice, not an
active decision body.

## When to write a decision record

A new record under `docs/decisions/` is reserved for a choice that is
expensive to reverse
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md),
decision 8):

- **dependency pins** — adopting, replacing or pinning a dependency, a fork, a
  vendored source or a toolchain floor;
- **security boundaries** — authority, credentials, containment, process or
  capability boundaries, network reach, CSP;
- **product scope** — what the product supports, adds or removes;
- **cross-cutting contracts** — a wire, lifecycle or storage contract that
  several modules or both sides of the process boundary depend on.

UI, copy and presentation choices (layout, density, labels, icons, colors,
ordering, disclosure) are not decision records. Record them as one
`CHANGELOG.md` entry and update the document that owns the behavior:
`docs/ARCHITECTURE.md`, `docs/PLUGINS.md`, `docs/SEMANTIC_MARK_SYSTEM.md`,
`docs/PRODUCT_MAP.md` or the relevant guide. When unsure, prefer the owning
document; a later irreversible consequence can still earn a record.

An accepted record's body is immutable. To change a decision, write a new
record that supersedes it; the new record may add or replace only a prominent
status preface on the earlier one that links the new record, and the earlier
record's context, decision, consequences, alternatives and revisit conditions
stay verbatim. Update the [decision index](../../DESIGN_DECISION.md) in the
same change.

## When to archive a decision record

Archive an obsolete body under `docs/decisions-archive/` when its subject was
removed or a successor covers its surviving constraints and makes the old
contract unnecessary. Record the reason and current successor in the archive
catalog. Keep partially superseded records that still carry unique constraints;
age, UI subject matter and a historical acceptance gap alone do not retire one.

Preserve the original file bytes, ID and filename. A short navigation notice
may keep an old peer-link path usable without repeating the obsolete body;
archive-local notices may point back to retained records. Repoint links in
ordinary guides directly to the canonical location. Update the current index
and archive catalog together, and verify the original bodies and local links.
Archived numbers stay reserved. ADR-0205 records the gated source-closure
proposal in this checkout; ADR-0206 records the proposed optional actual LiveRead context contract.
Component tests and native existing-caller compatibility while production hooks
remain None do not accept a Some production profile, complete native budget or
row admission. The owner accepted [ADR-0209](../decisions/0209-adopt-inventoried-delta-provider-for-local-nodv-rows.md)
and [ADR-0211](../decisions/0211-permit-upstream-delta-allocator-pin-exception.md)
on 2026-10-24 for dependency/SDK/floor policy and its single allocator exception.
Their bodies stay verbatim; implemented selection, verified application adoption
and native row admission remain distinct.
ADR-0207 and ADR-0208 are accepted finite excluded source contracts.
[ADR-0214](../decisions/0214-reintroduce-local-read-only-paimon-plugin.md) owns
Paimon read-only scope only; its implementation and native acceptance are staged.
[ADR-0210](../decisions/0210-add-local-readonly-duckdb-plugin.md) accepts
DuckDB development scope, merged in [PR #739](https://github.com/prisena/prisena/pull/739);
its plan gates dependency/source adoption and native verification.
[ADR-0213](../decisions/0213-reintroduce-local-read-only-hudi-plugin.md) accepts
Hudi development scope, merged in [PR #741](https://github.com/prisena/prisena/pull/741).
ADR-0212 records the owner-approved Iceberg dependency policy on 2026-10-25;
[PR #731](https://github.com/prisena/prisena/pull/731) keeps dependency verification
and native row admission separate.
[ADR-0215](../decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)
selects the bounded Paimon metadata leaf and existing-registry static-Zstandard
component; native capture and row acceptance remain gated.
[ADR-0216](../decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
records Submit-owned rights and reap-bound Worker scratch.
[ADR-0217](../decisions/0217-admit-declared-standalone-file-read-leases.md)
records declared standalone file leases; eight existing declarations omit the
policy and DuckDB metadata enables it. Its
[scoped native verification](../research/duckdb-metadata-native-verification-20261027.md)
binds `b99d1001`, separately from row/resource acceptance.
[ADR-0218](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only the named local-development DuckDB native C++ funding exception.
Its source-bound record and ADR-0198 preface preserve managed/source/Job rules;
this is no whole-native memory proof or exception for another reader.
[ADR-0219](../decisions/0219-bind-session-query-catalogs-with-qualified-relations.md)
accepts neutral bounded Session Query catalogs and remains separate from native
reader/row acceptance.
[ADR-0222](../decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
owns the accepted shared Query value-lifetime contract, preserving its originally
accepted provisional body. Implementation remains in
[draft #772](https://github.com/prisena/prisena/pull/772); production Some-profile,
combined application and native adoption remain pending.
[ADR-0223](../decisions/0223-admit-explicit-flat-signed-int8-range-reading.md)
canonically identifies the checked signed INT8 helper in [PR #780](https://github.com/prisena/prisena/pull/780),
without native PK adoption.
ADR-0224 is allocated to the accepted HDFS service-credential/controlled-DN policy.
ADR-0225 selects the first HDFS 20-only GSSAPI algorithm policy.
ADR-0226 selects the first ordinary closed-file HDFS observed-witness contract.
ADR-0227 selects explicit HDFS Connection/mount/activation configuration.
ADR-0228 selects the same-binary per-Job HDFS Reader and final-receipt boundary.
ADR-0229 is reserved by the active [Integrate ordinary checked Delta and Iceberg query sources](https://github.com/prisena/prisena/pull/738) proposal.
ADR-0230 records the owner-approved independent stock/GSS DataNode listener
boundary; ordinary-server legacy permission never authorizes Prisena downgrade.
ADR-0231 records the owner-accepted controlled Java runtime/module maintenance
route for HDFS. ADR-0232 selects the owner-directed pure Rust HDFS client/authentication route.
ADR-0233 builds held Parquet footer pages in one shared leaf. For the next unreserved ID, read the record policy in the
[decision index](../../DESIGN_DECISION.md#record-policy); coordinate against current main
and active work before allocation. These statuses add no current row capability.

[Proposed ADR-0229](../decisions/0229-own-local-live-read-encoded-results.md)
records the separately gated source-free local LiveRead result owner and shared
encoding companion. Its former Proposed ID0224 was renumbered to0229 after
main allocated0224 to the Accepted HDFS policy. The accepted bodies and the
historical proposal body are preserved; this numbering update enables no profile.
[ADR-0220](../decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md)
preserves the historical Rust/MIT route and surviving initial-cohort/dual-privacy policy.
Before changing HDFS client/provider selection, source delivery or protection, read
[ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md), the current pure Rust route, and the owning HDFS guides.
Exact dependency, algorithm/source and native qualification remain gated.
[ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md) retains
the native keytab/vault and explicit-principal policy, original Binding,
non-refreshing Generation, lock/revocation and retained-evidence constraints.
[ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md),
accepted through the owner's direct 2026-10-27 reply, partially supersedes its
TOKEN-only delivery/server-cancellation/proof route with Host-acquired exact
NN/DN service credentials and an operator-installed controlled DataNode cohort.
Read both before changing HDFS credential acquisition, expiry, delegation or
cleanup. The earlier canonical ADR bytes remain verbatim below the partial-
supersession preface; the proposal snapshot has a later acceptance preface.
Current proof is GSS-only, not mixed-client validation. [ADR-0225](../decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
selects the recommended 20-only algorithm policy under standing owner delegation;
its exact coherent qualification remains required. [ADR-0226](../decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)
selects bounded ordinary-file observed-witness validation; source qualification
remains open. [ADR-0227](../decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md) selects the configuration/activation
contract; its implementation/native gates and handoff #760 remain open.
[ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md)
and [HDFS Reader](../HDFS_READER.md) select the per-Job credential role, explicit
post-confinement delivery, cross-role funding and Host-correlated actual exit/
reap receipt. They partially refine ADR-0155/0167/0224/0226 without rewriting
earlier bodies; role/acquisition/loading/native gates remain unimplemented. Token-only task #769
is off the selected route, not passed; research/component checks create no root
dependency, production deployment authority or application/native capability.

[ADR-0230](../decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) and [Controlled DataNode](../HDFS_CONTROLLED_DATANODE.md) select separate stock/GSS listeners, fixed GSS READ_BLOCK dispatch, explicit endpoint mapping and shared server resource/startup/shutdown ownership. They preserve the client20-only/no-fallback and Reader contracts; the new server cohort is unimplemented and unqualified.

[ADR-0231](../decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md) records the
owner-accepted long-term controlled Java-base/paired-module/DataNode maintenance
route. Its exact delivery baseline and startup/update/coexistence/runtime/native
gates remain open; no experimental runtime or application capability is adopted.

[ADR-0297](../decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
and [ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
record the owner's 2026-11-19 direction for restarting remote storage. They
supersede the controlled DataNode, Reader and per-allocation accounting records
above: ADR-0225, ADR-0228, ADR-0230, ADR-0231, ADR-0248, ADR-0249 and ADR-0252,
and parts of ADR-0140, ADR-0220, ADR-0224, ADR-0226, ADR-0227, ADR-0232,
ADR-0235, ADR-0245, ADR-0250 and ADR-0293. Before any HDFS or remote storage work, read them and the
[restart plan](../research/remote-storage-restart-plan-20261119.md). The HDFS
guides describe the paused design until they are rewritten. Nothing is implemented.
