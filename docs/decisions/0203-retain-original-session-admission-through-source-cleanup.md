# ADR-0203: Retain original Session admission through source cleanup

- **Date:** 2026-10-23
- **Status:** Accepted for optional covered Session retention and current native
  Delta metadata; scoped implementation/resource/native evidence is in the
  [report](../research/covered-session-admission-acceptance-20261023.md).
- **Scope:** Opt-in SDK covered Session publication and current metadata-only
  Delta retention; no row provider, Preview class or production ceiling change.
- **Related:** ADR-0189, ADR-0200, ADR-0201 and ADR-0202 remain intact.

## Context

Removing a Session lookup can overlap queued or running work holding its Arc.
Runtime source retirement/cancellation is immediate, while adapter cleanup and
actual reader Drop are separate. Returning SessionAdmission credit at lookup
removal therefore cannot cover every surviving metadata/FD owner. An unrelated
capture report, buffer lease or second reservation is not that original bill.
Ordinary File close with a retained Run already preserves its Session through
Host reference counts; that behavior remains correct and unchanged.

## Decision

Add opt-in covered publication beside the existing legacy SessionStore path.
One original SessionAdmission record has a plain Legacy/Owned mode. Move its
existing owned reservation into one private, non-Clone committed token; never
reserve a second time. One Arc<CoveredSession<S>> owns format value S before
that token. Actual Arc clones extend the same bill, not its capacity. The
counter map owns no Session/store/provider, so the graph has no return cycle.
No second per-Session Arc, mutex, hold registry or independent allowance is added.

The original unsealed Open CaptureRuntime prepays all new source-owned storage
before construction: the selected exact single-Arc wrapper/header/padding and
three Session-id String payloads plus Window payload. S already has its own
complete source/semantic/inline audit; do not count its former Arc header twice.
Use checked Layout arithmetic and exact requested String capacities, then
independently remeasure actual bookkeeping and native S. Apply the unchanged
frozen Session/process limits to the full audit. BTree nodes/splits, existing
bounded cleanup copies and shared framework/bootstrap state retain their SDK
bookkeeping boundary; no source buffer or new owned ID payload is hidden there.
This is a bounded component account, not whole-worker heap or RSS.

An unpublished move-only owner holds all prepared keys/Window/the same covered
Arc and a temporary clone of that same Open capture control. Native code
independently remeasures S, drops construction working reservations, seals the
original capture and runs its final current Job/source gates. Publication
requires that exact original sealed full audit, original ledger/record identity
and duplicate check, then only moves ownership into the store. It constructs
no new String/Arc and does not reserve again. The temporary capture control
never enters the published Session/token, so no Open Job/deadline survives there.
Failures preserve original capture/admission causes and keep the original bill
through actual value cleanup. A canceled/expired capture may roll back its
temporary payment before publication drops, but cannot admit later reuse; a
normal seal refuses outstanding reservations. Do not claim all failed calls
have one destructor order or turn rollback into another allowance.

Lookup removal and runtime source revocation remain immediate and independent.
Every queued/read-capable task retains the actual covered Arc before scheduling
and through reader/decoder cleanup, releasing its source activity last. A naked
Arc of input or an identity-only read scope grants no covering Session ownership.
Already held descriptors grant no read after current source/Job revocation.

Drop original paid store keys before a final covered value/token on Session
and owner removal and whole-store destruction. Run format destructors outside
the store lock; do not rely on undocumented container key/value Drop order.
The token refunds only after S/metadata/FD cleanup. Public legacy release cannot
remove an Owned record; repeated/wrong-store cleanup cannot refund it behind a
live token. Admission-ledger poisoning stays conservatively charged/refuses new
admission; never clear unknown state to recover capacity. Destroying actual
entries from a poisoned store does not require recovering a poisoned ledger.
The token's own logical-RAII destruction epilogue is not proof that its inline
header/ID has already physically deallocated; no RSS claim follows from zero.

Legacy APIs and their immediate-refund semantics remain available; opt-in
Delta publication uses the original capture/metadata/descriptor profile.
Source quiescence, original Session retention and independently paid value/error
last aliases are separate fences. Output buffers do not retain a read-capable
Session merely to retain values. Actual Query account-zero and runtime join
remain mandatory and unchanged. Source retention grants no provider/row authority.

## Verification and remaining integration

Require same-original-record/last-Arc tests, mixed mode/wrong owner/duplicate/
rollback/poison and lock-free destructor checks; exact/one-less original capture,
selected Arc/String requested Layout including padding, independent remeasurement
and original exact seal. Prove original paid keys die before refund rather than
folding avoidable payloads into the token epilogue.

Use actual submitted TableRoot Jobs for running and genuinely queued one-slot
closures across Session/process release. Lookup/source permission must disappear
while original credit/FD remain held; a second actual Open at tight admission
must refuse until real cleanup, then succeed in the same epoch. Preserve prior
source-fence assertions, actual account-zero and native FD observations. A real
Delta Open canceled after capture/seal/publication must reclaim orphaned original
credit and allow native retry. Run full automated/strict/selection gates and
fresh scoped native File/Run/FD/quit regression at a fixed source/build.

Full table source/Session binding, Preview resource policy, complete metadata/DV/
provider/normalizer admission, production P/W profiles, Delta Preview/SQL, Iceberg
and migration closeout remain required. This lifetime prerequisite completes none
of those separate capabilities.
