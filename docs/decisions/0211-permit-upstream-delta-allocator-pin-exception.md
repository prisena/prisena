# ADR-0211: Permit the upstream Delta allocator pin exception

- **Date:** 2026-10-24
- **Status:** Accepted by the owner on 2026-10-24, for policy only. The owner
  explicitly replied “批准 ADR-0211，验证后继续接入”. Actual dependency
  adoption, compiled feature/layout/resource verification and native acceptance
  remain required. The approved proposal body below is preserved.
- **Scope:** Supersede only ADR-0209 item 3's universal old-registry-identity
  preservation requirement for the single allocator identity below; retain item 1.

## Context

ADR-0209 selects the unchanged published deltalake-core =1.1.2 manifests while
requiring every previous registry identity to survive. Both published manifests
unconditionally pin alloc-stdlib =0.2.2. Controlled root resolution therefore
replaces the existing alloc-stdlib 0.2.4, and the attempted precise 0.2.4 selection
refuses the exact requirement. The two accepted constraints conflict literally.

## Decision proposed for approval

1. Permit only alloc-stdlib 0.2.4 → exact 0.2.2 as the exception to preserving the
   660 previous registry identities. Preserve the other 659 source/version/checksum
   identities. Broaden no other old identity exception through this decision.
   Old 0.2.4 checksum: `0e76a019e91224d279006ff972f1e984179a6e9feb050adba6ce8274aef23195`;
   selected 0.2.2: `94fb8275041c72129eb51b7d0322c29b8387a0386127718b096429201a5d6ece`.
2. Retain the complete inventoried core 1.1.2, its unchanged published manifests,
   archive identity, licenses and reviewed source patch. Introduce no parallel
   compatible-semver workaround, upstream-manifest edit or unused dependency pin.
   New alloc-stdlib 0.3.0/alloc-no-stdlib 3.0.0 belong to core's independent
   brotli-decompressor 6.0.0 line; existing Brotli 8.0.4/decompressor 5.0.3 use 0.2.2.
3. Keep DataFusion 55.1.0, Arrow/Parquet 59.3.0, object_store 0.13.2, tested Rust 1.98.1 and
   the affected engine MSRV 1.95; preserve credential-vault/ORC/Avro source pins.
   Retain every other ADR-0209 feature, authority, P/W, lifecycle and native gate.
4. Review every new package, edge and unified feature separately. Original upstream
   selection does not confer a general feature allowlist: serde_json raw_value /
   unbounded_depth and other metadata features need their own cohort/budget audit.

## Evidence and required gates

The provisional root lock has 749 packages/717 registry identities, SHA-256
b5338f750d10e1d54ebfc11e2231da3f79ea6816f26c54aa6a81064592aa9c1c.
659 old registry identities/checksums survive; only allocator 0.2.4 is removed.
Native-filtered metadata succeeds; the earlier full offline metadata failed on
uncached jni 0.22.4. The filtered graph has DF common backtrace off and Tokio
parking_lot on. Actual compiled units/artifacts and native acceptance remain unproved.

Cached published 0.2.2/0.2.4 HeapAlloc and StandardAlloc sources are byte-identical.
The production source delta is only 0.2.4's conditional forbid(unsafe_code) attribute;
the downgrade removes that compiler guard. Selected native metadata enables no
allocator unsafe feature. This comparison supplies no complete P/W or safety proof.

Before publication, pass complete locked source/cohort/feature/reader/strict gates,
actual SDK/control/channel/Notify/native-lock layout and allocator witnesses under
existing plus Delta selections, Complete OCF artifact/backend gates where selected,
and fresh paired/confined native Delta plus existing Parquet/ORC/Avro regressions.
A changed identity, feature, artifact or codec requires its own reviewed evidence.

## Alternatives and consequences

Retaining 0.2.4 would require abandoning the selected exact core or changing its
published manifest; neither is approved here. Two compatible-semver copies or an
unused pin do not resolve the published constraint. This narrow exception enables
continued verification; it grants no row declaration, native acceptance or promotion.
