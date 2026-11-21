> **Proposed partial exception — 2026-11-21.** [ADR-0296](0296-pilot-a-development-worker-memory-ceiling.md)
> would allow an M4 profile to omit prior P for enumerated construction
> temporaries dropped before provider ownership passes to Query. The actual
> context, published source control payment, stop and join stay within this
> record. The full accepted contract applies through M3.

# ADR-0202: Prepare one actual Query context before provider binding

- **Date:** 2026-10-23
- **Status:** Accepted for the shared Query preparation prerequisite; source and
  affected native acceptance are recorded in the
  [report](../research/actual-query-preparation-acceptance-20261023.md).
- **Scope:** Shared Worker Query preparation and all-outcome source stop;
  no application table provider, Preview resource class or production ceiling.
- **Related:** ADR-0180, ADR-0195, ADR-0198, ADR-0200 and ADR-0201 remain intact.

## Context

Native table binding must admit original planning P before constructing metadata,
deletion vectors, read controls and provider payloads. Creating the real Query
pool after binding makes that impossible. A replacement context or runtime would
not establish the actual execution identity. Binding can also start asynchronous
or blocking work before it returns a table; successful final validation alone
cannot stop work on failed binding, planning, cancellation or unwind.

## Decision

Prepare the existing one owned Query runtime, DataFusion SessionContext and its
one retained TaskContext before synchronous provider binding, using the Job's
frozen settings and actual optional local/Worker memory account. Lend that exact
TaskContext and runtime through borrowed QueryTableRequest fields. Binding runs
on the existing blocking adapter caller, outside a Query runtime block_on future;
asynchronous native preparation uses the lent runtime. No second executor,
Session, pool, settings policy or admission weight is introduced.

Use that same prepared Session for registration, read-only SQL and physical-plan
preparation, and the retained TaskContext Arc for drain. Preserve one physical
plan and its exact terminal-evidence Arc. Providers/readers may borrow context
during binding but retain only admitted values and Weak resource identity, never
a strong TaskContext/RuntimeEnv/runtime cycle. Full Session identity and source
authority remain separate from funding's resource check.

Add synchronous idempotent QueryTableGuard.request_stop. It closes new source
work and wakes checkpoints before runtime cleanup on every outcome, without
joining work or consuming the unique successful final-verification token.
Implementations keep this stop path nonblocking and normally allocation-free;
wrappers forward it. Legacy guards may use the default no-op when they own no
stoppable source activity. ORC/Avro forward to their existing SourceDrain;
successful final validation still awaits close_and_wait and reports its errors.

The Worker wraps returned tables with a stop-on-Drop owner and explicitly stops
before shutdown/settlement. This covers invalid metadata, test-control early
returns, planning failure/cancel, drain failure/panic/cancel, final failure and
unwind. Before a table exists, a native binder owns its own admitted binding
attempt: its Drop stops registered work, transferring that duty to the returned
guard only on success. Real runtime join remains the independent outer barrier;
dropping an awaiter or requesting stop is not proof of cleanup.

Source quiescence can precede paid Arrow/Bytes/error alias release. Existing
bounded encoding and original account-zero terminal checks remain mandatory.
New source-owned capture/provider/guard storage is prepaid from the same P;
opaque engine/task bookkeeping retains its existing runtime boundary. This
change adopts no table source, original Session admission hold or Preview policy.

## Verification and remaining integration

Require actual submitted-Job probes for original P before constructors, local
and Worker refusal, exact Session/runtime/pool/options and retained TaskContext
identity, fresh self-join scans, binding error/panic/cancel, invalid metadata,
planning/final failure, pending asynchronous and running blocking cleanup,
account-zero and subsequent normal admission. Retained metadata queries and
read-only SQL remain covered. Label these ordinary-file lifecycle probes;
ADR-0201 separately verifies real TableRoot/source activity. Neither alone is
native production composition.

Run generated registration, full workspace/strict/selection gates and fresh
affected native Query/cancel/recovery/retained-Run/source-FD acceptance at a fixed
source and paired build. Complete original Session retention, Preview accounting,
metadata/DV constructor admission, provider/dependency policy, production limits,
Delta Preview/SQL, Iceberg and migration closeout remain required.
