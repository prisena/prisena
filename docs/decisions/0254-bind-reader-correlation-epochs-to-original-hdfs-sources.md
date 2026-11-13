# Bind Reader correlation epochs to original HDFS Sources

**Status:** Accepted, 2026-11-04, under the owner's delegated HDFS decisions.

The registry's actual Connection Revision is an opaque string, while the
existing private Reader `Correlation.connection_revision` is a nonzero `u64`.
We retain that fixed frame and define its historically named field as the
**HDFS Source correlation epoch**, never a numeric conversion of the registry
revision. The original native Source/Open owner mints it once and binds it
immutably to the complete `(connection_id, connection_revision,
credential_binding_id, source_reference)` tuple before Submit. This avoids a
lossy hash/truncation, a constant placeholder, and accepting a partition's own
fields as independent expected identity.

The native process uses a checked monotonic counter. Zero, exhaustion or an
unavailable original owner refuses; the counter never wraps or reuses a value.
Failures may consume a gap. Jobs on the same retained Source reuse its epoch;
Open Latest creates a new Source and a new epoch. This identity is process-local
and is not restored from configuration, a Browser lease, or a wire amount.
Copied tuple storage and control backing must be prepaid by that same original
Source/Open owner before construction.

The Worker independently retains the complete tuple and epoch from its original
authenticated Source import before accepting a Reader partition. Every relevant
correlation must agree with that retained input. The full opaque revision still
governs native current-Revision, revocation and Mount/Root ABA checks; this epoch
grants no source, credential, generation or payment authority and never replaces
those fences. Reader credential Generation remains the result of its own unique
post-Hello acquisition, not the earlier Activation observation's generation.

This decision clarifies an existing private field without changing Browser
contract bytes, budgets, Reader frame extents or product activation. Source
import, original funding, complete startup qualification, and native acceptance
remain the separate gates in [HDFS Reader](../HDFS_READER.md) and
[HDFS accounting](../HDFS_ACCOUNTING.md). Earlier accepted ADR bodies remain
unchanged.
