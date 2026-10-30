# ADR-0239: Complete Storage Browser native integration seams (CR-2)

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
   that lease nor sends its events. Lost confirmations are bounded by existing
   owner lease caps and document retirement. A native mount gesture contributes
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
