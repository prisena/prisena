# ADR-0239: Complete Storage Browser native integration seams (CR-2)

> **WP-F implementation candidate, 2026-11-03:** [ADR-0253](0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md) refines the legacy-default choice for Local/S3 while retaining an explicit legacy fallback. Its merge/native gates remain open. The original decision body below is unchanged.

- **Date:** 2026-10-30
- **Status:** Accepted by the coordinator's explicit WP7 recovery instruction,
  under the owner-authorized execution plan §5.2 contract change process. This
  records that delegated ruling; it does not claim a separate owner review of
  D8's numerical proposals or native application acceptance.
- **Supplements:** [ADR-0238](0238-revise-storage-browser-contract-v2.md), whose
  original decision body remains unchanged.
- **Scope:** [WP7 / map #912](https://github.com/prisena/prisena/issues/912),
  [execution plan](../research/storage-browser-execution-plan-20261029.md),
  [complete design §§5, 9, 10–12, 16](../research/storage-browser-complete-design-20261029.md).
  No dependency, CSP/capability expansion, new credential source, HDFS D3
  approval, automatic synchronization or native qualification is added.

## Decision

1. **Effective Slice admission.** A Driver may prepare a componentwise smaller
   request: counts, bytes and durations cannot increase, and the reservation
   deadline cannot move later. Operation, owner, Pass, directory identity,
   binding, scope/query, purpose, capability/policy epochs, completion rule,
   acquisition and scheduling interest must match. Binding/identity changes,
   malformed intent, capacity increases and actual wall expiry have distinct
   refusals. Authority and begin receive the Driver's effective Slice; the
   runner also observes its effective batch/entry limits. Replacing the
   effective limits with the caller's larger values is forbidden.
2. **Recognition commit.** The core mints a native, paid row witness scoped to
   owner/view, complete directory/binding fingerprint, native row and observation
   evidence, and current declaration-rule version. Recognition uses the
   BackgroundRecognition scheduler class, and pays for result space from the
   observation before launching work. A result is bounded, revalidated and
   published through normal core delivery. Changed evidence/capabilities/rules
   invalidate it to Unknown. Exact bounded tuples, rather than display paths,
   identify cache entries. Recognition never enumerates another directory or
   acquires credentials; HDFS background recognition remains disabled by D3.
3. **Shared descriptors and Open.** Native selection retains the original
   RootHandle. Local Driver, recognition and Open share it. A bounded candidate
   handoff keeps its Root descriptor, ancestry proof, expected identity and observed metadata;
   component-relative no-follow opening refuses a changed object or ancestor.
   FileReadLease can adopt that parent descriptor while retaining its existing
   deadline, size, sibling, revision and OFD-lock policy. Browser Open starts
   from owner/view/entry, rechecks the row at source acceptance and uses existing
   Opening/Session machinery. S3 uses the native locator and current binding,
   then the existing Session credential path. SameObservedObject refuses a
   source without observable object identity. No descriptor, native locator,
   expected identity or provider handle enters WebView types.
4. **Deferred preparation and mount handoff.** Native installs memory-only
   Driver factories using the original Local handle or S3 mounted AccessLease.
   Source preparation starts within the core's paid operation lifecycle. The
   WebView first processes the observe receipt, then sends an idempotent
   confirmation for its BrowserViewRef; until then the core neither prepares
   that lease nor sends its events. Unconfirmed leases stay out of the process
   scheduling queue and have a per-owner count cap and monotonic confirmation
   deadline; the coordinator's review-round proposals are recorded below. A native mount gesture contributes
   one foreground activation; rendering cannot mint another. Registry changes
   fence the old generation and wait for a new in-Root gesture. Reauthorization
   runs in the deferred S3 factory with the original per-Binding acquisition
   quota. Vault lock still blocks only future acquisition. MountedRootGeneration
   remains the WP7 migration policy; FreshPerOperation belongs to WP9.

## Consequences and qualification

The wire adds only source-request/target envelopes composed from existing safe
Browser selections, entry projections and Root references. Receipt confirmation
uses the existing BrowserViewRef. The command facade derives identity from the
actual native Window and validates before forwarding.

Legacy remains the default until Local and S3 browsing, recognition and Open
parity are demonstrated. `PRISENA_STORAGE_BROWSER=1` explicitly selects the new
path; the presence of `PRISENA_STORAGE_BROWSER_LEGACY` overrides it. Native freezes
this choice per process. [Architecture](../ARCHITECTURE.md#storage-browser) owns
implemented coverage and remaining parity limits;
[Local acceptance](../LOCAL_ACCEPTANCE.md#storage-browser-wp7--owner-smoke-pending)
owns the owner's pending native smoke. Library tests, loopback measurements and
Browser Mock rendering do not constitute that acceptance.

## Coordinator review-round rulings

The coordinator accepted the following repair requirements after independent
native/core/authority and frontend/wire/documentation reviews (no P0 findings).
This supplements the decision above under the same delegated CR process.

- Unconfirmed leases cancel their initial pending queue entry. Confirmation
  queues their work once; timeout retires the lease and its payment. The new
  BrowserPolicy IPC settings propose **32 unconfirmed leases per owner** and a
  **30-second confirmation deadline**, pending owner review. These are not
  claims that the owner has approved the numbers. Confirmed leases retain the
  separate directory limit. Document reload remains a further reclamation fence.
- Recognition debits BackgroundRecognition's rate before enqueueing. An
  exhausted interval returns no work and can recover in the next interval.
  A failed row locator becomes bounded Unavailable until rule/evidence change,
  so it cannot block later candidates. Existing D8 rate values remain proposals.
- Application control accounts are keyed by native Window, while actual source
  credential quotas retain their shared per-Binding scope. B23 tests share the
  process scheduler and run peer gesture/ACK alongside close/revoke during S3 I/O.
- Preparation cancellation names the captured version and cannot invalidate an
  installed engine of that version. Adapter sequencing follows the core's
  recorded high-water mark, including pre-ledger refusals. Failed rebinding
  suspends the old core authority and preserves a visible recovery issue.
- A delivery wakes one further bounded pump turn; idle turns do not self-wake.
  The loop yields between turns. Shell control/confirmation/description commands
  dispatch asynchronously, so their mutex waits do not occupy the native UI thread.
- Native mode read failures are not cached. A later successful read notifies
  mounted Explorer selectors. Two failed receipt confirmations produce a
  lease-associated transport failure and Retry; release remains available and
  retry uses normal observe/release operations, without polling.
- Legacy recognition keeps its original descriptor across Root rename, and
  selection compares initial lstat dev/inode against the opened descriptor.
  Browser candidate/Open ancestry checks remain strict. Disabled mode creates
  no ApplicationBrowser/pump and installs no Browser registry listener. Registry
  read failures suspend with a visible issue rather than silently remove the Root.
- Configuration concurrency maps to ContinuationInvalid, separately from
  explicit revocation. Open reports capacity, revocation and changed-row errors
  distinctly. Candidate directories retain legacy Enter disclosure and gain the
  legacy Shift+F10/menu-key → Open route; arrow disclosure is unchanged.
- Migration measurements use isolated child test processes with an opt-in
  counting Rust global allocator and explicit Local I/O call counters. They
  measure the first 50 rows using start()'s real production pump. Heap-request
  peak, paid reservation ceilings and OS/native acceptance are separate evidence.
