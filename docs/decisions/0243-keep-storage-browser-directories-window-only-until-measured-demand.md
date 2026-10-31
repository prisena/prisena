# ADR-0243: Keep Storage Browser directories window-only until measured demand; index memory before disk

- **Date:** 2026-10-31
- **Status:** Accepted (owner delegation 2026-10-31). On 2026-10-31 the owner
  wrote on [map #912](https://github.com/prisena/prisena/issues/912):
  "全都排上，全都按你推荐的方式设计，有些任务可以并发去实行，直到做完". The
  coordinator reads this as delegating the deferred gates D9–D11 to its
  recommendation; this record is that decision for D9. The coordinator adopted
  the recommendation and added the parity override in decision 2. The D8
  values cited here were adopted under the same delegation; WP-P measurement
  may revise them.
- **Scope:** D9 / WP13 of the
  [execution plan](../research/storage-browser-execution-plan-20261029.md):
  whether, when and within which boundaries the Storage Browser may hold
  per-directory state beyond its resident window, for revisiting, global
  ordering, complete search or exact counts. This record changes no code,
  dependency, wire type, Tauri capability, CSP or current behavior.
- **Related:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md)
  reserves `QuotaIndex` as a projection shape and leaves disk to D9, never for HDFS.
  [ADR-0238](0238-revise-storage-browser-contract-v2.md) holds the D8 resident,
  Slice and scheduler proposals.
  [ADR-0239](0239-complete-storage-browser-native-integration-seams.md) covers
  the native integration seams and D4 rebinding.
  [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md) is
  the credential vault.
  [ADR-0216](0216-own-prepared-descriptors-and-worker-scratch.md) is the
  precedent for Host-owned scratch.
  [HDFS remote reading](../HDFS_REMOTE_READING.md) gives the HDFS discovery
  ceilings and its no-index rule.
  [Complete design](../research/storage-browser-complete-design-20261029.md)
  §§6.2–6.3 describes the window and quota-index modes.
  The [design research](../research/storage-browser-index-d9-20261031.md)
  holds the evidence and the triggered designs.

## Context

The observation core keeps at most 20,000 resident rows (32 MiB) per directory
lease and reclaims only rows the user has already browsed. Its runner keeps
fetching without waiting for the UI. When unread rows fill the resident set, the
Pass stops with `ResidentCapacity` and becomes `CoverageLimited`. Navigation is
always `ResidentWindow` with `RetainedOnly` relocation. Sorting and the name
filter apply only to resident rows, and `NameWithinQualifiedIndex` is refused
as `UnsupportedProjection`. In a directory of one million entries, the reach of
one observation is:

- Local: the first 10,000 entries in getattrlistbulk (hash) order.
- AWS general buckets: about 20,000 keys in byte order, unless the user pages
  while the listing is still running.
- SFTP and FTPS: about 20,000 entries in server order. Even without the
  resident limit, the generic Slice would stop an SFTP listing near 200,000
  entries: its 2,000-batch limit (`policy.rs:486`) is reached first, because an
  SFTP batch never spans two READDIR replies and a reply holds about 100
  entries (`driver/sftp/operation.rs:10`, `:1250`); the 4,096 requests and
  64 MiB of source bytes would allow about 400,000. Pure-FTPd's default
  listing limit truncates at 2,000 entries on the server side.
- HDFS: 5,000 entries, under its own contract.

The S3, SFTP and FTPS figures are inferred from the code and from the WP10a
and WP11a measurements; the WP13-M measurements check them. The frontend
offers no sort or search. It already discloses incomplete listings
and earlier windows that were not kept.

No demand for revisiting, ordering, searching or counting such directories has
been recorded on #912. The new browsing path is still opt-in, no source has
passed native acceptance, and the WP-P measurements are in progress.

An index cannot continue a listing the source cannot resume. It cannot recover
entries the server truncated or skipped, and an indexed Pass is a segmented
observation, not a snapshot. Several needs do not require an index at all:

- ordered, seekable sources can relocate with StartAfter;
- complete search, counts and top-K can each be answered by one bounded
  streaming pass.

The application persists no listing today. Settings and the Workbench State
Document hold no Root reference or listing, and the glossary rejects a
"persisted bucket inventory".

The only embedded database in the Host graph is the vault's SQLCipher 4.19.0
build (rusqlite 0.40.2 through the pinned `prisena/rusqlite` patch). That build
has three process-wide properties a Host disk index would inherit:

- it is compiled with `TEMP_STORE=3`, so temporary b-trees always live in memory;
- `cipher_memory_security` is a process-global switch that can only be turned
  on. Once the vault turns it on, every SQLite allocation is mlocked and every
  free is overwritten and munlocked;
- the `cipher_default_*` settings are process-global.

A compact in-memory index of one million entries with 60-byte names is
estimated at about 100 MB, within D8's proposed 512 MiB per-Root reservation.
This is an inference; a prototype measures it.

## Decision

1. **No index in v1.** The resident window is the only projection.
   - `QuotaIndex`, `IndexedWindow`, `SourceKeySeek` and
     `NameWithinQualifiedIndex` stay reserved. A request for an index sort is
     refused as `UnsupportedProjection`, and navigation reports
     `ResidentWindow`.
   - The Storage Browser writes no observed name, listing or index to disk.
   - Documentation states what large directories cannot do, using the per-source
     reach above.
2. **Triggers, gated by remedy.** Each remedy of clause 3 starts only when its
   own gate below holds. The triggers are:
   - **T1 (demand):** a recorded request on #912 or a sub-issue names the
     source kind, the directory's entry count above that source's reach, and a
     needed capability: revisiting a reclaimed range, a whole-directory order,
     complete name search or an exact count. The owner's native acceptance
     package includes a step that browses a directory of at least 100,000
     entries and records whether the disclosed coverage blocks the workflow.
   - **T2 (no cheaper remedy):** the need cannot be met by remedies (a) and
     (b) of clause 3. Either the need is free scrolling over a complete order
     of an unordered source, or WP-P measures one traversal of the reported
     directory class at more than 30 s (a proposal).
   - **T3 (feasible):** one valid operation can traverse the target directory.
     A RestartOnly source must finish within the index-build Slice under
     injected RTT. Resumable sources must finish within an overall build bound.
     Both bounds, including a batch limit large enough for the directory (a
     1M-entry SFTP traversal needs about 10,000 batches), are proposed in the
     design research and set by D8.
   - **T4 (ready):** the new path is the default (WP-F merged), the target
     source has passed native acceptance, and the D8 values have been
     reviewed against the WP-P measurements and revised where they differ.
   - **T5 (disk):** measured demand exceeds the memory quota that D8's
     per-Root and process reservations can fund.

   The gates:
   - **(a) ordered paging (WP13-A) and (b) streaming passes (WP13-B):** T1 and
     T4. T2 does not apply to them: they are the cheaper remedies it refers to.
   - **(c) the memory index (WP13-C):** T1 to T4, where T2 means that (a) and
     (b) are not enough.
   - **(d) a disk spill (WP13-D):** T5, after (c) exists, and a new record that
     satisfies clause 5.
   - **Parity override (coordinator, 2026-10-31):** if WP-P measures that, on
     any source, the new path reaches fewer entries of a directory than the
     legacy path, or orders them worse, T1 counts as met for that source and
     T4 no longer requires WP-F to be merged. The override applies only to (a)
     and (c); the rest of their gates still applies (for (a), the rest of T4;
     for (c), T2, T3 and the rest of T4). WP13-A and WP13-C then become
     candidate prerequisites of WP-F, and the gap must be closed, or
     explicitly accepted on #912, before WP-F merges.

   The coordinator decides under the standing delegation, using T1 records,
   WP-P measurements and acceptance results. It records a go or no-go with data
   links on #912 when WP-P publishes, when the owner acceptance package
   completes, when WP-F merges, and on every T1 report. The owner may override
   any of these.
3. **Remedy order once triggered.**
   - **(a)** For ordered, seekable sources, use on-demand forward paging that
     pauses at a batch boundary with a transferable continuation, and
     StartAfter relocation for AWS general buckets. HDFS waits for an HDFS
     owner revision of cross-Slice continuation. No index is built.
   - **(b)** Answer complete name search, counts and top-K with bounded
     streaming passes.
   - **(c)** For free scrolling over a complete order, or repeated queries, on
     unordered sources, use a session-owned in-memory index with a quota.
   - **(d)** Spill to disk only under T5 (clause 2). A disk spill needs a new
     ADR that satisfies clause 5.
4. **Boundaries for any index (memory or disk):**
   - **Activation and ownership.** An index is built only on an explicit
     per-directory native gesture. It is owned by its observation lease and
     never outlives the document generation or the process. It is never
     reused across Windows, owners, processes or launches.
   - **HDFS.** Not available while the HDFS contract forbids it.
   - **Bounds.** Counts and bytes are bounded per index and per process,
     including permutations, and are reserved through the browser scheduler
     before allocation. At the bound the index reports a partial state; it
     never grows past it. A build is one finite operation that the UI cannot
     renew.
   - **Evidence.** An index row is a past observation of one named Pass, with
     that Pass's completeness basis, interval and epochs. It is never presented
     as current and never upgraded to Qualified by indexing. Absence from an
     index is never evidence of absence beyond that basis.
   - **Contents.** An index holds no secret, content byte, grant, token or
     native continuation.
   - **Authority.** An index row authorizes no source access. Open re-resolves
     through `CurrentNameBinding`, and `SameObservedObject` from an index row is
     refused.
   - **Vault lock.** Locking the vault does not drop an index. It pauses
     rebuilding, which needs a credential acquisition.
   - **Release.** The index is released by any of: lease release, document
     reload, Root removal, Window close, Forget Mount, Connection deletion or
     revocation, a directory binding, capability or policy epoch change, or
     app exit. After rebinding it stays stale until the Root is activated again.
5. **Floor for any future disk spill:**
   - **Separation.** Never the vault's database, files, directory or keys.
   - **Encryption.** Ciphertext at rest under a random per-index key that is
     held only in process memory and derived from nothing else. There is no
     plaintext fallback.
   - **Location and cleanup.** A Host-owned, per-process 0700 directory under
     the per-user temporary directory, with bounded descriptor-relative,
     no-follow cleanup, and a startup sweep of directories whose owner lock is
     not held.
   - **Quota.** It covers database, journal and temporary storage.
   - **Global SQLite state.** No change to process-global SQLite or SQLCipher
     state: no `cipher_memory_security`, no `cipher_default_*`, no
     `sqlite3_config`, no heap limits, no shared cache.
   - **Query plans.** Index-only. Under `TEMP_STORE=3` a temporary b-tree is
     unbounded memory.
   - **No erasure claim.** No claim of secure erasure.
   - **No new package.** Any new crate edge is recorded with that ADR, with
     `scripts/check-host-graph.sh` updated together.

## Consequences

Large unordered directories stay window-bounded, at the per-source reach above,
with existing disclosure. No sort, search or total count is offered beyond the
window. No privacy surface, dependency, wire or policy change follows from this
record.

The WP13 cards become trigger-gated:

- WP13-A: ordered paging;
- WP13-B: streaming queries;
- WP13-C: memory index, with its contract change request;
- WP13-D: disk spill.

Only documentation, one core regression test, the WP-P trigger measurements
and an optional source-order disclosure (WP13-U) are scheduled now.

The disk-first target of complete design §6.3 is replaced by the order in
clause 3. The research document remains as history. If (c) is ever built, it
needs a contract change request: a projection request, index status, size and
time sorts, and an `IndexCapacity` limit reason. It also needs a D8 addition
for the index-build Slice, including its batch limit.

## Alternatives considered

- **The complete design §6.3 disk index now.** Rejected: no recorded demand,
  an opt-in path, a new persisted-listing surface, and in-process SQLCipher
  costs (global memory security, `TEMP_STORE=3`, global defaults). It would be
  L-sized work.
- **An in-memory index now.** Deferred for the same lack of demand. It is the
  first index choice once triggered.
- **Raising the resident or scan caps instead of indexing.** About 0.5–0.6 KB
  per resident row (an inference from WP8) puts one million rows at about
  500–600 MB, and revisiting and ordering would still be missing. Raising
  Local's scan cap remains a D8 option within (a).
- **A persisted cross-launch index.** Rejected: listings outlive the session,
  validity across Bindings and Revisions is unprovable, and the glossary
  rejects persisted inventories.
- **A plaintext disk index.** Rejected: crash residue would be readable.
- **Indexes shared across Windows or owners.** Rejected: authorization
  semantics differ, and v1 has no cross-owner merging.
- **Indexing HDFS.** Excluded by the HDFS contract. Name-based StartAfter is the
  HDFS route once its owner revises cross-Slice continuation.

## Revisit when

- A trigger evaluation passes.
- WP-P measures a reach different from the per-source reach above.
- The HDFS owner revises cross-Slice continuation or the discovery ceilings.
- The D8 resident or scheduler values change materially.
- A catalog or inventory source (for example S3 Inventory) offers equivalent
  server-side state.
