# HDFS explicit refresh: native origin behavior verification

This behavior adopts CR-6 / ADR-0251 after its contract-only merge
`4cae6a1163a28c1a597cb8b087939c6a164f7038`. The isolated work retains HD6/NN
source `684a4efcfb21a94482c30a81c084ad2753b82135`; red checkpoint
`1de916fbe727b60d49cd79c60d4d933c0a12ad4c` records the failing application chain.
Merge checkpoint `b2127d9f9464d399adc239b72f7654872caa3753` combines those sources
and gives HD6's then-unmerged Root Check constructor the neutral `None` value.
The accepted ADR body, wire version, limits and original payment rules are
unchanged.

## Reproduction and exact refusal

The coordinator's native source `34975d60` reached the 5,000-entry limit, paged
from rows 1–50 to 51–100, then accepted Refresh but displayed Paused/Limit.
Its audit contained only the initial acquisition, one getFileInfo and five
getListing calls. That failed native observation is retained as failed; these
component results do not replace a new paired native check.

The no-network regression uses the real ApplicationBrowser preparation and
native Gesture facade, receipt confirmation and Channel acknowledgements, the
real registry/Host acquisition budget, the HDFS Runtime/Driver and leaf-admitted
metadata values. Only KDC/NN peers and credential input are memory fixtures.
Five 1,000-status batches reach CoverageLimited(Entries), followed by retained
More and the same native ExplicitRetry request sent by Refresh.

Before the fix, it delivered 5,000 entries, advanced to `entry-00050.parquet`,
and still had one credential read, one directory open and five listing calls
after Refresh. The receipt was accepted; coverage became Available and freshness
became Paused(Limit). The loop failed in 2.74 seconds. Removing only More still
failed in 2.70 seconds, excluding cursor navigation as the cause.

Fixed-enum temporary probes showed:

- Core successfully enqueued InitialEnumeration / ForegroundDirect with its
  validated `explicit_retry=true` and `requalify=true`.
- HdfsDriver's limited-directory preflight rejected that request with
  `Limit(Entries)` before reserve or another credential read. It accepted only
  the separate RequalifyLimitedScope purpose and could not recover the lost
  native retry origin from ordinary purpose/class fields.

The probes and the temporary `PRISENA_REFRESH_SKIP_MORE` diagnostic branch were
removed. The final regression always performs More; no environment can skip it.
No token, credential bytes, provider error chain or business fixture was read.

## Behavior and boundaries

The Core's existing validated ExplicitRetry branch assigns
`NativeExplicitRetry` only after all fallible original funding, admission,
queue and work construction steps succeed. The final request must still be
InitialEnumeration / ForegroundDirect. In particular, work converted to Probe
keeps `None`. Purpose or class alone never creates the origin.

HDFS validates that same pair whenever the positive origin is present, and
only that triple can cross the existing limited-directory preflight. Ordinary
foreground, cached/restored/automatic work and malformed combinations do not
obtain a retry. The existing RequalifyLimitedScope route and its Core time gate
remain separate. The Driver does not clear its stored limit or any prior owner.

The marker grants no source, credential, deadline, new budget or additional
credit. Current Binding/owner checks, KDC/rate limits, bounded attempts and
actual actor/alias retirement remain in force. Pending and Ready preserve the
origin; CR-6's original/effective comparison rejects either direction of
substitution through the unchanged CR-4 owner/drain path. Prepay or queue failure
publishes no positive origin and does not clear the limited/automatic fence.

“Refresh starts from the beginning” describes the NN traversal: the next Slice
uses typed First with no previous ServerCursor/startAfter marker. It does not
require a UI page jump. Existing viewport anchors are retained, so rows 51–100
remain visible while the directory is freshly traversed. No anchor-clearing
behavior was added.

## Observed verification

The original application regression now passes. It observes two credential
reads, two getFileInfo/open calls and ten getListing calls. TestSession records
both actual typed First invocations and the first names decoded by the leaf:
`entry-00000.parquet` in each Slice. Both traversals reach 5,000 entries and
CoverageLimited(Entries), with freshness Observed. The second-page viewport
remains at `entry-00050.parquet`. The original Host acquisition budget reports
exactly two debits. A passive cached observation between More and Refresh causes
no acquisition. Final browser close verifies actual original-account retirement.

```sh
cargo test -p prisena-core --locked \
  native_hdfs_explicit_refresh_restarts_limited_root_after_advancing_window \
  -- --nocapture --test-threads=1
cargo test -p prisena-core --locked native_retry -- --nocapture --test-threads=1
```

The additional tests exercise the actual Core probe queue (no positive origin),
prepay failure, queue saturation and deferred remote retries surviving cached
interest. The HDFS preflight matrix covers neutral ordinary/automatic work,
positive wrong-class/wrong-purpose use, the valid native triple and the
unchanged Requalify route. Every matrix case retains the original limited state
and does no acquisition. Existing NoProgress, source limits, Ready-tampering,
rejection and accounting regressions remain in the full suite.

- Full Core: 1,405 passed, zero failed, 52 ignored.
- Final strengthened explicit-retry selection: 22 passed, zero failed,
  two unrelated ignored cases; native-origin selection: three passed.
- Core and Tauri all-target Clippy with warnings denied, formatting and diff
  checks passed.
- Wire check: all 124 schemas and three generated outputs match; no wire change.
- Host/schema-export dependency graphs remain engine-free on both macOS targets.
- Independent Standards and Spec/authority reviews found no P1/P2 finding in the
  frozen seven-source behavior diff. The same reviewer also checked the final
  two-file assertion-only delta with unchanged surrounding source hashes and
  found no P1/P2 finding.

These are application/Driver component and automated checks. The coordinator
must rebuild matching native artifacts and repeat the explicit Refresh workflow
on this source. Native C1/full WP-H2, other fixture profiles, file Open and later
Reader/source qualification retain their own gates. This task issued no requests
to the coordinator's external HDFS fixture.
