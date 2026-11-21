> **Proposed partial exception — 2026-11-21.** [ADR-0296](0296-pilot-a-development-worker-memory-ceiling.md)
> would allow an M4 Preview profile to omit prior payment for enumerated
> operation-local decoder or staging scratch. Original retained owners,
> join, account zero and terminal retirement stay within this record. The
> full accepted contract applies through M3.

# ADR-0204: Retire local LiveRead accounts before terminal capacity

- **Date:** 2026-10-23
- **Status:** Accepted for the optional runtime mechanism, with no production
  opt-in. Fixed-source implementation/native evidence and the separate existing
  filtered-join limitation are in the
  [report](../research/local-live-read-account-acceptance-20261023.md).
- **Scope:** Optional engine-free local LiveRead Job resource lifecycle. Every
  current product/development adapter remains unselected; no Preview engine
  profile, row provider or numeric production ceiling is adopted here.
- **Related:** ADR-0142, ADR-0169 and ADR-0198–0203 remain intact.

## Context

Existing Preview operations use LiveRead scheduling and bounded result frames;
Query alone has a runtime-owned engine reservation account. A table Preview
needs original planning/execution reservations on its actual pool without
silently inheriting Query settings, cohort units, Run evidence or timeouts.
Returning an ordinary failed Preview while a local pool still owns memory would
release its slot and allow repeated failures to accumulate surviving pools.
Checking only reserved bytes misses registered zero-byte consumers. Checking
zero without sealing also permits a late handle to reserve before retirement.

## Decision

Add one optional compiled finite local resource profile for declared LiveRead
operations. Resolve trusted adapter hooks once outside runtime/account locks,
against the validated operation declarations; reject other classes/execution
permits and incompatible profiles in one Worker. The profile supplies a finite
per-Job reservation limit and maximum active local Jobs. Current adapters use
None. This chooses no product default, setting, format enumeration, wire field,
engine dependency, source permission or total-memory guarantee.

Each selected actual start holds both the ordinary LiveRead slot and its fixed
local slot. Existing Window FIFO/rotation, nonpreemptive settings changes and
Query cohort/weight behavior remain intact. Awaiting credentials holds both
slots. Queued work has no local account. One unique runtime-owned account lives
in its JobRecord; only actual launch issues cloneable memory handles. Handles
carry no runtime, Session, provider, store or source back-reference and cannot
construct, reset, rebind, seal or retire an account.

Use one mutex for the account's consumer registrations, truthful byte/peak
book, persistent fault and lifecycle: Unlaunched, Open, SealedZero, Closed.
A started but unlaunched credential wait can retire empty without inventing an
execution. After actual adapter task join on every outcome, the runtime must
atomically verify zero bytes and no registrations and seal the launched account
before result preparation. Sealing prevents registration/growth from reopening
it. Terminal retirement validates the sealed state and closes once before
returning either slot. Prevalidate all counter decrements first; failed cleanup
preserves capacity and terminates the actual Worker epoch instead of publishing
an ordinary reusable terminal/result. Unique owner Drop without retirement also
terminates the epoch; it never manufactures zero or refunds a live account.

Fallible capacity refusal changes no counts. Duplicate/unknown consumer IDs,
invalid lifetime, overflow/underflow or lock poison preserve the last trustworthy
counts and permanently fault. A stale mutation after seal/close faults the epoch.
Signal the existing Worker shutdown token after unlocking; account methods do
not call runtime/plugin/source code under their locks. Inert handle clones can
outlive close without acquiring capacity or source permission.

An engine's infallible grow must remain honestly counted even above the finite
profile. A local profile overrun records that growth and fences the epoch; it
is not a proof that transient reservation never exceeded the configured limit.
Future pool adoption must prove accepted constructors/operators' growth and
source P/W overlap or state its admitted finite envelope. Existing Query
infallible overcommit and its cohort policy remain unchanged.

This is bounded reservation bookkeeping per Worker, not whole-heap or RSS.
Original source/decoder/error/Arrow ownership still requires its own prior
payment and last-alias cleanup. Existing framework account/bootstrap allocation
is explicit infrastructure, not an allowance for unpaid plugin payloads.
Detached result bytes retain their existing unclaimed-result budget; this
mechanism adds no Run, evidence or public Query resource reading to LiveRead.

## Alternatives and consequences

Sharing Query admission would couple Preview to Query UI settings, cohort
draining and execution weights; that is a separate product-policy decision.
A second Query ledger would misrepresent local work and duplicate cohort state.
An adapter-owned allowance or zero check after slot release cannot fence leaks.
The chosen account makes real runtime retirement authoritative while leaving
engine context/pool composition and actual numerical profile adoption separate.

## Verification and remaining integration

Exercise actual submitted Jobs, including two independent Windows, fixed-local
and ordinary LiveRead gates, awaiting credentials, queued cancellation, policy
decrease and Query coexistence. Prove success/error/panic/cancel cleanup, actual
join before successor start, zero-byte leaks, nonzero leaks, stale mutation
between seal and result finalization, poisoned state and truthful infallible
overrun. Failed accounting must retain slots and fence the real epoch.
Primitive tests cover exact/one-less growth, rollback, checked arithmetic,
registration identity, seal races and unique close/owner Drop. Preserve Query
transaction/overcommit tests. Run full affected automated and native caller
regressions at fixed source and paired build.

Actual DataFusion pool/context lending, production M/P/W/threads/concurrency,
provider constructor/grow admission, source final gates and rows-frame alias
cleanup remain later gates. Delta Preview/SQL, Iceberg and migration closeout
remain required. Passing this mechanism's tests grants none of those capabilities.
