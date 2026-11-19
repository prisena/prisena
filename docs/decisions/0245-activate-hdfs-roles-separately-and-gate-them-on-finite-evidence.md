# ADR-0245: Activate HDFS roles separately and gate them on finite evidence

> **Superseded in part, 2026-11-19:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md), [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) and [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replace the role split and its gates. ADR-0298: D-H1, D-H12, D-H13 and decision 17. ADR-0299: D-H2 and the acquisition counts of D-H5. ADR-0297: D-H8, D-H14, the fixed RPC allow-list of D-H3 (two read-only calls are added), the class "an enctype other than 20" in D-H5, the D-H9 fixture cases that expect refusal of an integrity-only NameNode or a KDC without enctype 20, and the single-NameNode, single-DataNode limit of the D-H15 fixture. D-H4, D-H6, D-H7, D-H16 and the rest of D-H3, D-H5, D-H9 and D-H15 survive. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The original accepted body below remains verbatim.

> **Partial activation-timing refinement, 2026-11-03:** [ADR-0253](0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md) refines D-H11 under the owner's standing recommendation delegation: WP-F defaults Local/S3 only. HDFS keeps explicit `PRISENA_STORAGE_BROWSER=1` until C1/WP-H2 and its own default-path native gates are separately closed and a reviewed activation change admits it; the WP-F flip does not qualify HDFS automatically. Saved configuration/keytab administration and the existing source, credential, protection and role gates are unchanged. The original accepted body below remains verbatim.

- **Date:** 2026-10-31
- **Status:** Accepted (owner delegation 2026-10-31).
  - On 2026-10-31 the owner told the coordinator on
    [map #912](https://github.com/prisena/prisena/issues/912):
    "全都排上，全都按你推荐的方式设计，有些任务可以并发去实行，直到做完" (schedule
    everything, design it all as recommended, run some tasks concurrently, until
    done). The coordinator applies that delegation to the HDFS track's open
    policies.
  - The coordinator adopted the HDFS audit's recommendations D-H1 to D-H16 as
    recommended, with one change: under D-H13, `readerRange` enters the plugin
    declaration schema with HD-14 as schema v12, not together with WP12d's
    schema v11. In review the coordinator added decision 17, the Host
    dependency boundary.
  - **Not overridable here.** The owner personally accepted
    [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md),
    [ADR-0230](0230-separate-legacy-and-gss-hdfs-datanode-listeners.md),
    [ADR-0231](0231-maintain-controlled-java-cohorts-for-hdfs.md),
    [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md) and
    the scope of [#752](https://github.com/prisena/prisena/issues/752):
    native `hdfs://` with Kerberos from the first phase; no WebHDFS, HttpFS,
    gateway or whole-file download as a substitute; a first cohort of macOS
    Apple Silicon, Hadoop 3.5.0, one NameNode and ordinary replicated files.
    This record only refines execution criteria inside the delegation and
    cannot change those choices.
  - Native acceptance remains the owner's evidence, not a decision. Nothing
    here is implemented or natively accepted.
- **Scope:** the HDFS track of the
  [storage browser execution plan](../research/storage-browser-execution-plan-20261029.md):
  WP-H2 (HD-1 to HD-6 with their prerequisites) and WP-H3 (HD-10 to HD-16),
  that is Stages C, E and F of the
  [HDFS implementation plan](../HDFS_IMPLEMENTATION_PLAN.md). Stages G to I
  are only estimated. No third-party dependency, Tauri capability, CSP,
  settings version or credential source is added. Network reach stays the
  configured endpoints, except that D-H6 lets the Host resolve configured host
  names through the system resolver.
- **Refines, within the delegation:**
  [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
  (D-H8), [ADR-0226](0226-validate-closed-hdfs-file-witnesses-before-publication.md)
  (D-H12), [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md)
  (D-H3 to D-H7, D-H11, D-H13, D-H16) and
  [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md) (D-H1,
  D-H2). Those records were themselves selected under standing delegation.
  ADR-0224's activation checklist is applied per role (D-H1); none of its
  items is removed. Their bodies stay verbatim; status prefaces on ADR-0224 to
  ADR-0228, added with this record, link here.
- **Related:**
  - HDFS route and credentials:
    [ADR-0220](0220-choose-checked-native-hdfs-and-bundled-kerberos.md),
    [ADR-0221](0221-own-hdfs-keytabs-and-delegate-job-tokens.md).
  - Storage Browser:
    [ADR-0235](0235-freeze-storage-browser-observation-contract.md),
    [ADR-0238](0238-revise-storage-browser-contract-v2.md) (D8),
    [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
    (the budget and backoff template),
    [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
    (declaration schema v11 with `capturedCopy`),
    [ADR-0243](0243-keep-storage-browser-directories-window-only-until-measured-demand.md)
    (no index for HDFS),
    [ADR-0244](0244-hint-remote-table-layouts-and-defer-catalogs.md)
    (layout hints).
  - Research: [HDFS browse and Open path](../research/hdfs-browse-and-open-path-20261031.md),
    the audit and path design behind this record.

## Context

The HDFS foundations are merged: protocol-qualified settings and native keytab
input (#871, #877), the Host acquisition composition, the NameNode listing
transport, the WP-H1 Driver, Reader startup and the private credential codec.
The application still has no HDFS network entry. The Check has no caller, the
Driver runs only against mocks, and the application refuses HDFS Roots, mounts
and Checks.

Four structural problems keep it that way.

1. **Stage C mixes two roles.** It holds the Host's KDC acquisition and
   NameNode protection together with the Reader's bootstrap, confinement,
   private supply and receipts. WP-H2 depended on all of it, although browsing
   and Checks are Host operations (ADR-0227, ADR-0228) and WP-H2's acceptance
   requires that the Host opens no DataNode connection.
2. **Several gates have no finite completion criteria.**
   `DriverTaskQualification`, the Reader's Host partition adapter and
   `ImportedHostFormatPartition` have no constructors, and their recorded
   evidence requirements have no defined end.
3. **A required assurance is still owed.** On 2026-10-27 platform safety review
   stopped an abnormal-sequence validation on the earlier MIT route (#804).
   It has not been retried. ADR-0232 neither resumes it nor silently waives
   the assurance, and the negative requirements of ADR-0224 and ADR-0225 still
   precede activation.
4. **The budget blocks browsing.** ADR-0224 item 2 forbids cross-operation
   credential caches, so every Slice is a full AS and TGS exchange. The core
   counts one acquisition per Slice against D8's 4 per Binding per 60 s, so
   explicit browsing can expand or refresh four directories a minute. The HDFS
   Driver policy also takes `rate_interval` (1 s) as its automatic acquisition
   interval, which becomes 250 ms once automatic calibration is enabled.

Smaller open points: `getFileInfo` is not in the RPC allow-list, cross-Slice
continuation and leaf failure reasons are open, host names and multiple KDCs
are unsupported, the evidence of actual protection was defined for the MIT
library, the issue records stopped on 2026-10-27, and the legacy path, Host
block tokens, the declaration of HDFS Open, #826 and the acceptance fixture
have no decision.

## Decision

1. **D-H1 Split Stage C by role.**
   - **C1, Host credentials and protection:** native keytab and vault; Host
     KDC acquisition; NameNode GSS with auth-conf; Connection and Mounted Root
     Checks; the per-Binding KDC budget.
   - **C2, Reader delivery and confinement,** completed within Stages D and
     F: private supply after Hello, the ReaderFunding partition, Seatbelt
     confinement with denial probes, late supply, the final receipt and reap.
   - **ADR-0224's activation checklist applies per role; no item is
     removed.** The [HDFS implementation plan](../HDFS_IMPLEMENTATION_PLAN.md)
     holds the same list as a table.
     - Before either role activates: the completed source, cipher, Connection
       and handoff decisions, and the exact checked client, provider and
       server source and artifact cohort.
     - Before each role activates, for that role's own legs: immutable
       configuration and every GSS cleanup path; missing, wrong, stale or
       expired credentials with service and endpoint refusals; time anomalies;
       downgrade and modified, replayed or reordered messages; cancellation
       and actual stop and join. The NameNode leg precedes the Host role; the
       DataNode leg and the Reader's own supply precede the Reader role.
     - Before the Host role only: lock and revocation, and isolation between
       two identities.
     - Before the Reader role only: private bounded transport and late supply.
   - **Activation by role.** The Host role (Connection Check and browsing) may
     activate once C1 holds. The Reader role activates only once C2 and the
     relevant parts of Stage D hold. Credential residence and isolation
     boundaries are unchanged. WP-H2 depends on C1 and the rest of Stage E,
     not on all of Stage C.
   - **Why this stays inside the delegation.** ADR-0224 places its checklist
     in the implementation plan ("the implementation plan requires …") as the
     gate before root dependency adoption or application activation. Applying
     it per role changes when each item is checked, not whether it is: every
     item still precedes the activation of the role it protects, and no
     decision of ADR-0224 changes.
2. **D-H2 Finite criteria for gates without constructors.** Such a gate may
   open only when all three hold:
   - its inputs come only from build-time pins (Tokio `=1.53.1` in the lock,
     rustc 1.98.1 in `rust-toolchain.toml`, bound by a build script or a
     constant) and from Layouts measured at run time
     (`selected_driver_future_requested_layout()`, `boxed_cell_layout()`);
   - unit tests prove that the `HdfsAggregate` ledger, task counts and payments
     return to baseline after success, failure, cancellation at every await
     point, injected panics and full queues or capacity;
   - the residual risk is written down: Tokio internals (scheduler queues,
     timers, I/O driver registration) and allocator overhead are not paid item
     by item; the 256 MiB aggregate is an accounting bound, not RSS; process
     task debits last until the process ends.

   A cross-process partition is built only from a Host-authenticated private
   control message that binds the original Job, Binding, Generation, both
   process epochs and the readiness nonce and carries the Host's pre-debited
   amount. It is released on the actual reap and alias-release receipts, and
   tests prove the ledger returns to baseline after the Job. The limits stay:
   16 MiB Kerberos, 128 MiB per Job, 256 MiB aggregate, 4 NameNode channels,
   8 DataNode attempts and 64 tasks.
3. **D-H3 Admit `getFileInfo` for Host discovery only.** The basic
   `getFileInfo` (an HdfsFileStatus without locations or tokens) joins the
   Host's read-only allow-list, only to confirm a directory's kind before
   browsing and in the Mounted Root Check. The Reader's allow-list stays
   `getLocatedFileInfo` and `getListing`, and the browser never calls
   `getLocatedFileInfo`.
4. **D-H4 Listing continuation and leaf failure reasons.**
   - v1 lists one directory per Slice. Cursors never cross Slices; the next
     Slice starts a new traversal. The per-directory limits stay 10,000
     inspected and 5,000 visible entries. Beyond them the Pass stops with an
     `Entries` (or `Requests`) limit reason and coverage is CoverageLimited, as
     the Driver reports today; `KnownTruncated` stays reserved for omissions
     known at the end of a listing, such as server-side truncation.
   - Range relisting stays NotQualified, and the completion basis stays
     `ServerReported`.
   - The NameNode leaf may change to distinguish at least `NotDirectory` (a
     directory replaced by a file), `UnresolvedPath` (a symlink, refused),
     invalid child names (empty, slash, control characters, `.`, `..`), depth
     or length over the limit, and exact limit reasons (counts, frames and
     protobuf, connection allowance, retained quota).
5. **D-H5 One Host-level KDC budget per Binding.**
   - The budget lives in the Host acquisition layer (`hdfs_access`) and covers
     every HDFS operation: Connection Check, Mounted Root Check, browsing
     Slices, Activation and preparation observations, and reading-Job
     preparation. The browser scheduler queries it instead of debiting
     acquisitions itself. Request rate and fairness keep the existing
     `admit_rate` path with `authentication=false`, like SFTP's
     `admit_sftp_operation`.
   - Values per 60 s window: at most 12 foreground (`ForegroundDirect`)
     acquisitions per Binding; at most 1 automatic acquisition, counted within
     the 12; background work never takes the last one.
   - **Authentication failures** (PREAUTH_FAILED, C_PRINCIPAL_UNKNOWN,
     CLIENT_REVOKED, KEY_EXPIRED, and an AS-REP that does not decrypt with the
     configured key) put the Binding in `AuthPaused`: no automatic attempt and
     no acquisition from browsing gestures; only an explicit Connection Check,
     at most once per 60 s. Success or a new keytab (a new Binding) clears it.
   - **Environment and policy failures** (KRB_AP_ERR_SKEW, ETYPE_NOSUPP, an
     enctype other than 20) pause automatic attempts; explicit attempts still
     count against the budget.
   - **Network failures** switch KDCs under D-H7, then back off exponentially
     from the floor, min(floor × 2^(n−1), max(floor, 30 min)), as in ADR-0240
     item 10.
   - **Calibration** (HD-7, after WP-H2's native acceptance):
     `BudgetedWhileActivated` with floors of 300 s for visible and 900 s for
     expanded directories, no background-class calibration, a budgeted recheck
     every 900 s after a permission pause, and the automatic interval in
     `driver/hdfs/policy.rs` corrected to this budget.
   - For HDFS this replaces D8's generic count of 4 acquisitions per 60 s.
     SFTP and FTPS keep their owner-accepted connection-attempt budgets. If
     native acceptance meets KDC-side alerts, 4 per minute is the fallback.
6. **D-H6 Bounded host-name resolution.** The Host resolves names with the
   standard library's `getaddrinfo` (`ToSocketAddrs`) on an application-wide
   pool of 2 blocking threads. Each query's deadline is min(5 s, the
   operation's remaining time); a full pool refuses with EndpointUnavailable;
   a stuck query keeps its slot and payment, counted as quarantined, until its
   thread returns. At most 8 addresses per name are frozen for the operation
   or Generation, and the next one is tried only after a connection failure.
   The Reader does no DNS and accepts only Host-frozen numeric tuples. No
   dependency is added. HD-9 is optional and does not block WP-H2; until it
   lands, the UI states that only numeric addresses are supported.
7. **D-H7 Multiple KDCs.** The Host switches to the next configured KDC, in
   order, only after a connection failure, a connection timeout or an EOF
   before any byte. Once any KDC reply arrives, KRB-ERROR or AS/TGS-REP, it
   does not switch. Everything stays within the operation's deadline and the
   73-exchange limit, and the Check proof records which KDC answered.
8. **D-H8 Evidence of actual protection for the pure Rust mechanism.** The
   evidence is the mechanism's state-machine postconditions, covered by the
   T-N1 negative tests:
   - the AP-REP is verified (mutual authentication);
   - the acceptor subkey is enctype 20 and 32 bytes;
   - the RFC 4752 layer offer is verified through an integrity-only token and
     auth-conf is selected;
   - every later application record is sealed with strictly increasing
     sequence numbers;
   - any deviation moves the phase to `Terminal`.

   `requested_flags` stays labelled as requested. MIT-style inquiry results
   and the C library's sanitizer and stress obligations no longer apply. The
   remaining `unsafe` code (the mapped-storage mmap, the `sandbox_init` FFI,
   SCM_RIGHTS) gets targeted unit tests and review.
9. **D-H9 The stopped validation stays stopped; new defensive tests provide
   the assurance.**
   - The 2026-10-27 draft and its artifacts stay as they are: they are not
     inspected, reused or rerun. Their subject, the MIT C library with a JDK
     peer, was replaced by ADR-0232.
   - The assurance comes from the test design in §6 of the research note:
     - T-N1, T-N2, T-N3 and the in-process DataNode subset of T-N5 are
       deterministic unit tests with fictitious keys. They check Prisena's own
       Rust state machines and parsers against test doubles and confirm that
       malformed or altered input is refused, the phase ends, and nothing is
       retried or leaked.
     - T-N4 runs negative cases on the owned fixture that change only server
       configuration, for example an integrity-only NameNode, a KDC without
       enctype 20, or a key-version rotation.
     - The rest of T-N5 runs on the owned fixture or natively: the Reader's
       confinement probes, and the source-change matrix applied to the
       fixture's own test files.
   - Not used: network interception proxies, fuzzers run against any service,
     real credentials, third-party hosts, or any reference to the stopped
     draft. Test names, commits and briefs use defensive wording, with cases
     named `refuses_*` or `rejects_*`.
   - If platform review stops a run again, the work stops and is recorded. It
     is not rewritten and retried; the coordinator decides whether the case
     becomes a configuration check or a recorded residual risk.
   - This is neither a resumption nor a silent waiver under ADR-0232: new tests
     on the new subject provide the assurance.
10. **D-H10 Realign the HDFS issue records.** After this record merges, the
    coordinator updates the HDFS issues so that their scopes and exits match
    this record and the C1/C2 split, and answers
    [#760](https://github.com/prisena/prisena/issues/760) with it. The
    execution plan lists the updates; this change edits no issue.
11. **D-H11 HDFS on the legacy path stays saved but unavailable.** HDFS
    Connections and Mounts stay savable and editable, and keytab import works
    as merged in #871 and #877. Check, mount opening and browsing stay refused
    with the existing `unsupportedConnectionProtocol` and
    `unsupportedProtocol`/`hdfs`. The opt-in path (`PRISENA_STORAGE_BROWSER=1`)
    gains Check, Mounted Root Check and browsing through WP-H2; once WP-F
    makes the new path the default, the two become one.
12. **D-H12 Host observations take no block token.** The Host's Activation and
    preparation observations call `getLocatedFileInfo(needBlockToken=false)`:
    the full content witness and the DataNode locations, without a block
    token. The Reader's initial, per-range and final observations keep
    `needBlockToken=true`. Field integrity checks are the same for both.
13. **D-H13 Declare HDFS Open applicability through `readerRange`.**
    - A new declaration source `readerRange` means reading through the bounded
      range channel of a Host-supervised Reader, independent of the protocol.
    - HD-14 introduces it, as the enum value, generator and validation, and
      bumps the plugin declaration schema to v12 when it implements Parquet's
      Reader backend. It is not added to WP12d's schema v11, which adds only
      `capturedCopy`: WP12d is already implementing v11, and an enum value
      without runtime support should not enter declarations early.
    - Only Parquet declares it, in HD-14. The Host admits HDFS Open only for a
      plugin that declares `readerRange` and whose native adapter registers
      that backend.
    - A released schema enum value can only be retired through a later schema
      version; behavior stays reversible.
14. **D-H14 #826 does not block application acceptance on the owned
    fixture.** Stage F uses the controlled DataNode derivative that passed the
    normal cohort (H, TCP reuse, four-peer overlap). Restart, rolling upgrade,
    rollback and multiple DataNodes remain operator deployment qualification,
    tracked in [#826](https://github.com/prisena/prisena/issues/826). Product
    documentation states that an operator-installed controlled Hadoop 3.5.0
    DataNode cohort is required and that restart and rolling upgrade are not
    qualified. This stays inside the delegation: acceptance on the owned
    fixture is evidence about the client and the Reader, not a product
    capability or deployment claim, and the coexistence and runtime gates of
    ADR-0224 and ADR-0231 still apply to deployment and to any support claim.
15. **D-H15 Native acceptance runs on an owned loopback fixture.** It uses a
    cached Hadoop 3.5.0 image pinned by digest, a fictitious realm and
    principals, ports published only on loopback, and keytabs deleted after
    use; evidence keeps no key. Its evidence covers the macOS application
    against one owned single-NameNode, single-DataNode cohort. It qualifies no
    production, multi-DataNode or HA deployment, and the image is not a
    release artifact. The execution plan's HD-8 card holds the image, ports
    and identities.
16. **D-H16 No WP14 layout hints on HDFS in v1.** HDFS background recognition
    stays off. The question returns when HDFS has remote table Open and table
    plugins accept HDFS sources.
17. **Keep file-source storage out of the Host graph (coordinator addition).**
    - The Host (`prisena-core`) must not depend on
      `prisena-hdfs-mapped-storage`: it contains `unsafe` mmap code and
      belongs to file-source reading.
    - HD-10 may add at most one new edge, `prisena-core` →
      `prisena-hdfs-file-observation`, and only if that crate is engine-free
      and handles metadata only (it reads no file content and maps no file),
      and the same PR updates `scripts/check-host-graph.sh` with the reason
      and passes `bun run format-host:check`.
    - Otherwise HD-10 uses an implementation that adds no edge to the Host
      graph.

## Consequences

- **Path.** WP-H2 depends only on C1 and the rest of Stage E, so the Reader
  work (C2 and Stage F) proceeds beside it instead of ahead of it. Stages G to
  I stay unscheduled estimates. The execution plan's HD cards hold the order,
  sizes and checkpoints.
- **Evidence.** Native acceptance stays the owner's evidence, not a decision.
  The execution plan lists the owner's checklists, including the positive
  keytab import checks deferred on 2026-10-28.
- **Host boundary.** The Host will gain Host-only `getFileInfo` (D-H3),
  token-free `getLocatedFileInfo` observations (D-H12) and bounded name
  resolution (D-H6), and no file-source storage (decision 17).
- **Disclosure.** Each Slice will send one AS-REQ that KDC operators can
  observe; the NameNode audit will record the principal's `getfileinfo` and
  `listStatus`; Host name resolution will expose cluster host names to the
  resolver. HD-0 and HD-6 will state all three in the owning guides.
- **Residual risks.** An issued service ticket stays valid until it expires,
  without server-side revocation (ADR-0224). GSS authenticates the service
  identity, not the remote binary. Tokio and allocator internals are not paid
  item by item (D-H2). DNS queries cannot be canceled; the pool only bounds
  their concurrency (D-H6).
- **Documents.** This change adds status prefaces to ADR-0224 to ADR-0228
  and updates the HDFS implementation plan (C1/C2 and the role checklist), the
  execution plan, the decision index, the product map and the changelog. HD-0
  updates the HDFS remote reading, Connections, Reader, accounting and
  controlled DataNode guides. Settings stay unchanged.

## Alternatives considered

- **Keep the linear plan** (all of Stage C, the Reader included, and Stage D
  before Stage E). Rejected: unrelated Reader work blocks browsing, the
  open-ended gates never end, and WP-H2 waits for the whole Reader stack.
- **Exempt the whole activation checklist.** Rejected: it contradicts
  ADR-0224.
- **Keep the open-ended qualification wording, or add constructors without
  tests.** Rejected: the first keeps HDFS out of the application; the second
  loses the ledger and drain guarantees.
- **Browse through WebHDFS, HttpFS or a gateway.** Rejected by #752.
- **Reuse service tickets across Slices at Root level.** Rejected: ADR-0224
  item 2 (owner-accepted) forbids cross-operation credential caches. Only an
  owner reopening of ADR-0224 could change it.
- **Let the Host read DataNodes for Open.** Rejected: it contradicts
  ADR-0228 and gives the Host DataNode read and block-token authority.
- **Use an existing client crate such as hdfs-native.** Rejected by
  ADR-0232.
- **Infer a path's kind from `getListing` alone, or use
  `getLocatedFileInfo` for it.** Rejected: the first is ambiguous and needs a
  leaf change; the second brings locations into browsing.
- **Cross-Slice continuation or an index now.** Rejected: it needs looser
  cursor binding and gives nothing under the 5,000-entry limit, and the HDFS
  contract forbids persisted discovery references.
- **Keep 4 acquisitions per minute, or the generic or SFTP calibration
  floors.** Rejected: browsing stalls, and each refresh is a full Kerberos
  exchange. Four per minute stays the fallback if KDC-side alerts appear.
- **A pure Rust DNS crate, or `lookup_host` in async tasks.** Rejected: the
  first needs a dependency decision and resolver configuration; the second
  has no concurrency bound and cannot stop a query.
- **Use only the first KDC.** Rejected: it silently ignores configured
  redundancy.
- **Add a flags query to the provider.** Rejected: it reports the same state
  again and changes the provider patch.
- **Rewrite and rerun the stopped draft, or skip negative tests.** Rejected:
  the first contradicts earlier instructions and its subject no longer
  exists; the second contradicts ADR-0224 and ADR-0225. Network-level
  interception tests are unnecessary and outside D-H9's defensive scope.
- **Make legacy HDFS rows read-only like SFTP.** Rejected: it withdraws
  behavior users already have.
- **Let the Host take block tokens and discard them.** Rejected: the Host
  would briefly hold a bearer authorization it never needs.
- **Let the Host keep witnesses in `prisena-hdfs-mapped-storage`.** Rejected:
  it brings `unsafe` mmap file-source code into the Host graph (decision 17).
- **Hard-code Parquet for HDFS in the Host, or reuse `remote`.** Rejected: the
  first breaks the plugin architecture; the second contradicts ADR-0227. Adding
  `readerRange` to WP12d's v11 was the audit's recommendation; the coordinator
  rejected it because WP12d is already implementing v11 and the value would
  have no runtime support until HD-14.
- **Wait for #826 before Stage F.** Rejected: it puts server operation
  qualification on the client's delivery path.
- **An in-container application mode for acceptance.** Rejected: it is not
  native acceptance.

## Revisit when

- A Host operation starts handing credentials to another process (D-H1).
- Tests or native runs show ledger or task leaks or abnormal RSS (D-H2).
- `getFileInfo` shows a side effect on Hadoop 3.5.0, such as an atime update
  (D-H3; B-HD13 checks it).
- Native acceptance or users show that HDFS directories beyond 5,000 entries
  are common, or a cohort qualifies single-batch consistency (D-H4).
- Native acceptance or WP-P shows that foreground gestures often queue, an
  enterprise KDC raises rate alerts, or users need fresher automatic refresh
  (D-H5).
- The DNS pool is exhausted or hangs, or SRV or HA becomes necessary (D-H6).
- Hadoop 3.5.0 omits a witness field when `needBlockToken=false` (D-H12; HD-10
  checks it on the fixture).
- #826 qualifies restart or rolling upgrade, or the owner asks for deployment
  qualification (D-H14).
- HDFS gains remote table Open (D-H16).
- HD-10 cannot keep its observation within decision 17's Host boundary.
- The owner reopens any owner-accepted record named in the status.
