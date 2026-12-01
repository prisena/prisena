> **Arrow 60 follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes re-basing both complete inventories on official core
> `90e454aa51863afd0ad70dd92cf0a2aed1995e07` and provider
> `ef8b51f958f66cd62ca939cb9fe4328e6abdbfac`, which build on DataFusion 56 and
> Arrow/Parquet 60, with the checked patches re-applied to the new sources.
> The selection mechanism, Git-source patches and verification policy below
> carry over; the lock identities and cohort pins below describe the
> 2026-10-25 selection. Until it is accepted, the body below remains the
> selected snapshot.

# ADR-0212: Adopt inventoried official Iceberg core and provider for local read-only implementation

- **Date:** 2026-10-25
- **Status:** Accepted by the owner on 2026-10-25, for dependency policy only. The owner approved the concrete core/provider selection and continuation in parallel after verification. The approved proposal body below is preserved; implementation, compiled feature/Layout/P-C qualification and native acceptance remain separate gates.
- **Publication:** ADR-0212 was unoccupied in the retained/archive catalogs. Current selection and verification are recorded in [BUILD](../BUILD.md) and the [table plan](../TABLE_FORMAT_PLUGIN_PLAN.md). Earlier accepted records remain unchanged.
- **Scope:** Dependency selection for the existing local Iceberg development plugin; capabilities, production None, source authority and default product stay unchanged during adoption.
- **Related:** ADR-0003/0161,0188,0196/0199,0200–0203,0208,0209/0211.

## Context

The approved migration requires complete local read-only Iceberg inspection, bounded Preview and SQL. Current production exposes only selected JSON declarations. ADR-0208 accepts complete official core/property-macro/provider source inventories, checked normalization and actual TaskContext metadata-reader injection only in the excluded proof. That decision expressly leaves root dependency/native adoption separate. Its finite Complete OCF fixture scope and warmed artifacts do not fund production constructors or aliases.

The application already has affected/native Rust1.95 minimum and tested1.98.1 after ADR-0209/0211. Core/property macro require1.95; the provider has no declared package floor, and its selected core imposes1.95. Existing published DF55.1.0/Arrow-Parquet59.3.0/object_store0.13.2 and exact source pins remain current. The original upstream manifests contain unconditional feature effects; dependency defaults=false cannot erase them or grant source authority.

## Actual candidate and separate stage evidence

The original application lock is a509ea38a4f6dd038407f01fad8ce56b01cee5bfc5399cdd47187b60a4cbae37 (751 records). Root's source-only TMP I1 input materialized6293050c (809 records), then the initial unfiltered offline metadata exited101 on uncached Wasmgloo-timers0.3.0. That failure remains a non-pass. I1 locked/offline Darwin metadata succeeds0.388s with633 package/nodes. Actual unchanged application baseline metadata succeeds0.308s,575 nodes; original HEAD/status/lock remain unchanged.

Root independently copied I1 input, added only the provider manifests and actually resolved I2: success0.426s. Its locked/offline Darwin confirmation succeeds0.342s with634 package/nodes. I1→I2 adds onlyinventoriediceberg-datafusion0.12.0, no registry record and no removed identity. Final lock:

**604bf1526dd667cf6aa54f5dca11ed0da97e8c7eef3c317c0ca023c46fa690cf**.

The final810 records are773 registry+36 local+1 Git. All718 original external identities (717 registry source/version/checksums +original SQLCipher Git) and33 old locals remain. Exactly56 registry records and3 inventorypath packages (core0.10.1, property-macro0.10.1, provider0.12.0) are added. No old identity is removed. alloc-stdlib0.2.2 and0.3.0 remain;0.2.4 stays absent, so ADR-0211 needs no new exception. The reviewable Cargo.lock bytes come directly from the actual resolver, not hand editing.

## Actual feature and layout boundary

Same-command original app→I1 Darwin metadata shows eight existing package groups gain features: bigdecimal/num-bigint serde; crypto-common getrandom/rand_core; Parquet encryption; OCF complete-records/complete-native-deflate; reqwest0.12 json; Syn3 extra-traits/visit; UUIDv7. ApacheAvro0.22.0 is new withsnappy/zstandard. Parquet async and its previous codecs were already enabled; its encryption/ring edge is the new effect.

I2 additionally turns core features[] into[default] because the unchanged provider dependency enables defaults; the preserved core hasdefault=[]. This empty marker is real and must not be hidden by editing upstream manifests. It adds no operational feature. I2 otherwise changes no shared feature list and adds only nativeIceberg→provider among old nodes.

serde_json1.0.151's entire aggregate feature list (including preserve_order/raw_value/unbounded_depth), bothIndexMaps, Tokio parking_lot, tracing/tracing-core and patchedArrowAvro codec features are exactly unchanged relative to actual baseline Darwin metadata. Existing actual normal JSON compiler events already select preserve_order/IndexMap; unbounded_depth exists in a separate host/build unit. There is no newly demonstrated Map storage-feature switch.

Metadata still is not a compiler-unit/artifact/fingerprint or layout/P-C proof. New actual normal JSON/IndexMap/Number, OCF/Complete, Parquet/control/backend and consumer artifacts must be requalified. No source-derived original constructor allowance follows from a ceiling, finite96MiB fixture, post-allocation observation or warm cache. All public/unsupported Layout and source gates remain refusals until proven.

## Proposed decision

1. Select exact official core0.10.1 at`5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` and provider0.12.0 at`b641e5ebe9e92967499ae7e440ba10d7797712df` as root Git workspace dependencies with defaults disabled and root Git-source patches to the existing complete inventoried workspaces. The provider's original exact core revision uses the same core patch; property-macro0.10.1 remains its original sibling path. Preserve complete original manifests, archives, source/mode/symlink inventories, licenses and exact checked-source patches/verifiers. Do not replace published DataFusion/Arrow with Git/path sources.
2. Add only real native consumers' required direct edges: core, provider, exactApacheAvro0.22.0, existing neutralJSON and `prisena-ocf/complete-native-deflate`. Adopt this concrete manifest selection and actual final604bf152 lock, including exactly56 registry+3local additions. Preserve every current external source/version/checksum and existing source pin. Do not land unused pins merely to constrain a graph or create an unused feature escape. I1/I2 implementation and verification remain separate stages within this one dependency policy.
3. Permit unchanged upstream feature selection and the actual named shared effects above, subject to full exact selected source/compiler/artifact/Complete/backend/layout qualification before untrusted native use. Keep the core's empty default marker introduced by the provider. Compiled encryption/network/cache/codec code confers no encrypted, remote, catalog, raw FileIO or mutation authority. Do not erase upstream features, broaden an allowlist or weaken a refused gate to make integration pass.
4. Keep current affected/native Rust1.95 minimum, tested1.98.1, DF55.1.0/Arrow-Parquet59.3.0/object_store0.13.2, credential-vault/ORC/Avro/Delta pins and defaultParquet. No declared host metadata MSRV exceeds1.95, but undeclared floors remain and no actual1.95 build is claimed. Keep standaloneJSONleaf's truthful lower floor while official consumer stays native; later dependency changes must preserve truthful floors. Any future concrete identity/floor/source-policy conflict requires its own explicit decision; none is preapproved here.
5. Keep current JSON-only declarations and productionNone during dependency adoption. This decision supplies dependencies, not Complete provenance, constructor/P-W budget, manifest/data/delete/row/source capability or native acceptance. CurrentJob/Window/Session/revision and actual task/runtime/pool/frozen options, finite held descriptors, prior original payments, typed cause/alias lastDrop, real registration-stop-join, Required/final source fence, runtime join, coveredSession/FD release and actual Job accountzero remain mandatory separate gates. No raw metadata/cache/Apache/FileIO fallback is admitted by linking the official provider.
6. Preserve the full approved local read-only migration: complete Snapshot inspection, Preview/SQL and existing v1/v2 position/equality deletes, sequence/partition applicability and field-ID/schema evolution requirements, through the existing generic Document/Query/Run path. No new permanent restriction is introduced to declare intermediate metadata complete. Remote/catalog/tableGenerate/default-productpromotion remain deferred. Future implementation activates only capabilities whose actual gate passes.

## Validation required after policy approval

Resolution results are exact dependency evidence only. The initial unfiltered offline metadata failure stays recorded; Darwin metadata cannot be called all-target metadata or compile success. Before merging adoption/implementation, run exact original archive/source/patch/set/mode/tamper verifiers; independent locked null/native-Deflate tests and strict/source-artifact gates; exact actual application compiler/cohort/Complete/backend/requested-Layout/P-C/W/error/alias qualifications; all affected root workspace/strict/Worker-selection/Host/frontend/generated/source gates; independent Standards+Spec review and fresh paired confined/native compatibility. Record genuine I1 Snapshot and I2 Preview/SQL/delete/sequence/revision/cancel/drain/retained-Run/source-FD/Quit acceptance separately at real source/pairs.

The original application and both TMP source roots are unchanged by preparation of this draft/diff. Accepted ADR bodies remain immutable. If this decision is later numbered/accepted, update the index and add only an appropriate status/link preface where required; never rewrite ADR-0208's accepted finite source body or substitute policy approval for implementation acceptance.
