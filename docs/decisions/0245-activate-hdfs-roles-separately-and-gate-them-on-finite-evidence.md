# ADR-0245: Activate HDFS roles separately and gate them on finite evidence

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
    schema v11.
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
  settings version, credential source or network reach is added.
- **Refines, within the delegation:**
  [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
  (D-H8), [ADR-0226](0226-validate-closed-hdfs-file-witnesses-before-publication.md)
  (D-H12), [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md)
  (D-H3 to D-H7, D-H11, D-H13, D-H16) and
  [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md) (D-H1,
  D-H2). Those records were themselves selected under standing delegation.
  Their bodies stay verbatim; HD-0 adds status prefaces where this record
  refines them. ADR-0224's activation checklist is applied per role (D-H1);
  none of its items is removed.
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
     Checks; the per-Binding KDC budget; and the Host items of ADR-0224's
     activation checklist: missing, wrong or expired identities, time
     anomalies, downgrade, modified, replayed or reordered messages, lock and
     revocation, cancellation and join, and isolation between two identities.
   - **C2, Reader delivery and confinement,** merged into Stages D and F:
     private supply after Hello, the ReaderFunding partition, Seatbelt
     confinement with denial probes, late supply, the final receipt and reap.
   - **Activation by role.** The Host role (Connection Check and browsing) may
     activate once C1 holds. The Reader role activates only once C2 and the
     relevant parts of Stage D hold. Credential residence and isolation
     boundaries are unchanged.
   - WP-H2 depends on C1 and the rest of Stage E, not on all of Stage C.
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
     inspected and 5,000 visible entries; beyond them coverage is limited and
     reported as `KnownTruncated` with a limit reason.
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
     - T-N1, T-N2, T-N3 and T-N5 are in-process, deterministic unit tests with
       fictitious keys. They check Prisena's own Rust state machines and
       parsers against test doubles and confirm that malformed or altered
       input is refused, the phase ends, and nothing is retried or leaked.
     - T-N4 runs negative cases on the owned fixture that change only server
       configuration, for example an integrity-only NameNode, a KDC without
       enctype 20, or a key-version rotation.
   - Not used: network interception proxies, fuzzers run against any service,
     real credentials, third-party hosts, or any reference to the stopped
     draft. Test names, commits and briefs use defensive wording, with cases
     named `refuses_*` or `rejects_*`.
   - If platform review stops a run again, the work stops and is recorded. It
     is not rewritten and retried; the coordinator decides whether the case
     becomes a configuration check or a recorded residual risk.
   - This is neither a resumption nor a silent waiver under ADR-0232: new tests
     on the new subject provide the assurance.
10. **D-H10 Issue records.** The coordinator applies these updates on GitHub
    after this record merges; this change edits no issue.
    - [#760](https://github.com/prisena/prisena/issues/760): answered by this
      record with the research note's §5 (path), §6 (negative test design) and
      §10 (B-HD acceptance and evidence categories); stop conditions in §12.
      The repository's no-CI convention stays.
    - [#804](https://github.com/prisena/prisena/issues/804): re-scoped to the
      negative conformance of the pure Rust provider's NameNode and DataNode
      GSS, with exits T-N1, T-N4 and T-N5; its MIT part is marked superseded
      by ADR-0232.
    - [#850](https://github.com/prisena/prisena/issues/850): closed, noting its
      adoption through ADR-0232, #856 and #874.
    - [#814](https://github.com/prisena/prisena/issues/814): exit becomes the
      C1 items with B-HD1 to B-HD5, B-HD15 and B-HD20.
    - [#813](https://github.com/prisena/prisena/issues/813): exit becomes C2,
      that is B-HD33 to B-HD35 and B-HD41.
    - [#788](https://github.com/prisena/prisena/issues/788): exit becomes HD-10,
      HD-12 and HD-16 with B-HD30 and B-HD39.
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
    qualified.
15. **D-H15 The native acceptance fixture.**
    - Image: the cached `prisena-hdfs-proof:20261026-k761` (digest
      `e888589115c8`, 1.46 GB) with Hadoop 3.5.0, Temurin 17.0.18+8 and the
      Ubuntu package of MIT krb5kdc 1.20.1.
    - Ports, published only on `127.0.0.1`: 18088/tcp for the KDC and 18020
      for NameNode RPC. WP-H2 publishes no DataNode port; Stage F adds 19868,
      the controlled DataNode's GSS port, mapped explicitly in DataNodeMapping.
    - Identities: the fictitious realm `PRISENA.TEST` and principals `alice`,
      `bob`, `nn/fixture.test` and `dn/fixture.test`, all enctype 20.
    - Container `prisena-hdfs-acceptance` with 3 GiB, 2 CPUs and a 384 MiB
      tmpfs. Keytabs go to a private temporary directory with mode 0600 and
      are deleted after use; evidence keeps no key.
    - Scope: evidence that the macOS application works against one owned
      single-NameNode, single-DataNode Hadoop 3.5.0 cohort. It qualifies no
      production, multi-DataNode or HA deployment. The image's apt inputs
      float, so it is pinned by digest and is not a release artifact.
16. **D-H16 No WP14 layout hints on HDFS in v1.** HDFS background recognition
    stays off. The question returns when HDFS has remote table Open and table
    plugins accept HDFS sources.

## Consequences

- **Path.** WP-H2 needs HD-0, HD-1 to HD-6 and the HD-8 fixture: nine PRs
  plus the optional HD-9, with the critical path HD-0, HD-1, HD-5, HD-6. HD-7
  follows WP-H2's native acceptance. WP-H3 needs HD-10 to HD-16: seven more
  PRs; HD-11 can start alongside WP-H2. Stages G to I stay unscheduled
  estimates.
- **Owner evidence actions,** which are not decisions:
  - prepare an isolated test vault and complete the positive keytab import,
    replacement, vault read and restart checks deferred on 2026-10-28;
  - run the WP-H2 checklist: B-HD1, B-HD6 to B-HD8, B-HD11, B-HD13 to B-HD18,
    B-HD20, and B-HD10 after HD-7;
  - run the WP-H3 (Stage F) checklist: B-HD33 to B-HD35, B-HD37 to B-HD41,
    B-HD43.
- **Disclosure.** Each Slice sends one AS-REQ that KDC operators can observe;
  the NameNode audit records the principal's `getfileinfo` and `listStatus`;
  Host name resolution exposes cluster host names to the resolver. The owning
  guides state all three.
- **Residual risks.** An issued service ticket stays valid until it expires,
  without server-side revocation (ADR-0224). GSS authenticates the service
  identity, not the remote binary. Tokio and allocator internals are not paid
  item by item (D-H2). DNS queries cannot be canceled; the pool only bounds
  their concurrency (D-H6).
- **Documents.** This change updates the HDFS implementation plan (C1/C2 and
  the role checklist), the execution plan, the decision index, the product map
  and the changelog. HD-0 updates the HDFS remote reading, Connections,
  Reader, accounting and controlled DataNode guides and adds the status
  prefaces. Settings stay unchanged; a later HDFS settings change uses local
  V9 and portable V8.

## Alternatives considered

- **Keep the linear plan** (all of Stage C, the Reader included, and Stage D
  before Stage E). Rejected: unrelated Reader work blocks browsing, the
  open-ended gates never end, and WP-H2 lands at least seven PRs later.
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
- The owner reopens any owner-accepted record named in the status.
