# ADR-0154: Narrow complete-plugin authoring and distinguish contract identities

> [!WARNING]
> **Superseded by [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the typed authoring SDK remains and is generalized beyond Parquet; the three contract identities (public declaration fingerprint, private wire profiles, exact receipts) are replaced by one build identity. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted for staged execution on 2026-09-26 after the owner's
  instruction to begin the [SDK execution plan](../research/PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md).
  S00–S05 and S07 subsequently completed locally on the same date; see the
  [exact-candidate acceptance report](../research/parquet-plugin-sdk-acceptance-20260926.md).
  S06 is deferred. This is not release/distribution acceptance.
- **Refines:** ADR-0151 and ADR-0153; Parquet plus necessary shared interfaces.

The independent Open-only plugin still constructs empty full-Parquet evidence
and implements unused I/O hooks to satisfy the legacy frontend interface.
Meanwhile, its frontend contract identity changes with the default plugin's
implementation. These dependencies increase the knowledge and coordinated
edits needed to maintain an otherwise independent contribution.

Complete Parquet plugins will use a dedicated typed authoring interface with
mandatory minimum Open/File behavior and optional Metadata Preview, Data
Preview, Query/Run and Generate contributions. Manifest facts remain the
declaration authority. A one-page File can use bounded framework navigation
defaults. An absent capability supplies no fake successful evidence or empty
loader. Session state, File state and decoded Run type remain associated on
the author side; only generated registration erases them. Workbench-owned
slots and native authority/lifetime checks remain unchanged. Named legacy
adapters retain their development-format and table-child role.

Public interface identity, each plugin's private wire-profile identity and
exact build/artifact identity have separate inputs and meanings. Public
identity will cover the exported contract closure and semantic revisions,
rather than default renderer implementation. Private profiles will bind their
own canonical schemas and behavioral/bounds revisions. Existing closed source
and artifact receipts continue binding exact frontend/backend composition;
this introduces no runtime version negotiation or acceptance of mixed builds.
Shape hashes cannot prove semantic compatibility, so bounded validators and
negative wire fixtures remain required.

The common real-package conformance suite owns authority, lifetime, process
failure and publication scenarios. Test drivers belonging to each plugin own
valid private requests and result oracles. A declared capability without an
oracle fails conformance rather than logging an unverified successful result.
An absent capability must reject work. Non-shipping fixtures may provide
deterministic test controls; shipping authority does not gain such controls.

Retention accounting observes existing owners and references. Encoded bytes,
unique logical results, reference reasons and OS memory are distinct measures.
Closing a Latest Run Tab can leave its result held by the Session. Worker loss
invalidates live I/O without retiring delivered Run presentation. Any helper
or optimization follows measured evidence and preserves these semantics.

**Trade-off.** Making the legacy interface increasingly optional would retain
format-specific knowledge and postpone errors to registration. A plugin-owned
external store would duplicate lifetime authority. The typed interface adds a
small explicit composition seam, while the three identity roles add schema
authoring discipline. Exact package validation still protects source/artifact
consistency, and an implementation-only edit can still invalidate a broad
build cache. Independent distribution, hot replacement, unknown formats,
eviction, persistence and global task admission remain separate decisions.

S02 may use one named pure lowering adapter while full Parquet migrates; S03
must remove it. S04 changes derived identities and all affected generated
bindings as one source/build migration. Check/build/runtime admission stay
strict throughout. Rollback is a source revert with regenerated/rebuilt exact
artifacts, never fallback, replay or private-state migration.

The S05 native experiment found existing owner-lifetime delivered-result
snapshots after the last Session reference; the native contract and regression
test explicitly preserve repeatable Fetch and delivered Runs after Worker loss.
Workbench ownership/lease counts retired correctly in three native batches and
50 deterministic cycles. S06 therefore introduces no disposer or eviction:
changing native result reconciliation is a separate lifetime/product decision.
The report retains the observed memory growth and makes no constant-footprint
or release-performance claim.
