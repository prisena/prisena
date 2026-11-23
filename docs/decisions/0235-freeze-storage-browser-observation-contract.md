# ADR-0235: Freeze the Storage Browser observation contract

> **HDFS refusal supplement, 2026-11-23:** [ADR-0300](0300-preserve-hdfs-file-layout-refusals-in-storage-browser.md)
> records CR-7 for two v2 HDFS file entry kinds and their terminal Open
> refusal codes. [#1220](https://github.com/prisena/prisena/issues/1220)
> owns source and presentation integration.

> **Driver preparation amendment, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) gives each Connection Revision a Storage Session that browsing and reading share. It replaces decision 2's fresh per-operation HDFS service credentials in preparation and, for the connections of one Connection Revision, the exclusion of cross-owner network pooling. The observation contract, its wire protocol, the HDFS listing rule and limits, S3's acquisition mode under D2 and the separation of browsing from read authority are unchanged. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The original body below is unchanged.

> **Wire supplement, 2026-11-02:** [ADR-0247](0247-carry-passive-layout-hints-in-browser-status.md) (CR-5) adds ADR-0244's optional passive layout hint to view status. Current producers omit it; matching and presentation remain separate work. The original body below is unchanged.

> **Partial lifecycle amendment, 2026-11-02:** [ADR-0246](0246-retain-prepared-work-through-storage-browser-rejection.md) (CR-4) replaces decision 2's assumption that every Ready preparation releases synchronously. Explicit rejection transfers actual unfinished actor ownership and its original payment to Scheduler quarantine; raw Drop alone is not that handoff. The original body below is unchanged.

- **Date:** 2026-10-29
- **Status:** Accepted. On 2026-10-29 the owner accepted the storage browser
  execution plan and chose the recommended default for its decision gates
  D1–D8 in one correctable selection; D1 accepts this record. No new browser
  behavior is enabled by it.
  Amended by [ADR-0238](0238-revise-storage-browser-contract-v2.md) (CR-1).
- **Scope:** WP0's native namespace/observation interfaces and generated
  WebView projection protocol. Source reads, credentials, dependencies, Tauri
  permissions and accepted HDFS policy remain with their existing owners.
- **Related:** [complete design](../research/storage-browser-complete-design-20261029.md),
  [execution plan](../research/storage-browser-execution-plan-20261029.md),
  ADR-0140, ADR-0155, ADR-0224, ADR-0226, ADR-0227 and ADR-0228.

## Context

The current `workspace_root.rs` owns Local directory streams and S3 listing
tokens directly. Storage Browser's dependent work packages need one frozen
contract before they implement observation, adapters and the frontend in
parallel. A common page token would erase the differences between ordered
S3 continuation, HDFS traversal-owned cursors, SFTP connection handles and
FTP/Local streams. Ordinary protocol termination also cannot prove that a server omitted no entries.

## Decision

1. Freeze `workspace_browser/contract.rs`, `wire.rs` and their registered
   `prisena-schemas` roots as one contract. The module lists in `mod.rs` and
   `driver/mod.rs` are not frozen: wave-1 WPs append their own declarations,
   and the coordinator merges those conflicts without a CR. After WP0 merges,
   changes use the execution plan §5.2 CR process, with downstream impact and migration
   recorded by the contract owner. Generated files are regenerated together.
   This implementation contains types, traits and pure rules only; it
   installs no runtime, command, Driver or callable placeholder.
2. Keep the native contract crate-private. `NamespaceDriver` statically
   selects a source-specific operation and continuation type; it is not a
   dynamic plugin interface. Both `prepare` and `begin` take `&self`: the core
   clones `Arc<D>` into independent async tasks, so an unfinished background
   reservation cannot require a write lock before a ready foreground operation
   begins. Mutable protocol state belongs to the returned Operation; short
   Driver interior locks never span await. `ChangeHintSource::subscribe` and
   its control factory also use shared receivers.
   `prepare(request, stop)` returns native-only
   `Prepared<Grant>` with the obtained Generation, exact original intent,
   reservations and preparation cost. Remote Grant is move-only, has no serde,
   and either has no Debug or redacts secrets; Local can use `()`. S3 carries
   its exact AccessLease/signing material under the selected acquisition mode,
   HDFS fresh original-Binding NN service credentials, and SFTP/FTP approved
   vault-static material. Preparation is on the Driver because protocol-specific
   acquisition/material and reservation ownership must reach that same adapter;
   a second authorizer trait would leave that handoff unspecified.
   HDFS reserves an NN channel before starting the finite Slice clock, then
   charges KDC acquisition and subsequent queueing to it. The pre-Slice channel
   wait has a separate bounded deadline. The stop handle exists before either
   stage. Preparation and watcher startup return `PreparationResult<T>`:
   `Result<T, Box<PreparationFailure>>`. A failure carries the original operation
   and Binding, sanitized category, cumulative preparation cost and any retained
   owner. Failed KDC attempts remain chargeable to that Binding; costs are
   recorded once per operation, not added twice when a later stage rejects it.
   Preparation work that has not exited (an unjoined KDC or connect task)
   transfers to endpoint quarantine with its original payment; None means
   actual release, never a timeout-based zero. Failure reporting is included in
   the pre-reserved control quote.
   `Prepared::into_operation` freezes Generation/deadlines without renewing time
   and moves grant/reservations into `PreparedOperation`, consumed by `begin`.
   Arithmetic rejection or begin admission failure (`reject`) keeps that cost
   in the same failure type and drops the idle grant and reservations at once:
   a Ready preparation has no unfinished work, so the drop is the actual
   release and, for example, an HDFS NN channel permit is available again
   before the failure returns. Debug never prints a Grant.
   `begin` creates state without I/O, `next` owns bounded batches, and `finish`
   drains/settles even failures; begin cannot replace the Generation. Async
   futures admit S3/HDFS networking; Local uses an owned blocking worker. An independent
   cloneable `StopHandle` can stop dispatch while `next` exclusively borrows
   protocol state. Body reads are absent. Continuations retain their source,
   directory/query/capability and original resource ownership. Neither prepare
   nor next is cancel-safe: the core signals StopHandle and keeps polling the
   future to completion/terminal steps before finish, rather than dropping a
   future through timeout/select. Optional `ChangeHintSource`/subscription/control
   expose bounded paid batches, overflow/RootChanged/checkpoint-loss reasons and
   correlated flush completion. Flush does not prove caught-up or a source barrier.
   `ChangeHintRequest.scope` may name one directory or a Root/subtree with frozen
   path-depth, raw relative-path byte and observed-directory count bounds.
   One stream serves one owner/Root binding; changes to current interests update
   the bounded core map without restarting it. Subtree hints carry raw relative
   components, and `route_subtree_hint` picks the deepest current observed
   directory by component prefix, conservatively falling back to the Root.
   A path that is itself an observed directory also dirties the observed
   listing that contains it, since the event may name a changed directory or
   the item itself (deleted, renamed or replaced).
   The core checks the watch's current owner/Root epoch first. Overflow, root
   change, checkpoint loss, wake or watcher failure invalidate the already-
   observed subtree. Path/map/dirty capacity failures retain one Root-dirty
   marker; reconciliation walks only bounded existing interests under budgets.
   These are hints, not coverage, persistence or recursive source/read authority.
3. Freeze multi-axis `SourceTraits` for each directory/volume in a capability
   epoch; `source_traits(directory)` preserves Local cross-volume lookup rules.
   Client, server, configuration/authorization and application qualification are separate;
   Unknown, Unsupported and NotQualified remain distinct. Source order is
   separate from lookup semantics. HDFS uses signed-byte lexical order
   (`DFSUtilClient.compareBytes`, vendored Hadoop source lines 334–341), S3
   general buckets use unsigned UTF-8 byte order, and unordered sources claim
   no global name order. S3 directory buckets remain NotQualified; compatible
   endpoint consistency/order are Unknown until qualified.
4. Separate ObservationLease, EnumerationPass and finite OperationSlice.
   A Slice freezes original Binding/Revision, owner, scope/query, purpose,
   limits, deadline, Generation, capability/policy epochs and cleanup allowance.
   `admit_request` mints a non-cloneable DispatchTicket for each dispatch;
   `complete_request` consumes it and returns ObservedResult or RefusedResult;
   an unregistered, consumed or mismatched ticket returns InvalidTicket.
   Both dispatch and cleanup tickets carry authority-assigned unique identities.
   The authority registry atomically checks every frozen fact and consumes each
   ticket once; visible fields/non-Clone alone do not prove authenticity.
   `settle_operation` records real work and retained owners. HDFS attempts
   clamp to operation and Generation deadlines; S3 rejects revoked late
   results without retroactively invalidating dispatched work at natural
   credential expiry. New sources declare their completion profile. Cleanup
   dispatch is separate and cannot acquire credentials, expand endpoints or
   read user data. Quarantine retains payment and permits until actual release,
   first pausing the affected Connection/endpoint at its limit.
5. Resident identity is `(directory binding epoch, complete raw name, facet)`;
   `ResidentKey::of` ignores kind, native object identity, size, mtime and ETag.
   DirectoryBindingEpoch is process-global, strictly monotonic and never reused,
   including across Roots/owners; exhaustion refuses new bindings instead of
   wrapping. Unknown→File does not change the ResidentKey. S3 object/prefix
   facets remain distinct.
   Identity is stable only while resident/pinned and grants no source access.
   Cross-operation identity can detect Local dev+ino+birthtime or HDFS fileId
   replacement; unsupported sources cannot detect every same-name ABA.
   Ordered range selections use native interpreted projection anchors; unordered
   selections cover retained rows. Pins and implicit ancestor retention are
   bounded and cannot silently evict focus. Current-name Open and same-observed-
   object Open remain separate intentions for independent source admission.
6. Keep enumeration end, projection commit and resource release separate.
   EndEvidence includes legal termination, processing of prior dispatched
   replies, applicable binding/query, range consistency and omission counts.
   CompletenessBasis is Qualified(profile, scope), ServerReported,
   KnownTruncated or Unknown. Normal EOF/226 never upgrades qualification;
   omissions degrade it. Completed traversal is not an atomic snapshot.
   Partial, CoverageLimited and ProgressLimited retain their reason and restart
   semantics. A timer/network recovery alone cannot clear a capacity limit.
   NameBinding probes carry their kind, observation interval and evidence
   generation; old object handles do not prove current name presence. Batch/range
   evidence has no entry generation; probe/entry evidence has Some of the exact
   entry generation, and absence checks reject batch-level evidence.
   One finite operation may carry a bounded paid batch of NameBinding probes
   in one directory, with per-operation count/bytes in BrowserPolicy.
   HDFS preserves its special directory returns but currently has no per-name
   probe, caller marker or cross-Slice continuation. Its declaration is
   RestartOnly, ForwardOnly, RestartTraversal and RangeRelisting NotQualified;
   begin rejects StartAfter and continuations from another Slice. One Slice
   lists one directory; another Slice starts a new traversal. Qualified interval
   re-listing also needs an HDFS-owner-approved native cursor form. The leaf's
   location-free getFileInfo directory-kind check precedes getListing; Host
   admission of that existing leaf call remains pending. #915's current
   [discovery contract](../HDFS_REMOTE_READING.md#discovery-and-cursor-ownership)
   governs these refinements of the earlier research design.
7. WebView controls are observe, advance(Next/AtAnchor), release, ack and
   controlled reset, all with monotonically sequenced bounded receipts. Native
   derives owner and document epoch; WebView supplies neither as authority.
   Identical retained requests replay, conflicting payloads refuse, evicted
   sequences return RetryWindowExpired. Document replacement retires all old
   browser leases; old calls return OwnerEpochGone. An already activated
   process Root and a configuration-restored NotActivated Root stay distinct.
   Observe distinguishes PreserveActivation from an explicit ActivateForBrowsing
   intention; restoring/rendering interest cannot log in an inactive Root.
   An already activated Root retains its existing finite-operation policy.
   New observations carry Root/parent-view entry references with no pins;
   updates use ExistingObservation to resolve their own retained directory,
   independent of a parent's later view reset/release. Pins stay in that view.
   Each input root has a native pure `validate` method: references, UTF-8 bytes,
   array counts, window rows and JavaScript-safe integers are checked before
   accepting it. Receipts distinguish `Sequenced { requestSequence, outcome }`
   from `SequenceExhausted {}`. The latter never echoes an unsafe integer;
   the frontend resolves the invoking command by its local correlation and
   does not advance a delivery/request watermark from that reply. Native rejects
   the request before changing the replay ledger/high-water mark, without
   rounding, clamping or stringifying its sequence. The facade bounds
   encoded input before serde and applies live authority checks afterwards.
   Entry and Entry-directory-reference both use an optional child binding epoch:
   None means non-navigable and is refused, never replaced with an implicit
   current binding. One receipt union distinguishes accepted commands/refusals.
8. Snapshot, Patch, Status and ResetRequired share lease/epoch/sequence; event
   epochs and sequences are both in 1..=2^53−1, matching view references.
   Segmented snapshots declare totals and ordered chunks with begin/end/abort;
   old views remain until atomic commit. Patch declares exact base and complete
   retained window order. Standalone Status carries the `(epoch, sequence)` of
   the committed content it describes, independently of its event envelope's
   stream sequence. Between Begin and End it applies only to the old retained
   view (which may be in the previous epoch during reset), never to staging.
   None is valid only before the first committed view. End atomically publishes
   content and embedded status; subsequent Status must name End or a later
   committed Patch and have a later event sequence. Delayed old-view Status is
   refused. Status during a pending snapshot does not advance ACK eligibility.
   ACK only follows reducer application at a sent atomic
   view boundary, never a partial snapshot or sequence beyond last-sent.
   Reset latches once with reserved control capacity and replaces the projection
   without automatically restarting a valid Pass. ViewCursor/anchor reference
   native window records; source checkpoint, native applied observation and
   delivered/acknowledged sequence stay three separate watermarks.
9. Freeze error classifications through wire, including credential absence,
   authentication failure, revoke, expiry, permission, endpoint, throttle,
   operation deadline, trust, protocol, capacity, path, absence and cancellation.
   Recovery categories distinguish bounded network backoff, authentication
   pause, trust repair, budgeted permission recheck and explicit activation.
   OperationExpired means only exhaustion of the finite operation wall deadline.
   Individual request and KDC timeouts are EndpointUnavailable (bounded backoff);
   authentication rejection is Unauthorized (no automatic retry). WP5/WP7 must
   remap the old remote_discovery/workspace_root classifications accordingly;
   WP0 does not modify those paths.

## Decision gates and numerical limits

- **D1:** Accepted on 2026-10-29 with the owner's selection above.
- **D2:** FreshPerOperation is selected for each finite S3 operation;
  WP9 enables it and updates the S3 and Credential Vault guides. Until then S3
  keeps mounted-root lease semantics and discloses them in Freshness, so both
  MountedRootGeneration and FreshPerOperation stay representable.
- **D3:** BudgetedWhileActivated, under the complete design's §5 rules, is
  selected for HDFS. It is not current behavior: WP-H2 implements it, and the
  per-Binding KDC acquisition budget and calibration cadence still need HDFS
  owner values. Until those values exist and WP-H2 passes native acceptance,
  HDFS uses ExplicitAndManualOnly, and KDC/NN errors
  stay classified.
- **D4:** Rebinding(AwaitingActivation) is selected: a later browsing gesture
  activates the new generation. ReactivatePreviouslyVisible stays representable
  but is not selected. Existing Session/Run bindings do not migrate with a
  Browser Root.
- **D5:** Hand-written minimal FSEvents FFI is selected for WP4; no crate is adopted.
- **D8:** `BrowserPolicy::pending_d8` has a version/epoch and explicit
  PendingD8 sections, not runnable numerical defaults. Projection, native batch,
  protocol input, locators, Slice/cleanup, IPC, queues, resources/quarantine,
  calibration and fairness have distinct parameters. Hidden copies, pending
  baselines, snapshot double buffers and serialization require funding.

The wire needs finite schema limits before D8: references 128 ASCII bytes,
raw names 4,096 bytes encoded as at most 8,192 hex characters, display names
16,384 bytes, other text 4,096 bytes, 500 entries per event, 20,000 rows per
segmented snapshot/order, 500 pin intents per collection and 64 recognition
candidates. Encoded event/snapshot ceilings are 8/64 MiB. These are structural
encoding envelopes, not new operational/acceptance budgets; D8 must choose
values inside them or request a CR. Producers enforce byte and aggregate
limits before allocation. Generated validators cover output roots only and
check collection/character bounds; native input roots' `validate` methods check
the same constants plus UTF-8 bytes and shape coherence. Native authority and
live-reference checks remain required; neither validation nor schema grants access.

Historical baselines remain labelled in `contract::baseline` with source
references: Host omitted limit 100; `src/evidenceWindow.ts` default 50/max 500;
Root 20,000 entries/1,024 cursors/256 cached directories; Local scanned
10,000/visible 5,000. HDFS ceilings are copied from
[HDFS remote reading](../HDFS_REMOTE_READING.md#first-policy-ceilings): 15 s,
64 NN batches, 192 attempts, 64 MiB, 4,096 statuses/batch, 8 MiB frame/16 MiB
decoded, public page 500, connect 5 s/NN attempt 15 s and cleanup grace 5 s.
The same guide's Retries row fixes 3 attempts per logical NN call; its
Application aggregate row reserves 32 MiB for retained Host discovery. Its
“Discovery and cursor ownership” section keeps 10,000 inspected/traversal,
5,000 visible/directory, 1,024 cursors/Root, 256 cached directories/Root and
20,000 entries/Root in force until an owner-approved measured revision.
They remain original aggregate-account sublimits, not extra Browser credits.
HDFS background reservation uses at most one NN channel and never the last
free one, with foreground precedence. Multi-directory Slices and cross-Slice
resumption are not admitted; a revision of the HDFS guide is required for either.

## Consequences and alternatives

The contract is intentionally broader than the first implementation, so
downstream packages can express planned failures and unavailable states without
inventing alternate wire types. No source, read, dependency or trust profile is
adopted merely by adding an enum variant. QuotaIndex is a reserved projection
shape; disk persistence remains D9 and is not used for HDFS.

A universal filesystem/read interface was rejected because it would merge
browsing and source authority. A single continuation string or Boolean
completeness flag would lose handle/stream lifetime and server omission facts.
Cross-owner network pooling and permanent identity maps are outside v1.

## Verification and downstream work

WP0's pure tests cover signed/unsigned order and markers (B25), identity
facets (B02), end/omission semantics (B04/B06/B21), ACK and patch bases (B09),
receipt windows (B10), completion deadlines (B11/B30), state/evidence ordering
(B05/B12), concurrent prepare/begin on one Arc Driver, failed-acquisition cost
and grant/reservation transfer, ticket registration, bounded probe/hint
batches, input-root validation and Status/snapshot targeting, and recovery
categories (B14/B28). Root hint routing checks bounded current interests and
component-prefix selection without claiming native FSEvents acceptance.
Schema tests cover exhaustion receipts without numeric echoes, positive event
epochs, explicit bounds,
native-only field exclusion and drift (B16's contract portion). These are
**design-correctness** evidence only, not completed scenario acceptance.

WP1 supplies simulation, WP2 the core/authority/delivery/scheduler, WP4 Local,
WP5 S3, WP6 generated-type projection/reducer, and WP-H1 HDFS. WP7 wires native
commands, owner/document fencing, registry changes and error projection.
WP10a/WP11a implement their protocol state and cleanup after D6/D7. Protocol
fixtures, native application acceptance and performance measurement stay with
those packages. B01–B31 as a whole remain unaccepted by WP0.

## Revisit when

An adapter cannot represent its qualified semantics, D8 needs a larger wire
envelope, or a new source/index/read scope needs authority not represented here:
use a CR and the relevant owner decision, not an interpretation of an opaque
cursor as provider state.
