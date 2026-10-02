# Parquet plugin SDK completion record

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

S00–S05 and S07 completed locally on 2026-09-26; S06 is explicitly deferred.
The [final acceptance report](parquet-plugin-sdk-acceptance-20260926.md)
binds automated/native evidence to the four exact candidates. The
[SDK guide](FORMAT_PLUGIN_SDK.md) is the current authoring interface; the
[composition contract](FORMAT_PLUGIN_COMPOSITION.md) owns scope and lifetime.

| Package | Disposition | Implemented outcome |
| --- | --- | --- |
| S00 | Complete | ADR-0154, frozen fixtures, baseline and hook ownership inventory |
| S01 | Complete | Strict plugin-owned conformance drivers and independent all-capability `parquet-auditor` |
| S02 | Complete | Typed minimum source view, optional capabilities, associated Session/File/Run types; basic and verifier migrated |
| S03 | Complete | Full Parquet migrated; one permanent internal mounting/type-erasure adapter; no temporary complete-plugin fallback |
| S04 | Complete | Declaration-only public SDK identity, per-plugin canonical wire profiles and independent exact artifact receipts |
| S05 | Complete | Bounded opt-in Workbench retention accounting; 72 native Query samples, three lifecycle batches per composition, explicit regression rule |
| S06 | Deferred | No SDK-specific orphan lease or Workbench leak demonstrated; no generic disposer or eviction introduced |
| S07 | Complete locally | Four ordinary build/verify candidates, automated and native matrix, authoring guide and evidence archive |

Public SDK identity is `frontend.parquet.v2`; private wire profiles use the
producer's `.schema2` identity. Authored manifests declare the current profile,
and regeneration updates derived digests. Runtime/build admission rejects stale
or mixed identities. The explicit build-selection V1 mapping for development
configurations is separate from retired SDK profile authoring.

The remaining adapters are deliberate: development formats, table-owned
Parquet children, producer-less Browser Mock and synthetic tests. They are not
unfinished complete-Parquet migrations. Other-format state/private-child
migration and an unknown-format extension proof remain separate work.

Workbench references can retire while the native Host retains delivered
snapshots until owner teardown. S06 did not change that policy or prove a
constant-memory bound. The local latency investigation rule is not a release
SLA; signing, notarization, remote-release, x86_64 native UI and a complete new
visual matrix remain separate acceptance scopes.

Traceability:

- [ADR-0154](../decisions-archive/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
- [Mature-project comparison](plugin-architecture-mature-projects-20260926.md)
- [S00 baseline](parquet-plugin-sdk-s00-20260926.md)
- [S01a checkpoint](parquet-plugin-sdk-s01a-20260926.md)
- [Original execution checklist](parquet-plugin-sdk-plan-history-20260926.md)
- [Final receipts and raw samples](parquet-plugin-sdk-20260926/sha256-manifest.json)

The original checklist is history, including its temporary adapter and proposed
interface sketch. Current commands and diagnostics are documented in the SDK
guide and [Application Build Plan](APPLICATION_BUILD_PLAN.md). No commit/push
or release acceptance is implied by these records.
