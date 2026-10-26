# ADR-0220: Retire Query values after owned consumers

- **Status:** Proposed implementation candidate. Focused SDK/Worker component
  tests and affected all-target strict checks pass; broad and native adoption
  remain separate. No new reader, allocation profile or row capability is
  accepted by this record.
- **Date:** 2026-10-26
- **Related:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  [ADR-0180](0180-give-every-accepted-query-run-its-own-run-tab.md),
  [ADR-0198](0198-fund-current-query-source-planning-and-execution.md),
  [ADR-0202](0202-prepare-one-actual-query-context-before-provider-binding.md).
  The native development risk remains separately proposed in
  [ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md).

## Decision

Add an optional SDK `QueryTableGuard::value_retirement` hook, defaulting to
absent. It returns one current-Query `QueryValueRetirement` owner containing
only paid value/control/account state. It retains no readable Session, source
provider, TaskContext or runtime. Existing callers keep their source and Query
behavior through the absent default.

Capture the owner before binding admission/planning and preserve it until the
entire owned Query continuation has returned encoded bytes or unwound. That
continuation owns the actual prepared context, aggregate source guard, exact
executed plan, runtime, retained Arrow Results and encoding inputs. Source stop,
producer drain, final Revision validation and exact-plan metric capture keep
their earlier order. They do not wait for retained Results to die.

Invoke `retire_after_consumers` after that continuation has dropped its output
arrays and joined its actual runtime/producers, before publishing the encoded
result and before the existing account-zero fence. Use the same scope on
binding/planning failure, execution error, cancellation, encoding error and
panic. A body-local stop guard requests source stop before runtime captures
drop during unwind. Preserve the original work panic by resuming it after
retirement, keeping the Worker's existing panic/evidence policy.

The opt-in path requires the original authoritative Query memory account.
Its callback must not wait indefinitely, create a replacement allowance,
construct late source work or claim source verification. A callback refusal or
panic poisons that account **before** dropping retirement owners. Existing
ledger semantics preserve the last trustworthy charged counts, refuse later
growth/shrink/unregister, and make the runtime's account fence shut down the
Worker before terminal result publication. This is an integrity failure,
not a successful account-zero or an ordinary retry on a healthy epoch.

## Why the separate fence exists

Source quiescence precedes consumer death: a fully drained Query can retain
Arrow arrays for Results encoding. Releasing original working admission when
the producer or source guard drops can therefore return credit too early.
Waiting for those arrays inside final source validation would deadlock the
successful Query that still owns them.

Nor does `Weak::strong_count() == 0` alone prove physical control retirement:
the last Arc drops its payload before freeing its control node, and a nested
Arrow owner says nothing about its enclosing Bytes node. A reader can instead
retain bounded strong Buffer/Array anchors, determine unique ownership through
the selected public APIs, destroy those nodes synchronously while the original
payment is still held, then return their debits. Such a reader still requires
its own exact source/cohort/Layout/allocation/alias proof. This neutral hook
implements none of that proof and creates no P/W capacity.

The existing engine/framework control boundary remains authoritative. Source,
queued Arrow and dynamic error payloads cannot be hidden in it. Any reader's
additional header/control boundary must be explicit in its owning policy;
this record does not enlarge the exclusion or make native heap/RSS claims.

## Remaining gates

The focused SDK all-feature adapter suite passes three tests. The selected
Worker suite passes eight synthetic retirement tests with a real original pool
reservation, Arrow consumer/raw-alias release, cancellation, encoding failure,
binding refusal, original work panic, callback panic/refusal and actual runtime
cleanup ordering. SDK all-feature and selected Worker all-target strict checks
pass. This is a component subset, not a full SDK/Worker matrix or native smoke.
The initial disk-guard stop occurred during dependency compilation before any
tests and is not counted as a test failure or result. The resumed run reused
those partial artifacts; no DuckDB feature or native core was compiled.

Broader existing-caller tests and native regression remain required after
integration. Component hooks and synthetic values select no production reader;
native rows and complete budget/control qualification remain separate adoption
gates. The [verification record](../research/query-value-retirement-component-verification-20261026.md)
keeps exact command/source cohorts and remaining gates.
