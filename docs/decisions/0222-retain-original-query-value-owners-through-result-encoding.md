**ADR-0222: Canonical retained Query value record identity**

> **Identity correction — 2026-10-27.** This accepted shared Query record was first
> written under provisional ADR-0220. Published main assigned that number to
> the HDFS route decision. ADR-0222 is the canonical identity; the complete
> originally accepted record below is preserved byte for byte, including its
> provisional heading and links. This correction changes no accepted policy.
> Code implementation and component verification remain in
> [draft PR #772](https://github.com/prisena/prisena/pull/772).
> Production Some-profile adoption, combined application qualification and native
> Query/row acceptance remain pending. This allocation adds documentation only.

Original accepted body SHA-256: `ae235494b5e41ff316517461c197b7348074e124ef274e44ece117563d368ab5`.

---

# ADR-0220: Retain original Query value owners through result encoding

- **Date:** 2026-10-26
- **Status:** Accepted for the shared value-lifetime prerequisite; component
  verification does not adopt a table provider or qualify native rows.
- **Scope:** Query retention, SDK guard handoff and Worker Results encoding.
- **Related:** ADR-0198, ADR-0200–0203 and ADR-0216 remain intact. ADR-0216
  separately owns prepared descriptors and reap-bound Worker scratch.

## Context

A blocking producer can stop and release its local batch leases while a Query
retainer still owns cloned or sliced Arrow arrays. The Worker also releases its
provider, guard and Query runtime before final Results IPC encoding. Holding a
payment only in a producer-local vector or source guard therefore cannot cover
these later values. An empty result still owns a schema and encodes that schema.
Source quiescence, value last-Drop and original Job account-zero are separate
barriers; keeping a source or runtime alive to delay payment would obscure them.

## Decision

Add a cloneable `RetainedValueOwner` in `prisena-query`, erasing an existing
`Arc<T: Send + Sync + 'static>` without allocating a second wrapper. It holds
only previously admitted payment/schema/value state. Its original concrete
allocation and Arc controls must be funded before construction, with concrete
value fields dropped before their payment fields. Cloning shares
that original hold and creates no allowance, source authority, final verification
or replacement Task identity. There is no global owner registry or remeasurement
of the physical plan.

The additive SDK `QueryTableGuard::retained_value_owner` returns an optional
clone of that original value-only hold. Existing guards default to None; wrappers
must forward it. A Some implementation must not smuggle its source, guard,
Session, TaskContext, old Job/Open runtime or read-capable store into the hold.
Original payment/account state can survive independently without retaining those
operational resources. This contract changes no production format's row authority.

The Worker acquires the hold before SQL/schema/planning and forwards it to the
additive `prepare_datafusion_run_with_value_owner`. Preparation groups its DataFrame before the owner in one private input before
creating its async future, and retains the owner as its first local once polled.
This preserves value-before-payment Drop even on a never-polled future, as well
as errors, unwind and canceled planning. It clones the original hold into
`RowRetainer::with_value_owner` before schema measurement. `finish` moves it
into `RetainedRows`, whose schema/batches drop before the hold. Whole-batch
clones, prefix slices, cell truncation, trimming all rows and an empty-result
schema keep that same hold. Results encoding borrows the retained owner through
schema, batch and stream-finish writes; encoding failures also release values
before their payment. Public raw schema/batch access does not transfer the hold.

Keep existing source stop, actual producer/runtime drain and Required final
source verification before result publication. A failed final fence publishes no
Results. The value hold may survive those source barriers until bounded encoding
finishes or fails. All value holds and owning errors must then drop before the
original account-zero check and terminal publication. Source descriptors and
Worker scratch retain ADR-0216's independent cleanup/reap rules.

This is a retainer-owned P/schema/value lifetime seam, not a buffer-attached W
bridge. A bare Arrow array, SchemaRef or other alias escaping the retainer needs
its own original covering ownership through last Drop. Each future physical
reader must attach original W to every escaping buffer alias, admit its exact
allocation/control/error overlap, and preserve the actual closed source cohort.
This API alone supplies none of those proofs or any COW/MOR row capability.

## Consequences and verification

Existing callers keep the original preparation/retainer APIs and None behavior.
The opt-in handoff does not change wire types, result limits, SQL semantics,
source/Task identity, dependency selection or memory ceilings. `encode_to` accepts
a caller-owned writer so real writer failures exercise the same production IPC
path without malformed Arrow values or a simulated encoder failure.

Focused tests must cover original payment retention after real Query context and
source-guard retirement; cloned/sliced rows; trim-to-empty and typed empty
schema; actual schema/batch/finish writer errors; planning and execution failures;
unpolled preparation; interrupted drain; guard failure; exact-plan-before-payment Drop; bounded frame
failure; and original account-zero after the last retained hold. These are
component/lifecycle gates. Full source-bound application/feature, native Query,
source closure, original P/W budgets and each provider's own row acceptance
remain required before adoption.

## Alternatives and revisit conditions

Keeping the whole guard/provider/runtime alive confuses source quiescence with
value ownership and permits cycles; reject it. A producer-local lease vector
cannot follow downstream retained aliases; reject it as the handoff. Copying all
rows or recharging a reconstructed plan changes payment and value behavior;
reject both. Revisit the public raw extraction surface if a caller needs owning
result extraction, rather than presenting bare aliases as automatically covered.
