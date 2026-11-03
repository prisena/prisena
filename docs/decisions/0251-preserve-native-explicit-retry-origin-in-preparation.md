# ADR-0251: Preserve native explicit-retry origin in preparation (CR-6)

- **Date:** 2026-11-03
- **Status:** Accepted for this contract by the coordinator under the owner's
  standing request to finish the Storage Browser/HDFS work and the
  [execution plan §5.2](../research/storage-browser-execution-plan-20261029.md#52-共享文件规则)
  single-CR process. Producer and HDFS behavior adoption remain separate.
- **Supplements:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md)
  and [ADR-0238](0238-revise-storage-browser-contract-v2.md). Their accepted
  bodies remain unchanged. [ADR-0246](0246-retain-prepared-work-through-storage-browser-rejection.md)
  still governs rejected Ready ownership and actual retirement.

## Context

The Core can validate a native ExplicitRetry and queue an InitialEnumeration
with ForegroundDirect scheduling. Those two fields also describe other work;
neither proves that the user explicitly requested a retry of limited coverage.
In the coordinator's HDFS native acceptance, a refresh receipt was accepted
following the 5,000-entry limit, but the Driver rejected the resulting ordinary
preparation before acquiring another credential. Recovering provenance from
purpose or class would also authorize work without that native decision.

## Decision

1. Add crate-private, native-only `PreparationRetryOrigin` with `None` as its
   default and `NativeExplicitRetry` as its sole positive value. Each
   `PreparationRequest` carries `native_retry_origin`. The enum and request
   have no serde/schema implementation and are neither WebView inputs nor
   persisted settings. Wire v2, DTOs, schemas and generated types do not change.
2. `None` records the absence of native explicit-retry provenance. Foreground
   scheduling, InitialEnumeration, restored interest, ordinary refresh recovery
   and source-created work cannot synthesize the positive value. Only the
   Core's validated native ExplicitRetry path may assign it to that particular
   request, after all fallible funding, admission, enqueue and probe steps have
   succeeded, before moving the request into Pending. A failed attempt cannot
   leave a reusable retry permission or enable automatic work.
3. The positive value accompanies InitialEnumeration with ForegroundDirect.
   It records the origin of that request, not a source/credential grant, a
   general capability or a replacement for current Binding, owner, acquisition,
   rate, deadline and limit checks. Consumers must reject mismatched use; the
   HDFS behavior follow-up will consume the origin with that pair. It preserves
   the separate existing RequalifyLimitedScope path and its time gate.
4. Pending, cloned requests and Ready retain the original origin. The existing
   original/effective preparation admission rejects either direction of
   substitution as Protocol. It invokes the existing CR-4 rejection route:
   original cost and payment remain with unfinished work until actual exit;
   a timeout, local Drop or failed delivery is not retirement.
5. CR-6 sets every current production and fixture constructor to `None`,
   including Core and SFTP/FTPS Root Check. Contract tests may construct both
   values. The subsequent behavior change alone enables the validated producer
   and HDFS consumer; an HD-6 constructor not yet in this base must also acquire
   the explicit `None` field during integration. No freshness or source-kind
   mapping changes here.
6. This fixed scalar allocates nothing and adds no credit, quota or timeout.
   Existing native quotes using `size_of::<PreparationRequest>()` or enclosing
   types continue to use the compiled layout before allocation. The existing
   lease/control reservation and source bounds remain unchanged; tests compare
   actual Pending/request/Ready shapes with the existing control headroom.
   This does not claim a new whole-native heap/RSS proof.

## Alternatives and verification

Inferring the origin from purpose/class loses the distinction above. A WebView
retry flag would put provenance on the wrong side of the boundary. An opaque
reusable grant would add a second authorization lifecycle to a request-local
fact; a two-value native enum is sufficient inside the existing trusted Core.

Contract tests cover the default, cloning, Pending carriage, unchanged control
headroom, and both directions of Ready tampering. The real runner/reaper tests
hold the original owner across refusal, closed delivery and delayed exit.
Full Core tests, workspace all-targets strict Clippy, fmt, wire zero-drift and
Host graph checks validate the migration. Source/native HDFS refresh acceptance
belongs to the later producer/consumer change; these tests do not replace it.
