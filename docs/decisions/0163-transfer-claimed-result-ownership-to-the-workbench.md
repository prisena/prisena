# ADR-0163: Transfer claimed result ownership to the Workbench

> [!NOTE]
> **Extended to Run Evidence and amended for Query by
> [ADR-0181](0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md).**
> A Run's delivered evidence belongs to the Workbench as its Results do. A
> Query whose Results were fully decoded installs even when its Worker is lost
> before the acknowledgement, so a receipt is no longer required for that
> case. Implementation pending.

> [!NOTE]
> **Retirement replaced by
> [ADR-0168](0168-carry-each-connections-jobs-on-one-ordered-channel.md).**
> There is no submission retirement any more: a Window forgets a Job once
> nothing about it is left to settle. The bounded settlement receipt below
> stays and answers a retried acknowledgement or discard after that.
> Ownership transfer is unchanged.

- **Status:** Accepted for the owner-requested plugin reliability work
- **Date:** 2026-10-02
- **Extends:** ADR-0142 and ADR-0155 result acknowledgement and retirement;
  preserves Session producers, Window authority and immutable delivered Runs

## Context

The WebView fetches a bounded result once, decodes it and acknowledges it.
Its Workspace already owns the decoded Document, Preview or Run; detached
Editors project that same owner. Nevertheless the native Host retained every
acknowledged result's original bytes until Window teardown, including every
Preview page. No production consumer requires a second native copy of those
delivered results. The resulting growth is independent of the frontend's
bounded rows windows and of closed Run Tabs.

Removing those bytes alone would leave acknowledgement reconciliation unsafe:
the native facade can retire the Job before its receipt reaches the WebView.
A retry after a lost receipt must not attach another Session, republish output
or require the payload to be fetched again.

## Decision

Successful acknowledgement transfers the result's ownership to the Workbench.
The Host releases its fetched raw bytes after the decoded result is accepted,
including Open, rows, Query and Generate payloads. Fetch remains repeatable
before settlement; it is unavailable after settlement. The frontend fetches
and decodes once, then retries only the settlement command when its outcome
is uncertain. It never resubmits the Job or fetches the payload again for this
reconciliation. A receipt that does not confirm a claim cannot install a result.

Each Window retains a bounded cache of settlement receipts independently of
the submission-retirement ledger: at most 4,096 entries and 8 MiB of accounted
metadata, for at most 120 seconds from the first settlement. Eviction is FIFO;
retries refresh neither order nor expiry. The receipt preserves the original
disposition, Open attachment or published-generation binding and sufficient
result identity and source-revocation context. It retains no payload, native
connection or full delegated source. Expired or evicted outcomes are explicitly
unavailable; they never authorize repeating an attachment or publication.

Idempotent replay only returns the original receipt. Replaying an old Generate
receipt does not replace a newer published-generation binding; replaying an
Open receipt does not recreate a closed Session. Window closure and source
revocation retain their authority checks. Claim and discard cannot silently
undo one another.

The first acknowledgement commits at native acceptance's post-RPC source
check and attachment/binding update under the Host state lock. Recording its
receipt and dropping raw bytes do not constitute another source read or
another grant. A subsequent revocation therefore does not retroactively
withhold that already-committed first receipt; a new replay request must pass
the current revocation check. Rechecking and rejecting only the bookkeeping
step could leave an attached Open whose handle never reaches its caller.

The client makes at most three settlement attempts, only for an uncertain
transport failure or the exact native control-timeout category. Schema errors,
explicit domain refusals and unavailable receipts are not blind retry triggers.
The existing native per-call timeout owns elapsed time; no frontend Job polling
or new timeout is introduced.

Delivered Runs and other evidence survive Worker loss through their existing
Workbench objects. Their last frontend reference still controls that memory.
Native Session/source authority and the current published-generation binding
remain separate from result bytes. Remove unused native overview/result copies
rather than introduce an additional Run lease tree.

## Consequences and alternatives

The Host no longer promises repeatable post-acknowledgement payload fetch for
the lifetime of a Window. This is an intentional same-build contract change;
the current client needs only pre-settlement fetch and exact receipt replay.
The cache has explicit count, byte and time bounds, and acknowledgement beyond
those bounds may be unavailable rather than reexecuted.

Account fetched result count/bytes and settlement count/accounted bytes
separately. These counters describe owned cache contents, not allocator,
temporary transfer copies, WebView heap or process RSS. This decision does not
claim a total-memory bound, introduce disk spill/eviction of visible evidence,
or change the Job's frozen result policy.

A per-Run native reference API would duplicate ownership already held by the
Workspace and require extra cross-realm synchronization. Silent cache eviction
of results still required by a native consumer would be unsafe; instead this
decision removes a copy for which production has no post-settlement consumer.
Unlimited receipt retention would recreate the accumulation problem in a
smaller form, so receipt reconciliation itself is bounded.

Validation must cover lost acknowledgement replies after retirement, exact
Open/Generate replay, conflicting settlement, expiry/eviction, source/owner
checks, repeated Preview/Query claims with no native payload accumulation,
and native delivered evidence after Worker loss. Native acceptance is recorded
separately from this decision.
