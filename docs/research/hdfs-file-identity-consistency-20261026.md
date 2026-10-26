# HDFS file identity and consistency for Parquet live reads

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Date: 2026-10-26. Research for [Research HDFS file identity and consistency for Parquet live reads](https://github.com/prisena/prisena/issues/754), under [Plan native HDFS browsing, Parquet inspection and SQL with Kerberos](https://github.com/prisena/prisena/issues/752).

## Status and exact sources

This is decision input, not an accepted source contract or native acceptance. The fixed destination is native `hdfs://`, Kerberos, directory browsing, and inspection/Preview/read-only SQL of one Parquet file. Directory-as-table Query and WebHDFS are outside that destination.

Repository baseline: `43f15d703096a0794935326396cc54f4aad6bde5`. Branch: `research/hdfs-revision-consistency-20261026`. Worktree: `/Users/xunixhuang/.codex/worktrees/hdfs-revision-research/prisena`. This note is uncommitted; no commit or push was performed. No Hadoop client was installed, no cluster was started or mutated, and no credentials were used. Source excerpts were inspected locally in `/tmp/prisena-hdfs-research`; those temporary downloads are not project artifacts.

The upstream source examined is Apache Hadoop **3.4.2**, tag `rel/release-3.4.2`, annotated tag object `eb4aeeff29fc3ffc00f207463766dab97ab7f5d0`, peeled commit **`84e8b89ee2ebe6923691205b9e171badde7a495c`** ([tag API](https://api.github.com/repos/apache/hadoop/git/tags/eb4aeeff29fc3ffc00f207463766dab97ab7f5d0)). This is a reproducible research reference, not a dependency/version selection. A different server or client version needs its own source check. In particular, any separately proposed Hadoop 3.5.0 disposable environment is a different cohort: these 3.4.2 findings do not qualify 3.5.0, and the eventual source/client/server/configuration proof must use the same recorded cohort.

## Findings

1. **An inode identity is not a content version.** HDFS status carries length, modification time and an optional `fileId` whose zero default is invalid. Block identity separately carries pool ID, block ID and generation stamp; `LocatedBlocks` carries file length, construction state and block locations. These are distinct observations, not one immutable-file token. Scope any admitted identity to the exact Connection/nameservice rather than treating an integer inode ID as globally authoritative. [Protocol schema][S1]

2. **Ordinary range metadata is path-based and unconditioned.** `GetBlockLocationsRequestProto` contains only `src`, offset and length; it does not carry an expected inode ID, mtime, snapshot ID or content revision. Its server implementation resolves the path for each request. A prior status check and this request are therefore separate operations. [Client protocol][S2] [NameNode implementation][S3]

3. **Keeping a stream is useful but does not supply snapshot semantics.** `DFSInputStream` caches locations, fetches uncached/retried ranges using its retained `src`, and merges newly returned block ranges. `fetchAndCheckLocatedBlocks` compares overlapping old/new block identities on one refresh path, but that is not a file-wide transaction or conditional read. Inference: reopening a mutable path for each range can plainly resolve successive replacements; a retained stream also cannot be claimed to prevent every mixture solely from the existence of its cache/check. Its concrete behavior under replacement and retries needs the chosen client proof. [DFSInputStream][S4]

4. **Even Hadoop PathHandle is not a lifetime lock.** `HdfsPathHandle.verify` compares optional inode ID and mtime. `DistributedFileSystem.createPathHandle` can use an inode-derived path to follow moves. Most decisively, `DFSClient.open(HdfsPathHandle)` explicitly limits constraint verification to open time and does not maintain those invariants throughout the stream lifetime. This applies to the Java reference client; availability and equivalent behavior in a selected Rust/C client remain unproved. [Handle][S5] [Handle construction][S6] [Client open][S7]

5. **Length/mtime/closed checks remain observational.** HDFS mtime does not advance while writing; append changes mtime on close, rename preserves it, and `setTimes` explicitly sets it. The FileSystem contract gives no isolation when another client changes a file. Checking inode ID + length + mtime before/after is stronger than path alone but is not a digest, lock or complete mutation detector; same-inode append/truncate plus restored timestamp/length can evade that tuple. [Filesystem introduction][S8] The NameNode's `isFileClosed` returns the current inode's construction state. A closed result is a momentary observation, not a read lease preventing a subsequent append or truncate. [NameNode implementation][S3]

6. **Snapshot paths are the strongest identified candidate, with a material open-file caveat.** Official snapshots retain a point-in-time namespace, block list and size and are accessed through `.snapshot/<name>`. They do not copy all data. [Snapshot guide][S9] However `dfs.namenode.snapshot.capture.openfiles` defaults to **false** in 3.4.2. When true it captures the NameNode-recorded length, which may lag written bytes unless the writer updates length. [Defaults][S10] Upstream tests demonstrate that when capture is disabled, an already-open file's earlier snapshot paths can keep growing with it; later enabling capture freezes the then-observed state. Thus `.snapshot` spelling alone proves neither closed-at-capture nor immutable open-file content. [Snapshot test][S11]

**Closed at capture is a distinct case:** `TestSnapshotFileLength.testSnapshotfileLength` creates a completed file, takes a snapshot, then opens the live file for append. It verifies snapshot checksum and original length before append, during hflush, and after writer close, while the live file grows. This is direct upstream test evidence for later append preserving the already-closed captured state; it is not evidence that a file already open at capture is frozen under the default setting. The test was read, not run here. [Closed-file snapshot append test][S13]

7. **Snapshot identity and availability need explicit binding.** Snapshot names can be renamed/deleted through the ordinary APIs; listing responses include a snapshot ID. [Snapshot guide][S9] [Protocol schema][S1] The NameNode clips snapshot block reads to snapshot size and reports `underConstruction=false` for a snapshot path, even if the live inode is under construction. Consequently that returned flag is not evidence of historical closed-at-capture status. [NameNode implementation][S3] Inference: detecting snapshot deletion and name reuse needs an admitted root/snapshot identity and fail-closed resolution, not an automatic live-path fallback.

8. **HA synchronization is not content freezing.** The FileSystem `msync()` contract establishes a minimum metadata-service state for later metadata replica reads; it does not freeze later mutations. The same specification leaves rename behavior of an already-open stream unspecified and says reads of a concurrently truncated region are undefined. [Filesystem API][S12] A chosen native client must prove its active/observer routing, failover, retry and stale-response behavior; successful HA retry is no substitute for retaining the admitted file/snapshot identity.

## Mutation and guarantee matrix

“Observe” below means a fact can be checked, not that checking it reserves the fact until the next read. A guarantee for closed snapshot members assumes a real retained snapshot and trusted correct HDFS; availability can still fail.

| Mutation | Ordinary path / reopened ranges | Held ordinary input stream | Snapshot member | Decision consequence |
| --- | --- | --- | --- | --- |
| Rename | Old path resolution fails; new name refers to the moved inode. [S8] | Open-stream rename behavior is unspecified by the API. Inode-derived handles can follow moves, but open-time checks do not freeze bytes. [S6,S7,S12] | Closed member's captured namespace remains the snapshot view. [S9] | Decide whether a Session follows inode identity or invalidates when the original path changes. |
| Delete then recreate / overwrite | New opens resolve the replacement; checking inode ID can distinguish observed replacement, while path alone cannot. [S1,S8] | Cached old blocks and later path resolution are not a promised pinned-descriptor contract. [S4,S7] | Closed captured member survives changes in the live namespace while snapshot is retained. [S9] | Never silently adopt replacement bytes into the Session. |
| Append after admission | Same inode can become under construction and grow; mtime may stay unchanged until close. [S8] | No lifetime unchanged guarantee; late locations/length observations require scrutiny. [S4,S7] | Closed captured state retains its old length/checksum through later live append; files already open at capture depend on capture policy. [S10,S11,S13] | A one-time closed check cannot establish immutability. |
| Truncate / truncate then append | Length and block state can change; metadata bracketing is not isolation. [S8,S12] | Reads touching a concurrently truncated portion have undefined outcome. [S12] | Closed captured size/block list provides old view; upstream tests also cover captured open-file truncate/append under explicit capture. [S9,S11] | Treat any detected change or unsafe read failure as owning source failure. |
| Writer still active at capture | Visible length/mtime can lag writes. [S8] | Under-construction read handling is not a completed Parquet-file promise. [S4] | Default false permits open-file snapshot growth; true captures NameNode-recorded length, potentially short. [S10,S11] | Historical capture/closed evidence must be stronger than a snapshot-path construction flag. |
| Snapshot renamed/deleted/name reused | Resolving its old spelling may fail or later name another snapshot. [S9] | No general stream availability guarantee from this study. | Name alone is insufficient persistent identity; snapshot IDs exist. [S1,S9] | Bind exact snapshot identity, fail on loss; do not reopen live/latest automatically. |
| HA failover / location refresh | Metadata replica freshness and retries matter. [S12] | Location refresh still uses the retained source spelling. [S4] | Snapshot semantics survive ordinary live changes; selected client/failover path remains to be tested. | A retry must preserve authority, identity, bounds and cancellation. |

## Fit with Prisena and candidate policies

Prisena's [Target Revision and Revision Witness glossary](../../CONTEXT.md) already distinguishes observed target state from a digest, snapshot or lock. [S3 source guards](../S3_REMOTE_READING.md#object-revision-and-session-publication) currently require ETag/version-conditioned reads, exact ranges and final validation. Those S3 fields cannot be renamed to inode/mtime and presented with the same meaning. The existing [Parquet reader](../../plugins/formats/parquet/native/src/source.rs) supplies the format-neutral range seam and the final Query fence, while [retained projections and Session publication](../PLUGINS.md#bounds-and-authority) require no source I/O for retained evidence and no publication after failed capture.

Viable alternatives for a later human decision, not choices made here:

- **Existing snapshot only, with qualified closed/capture provenance.** The caller selects a pre-existing snapshot; the adapter binds its exact identity/member/size, and refuses disappearance or replacement. No application snapshot creation is implied. Need an enforceable way to know the member was closed at capture or captured with the correct policy; current snapshot `underConstruction=false` does not answer this.
- **Ordinary closed files with an explicitly weaker observational tier.** Bind nameservice + inode + size + mtime and any bounded block evidence the chosen client can expose; bracket every operation and final Query with checks. Clearly disclose residual concurrent mutation/ABA risk. This is not equivalent to S3 conditional reads and requires an explicit cross-cutting contract decision if accepted.
- **Snapshot-qualified strong tier plus optional ordinary observational tier.** Keep guarantees and eligibility distinct. Do not silently downgrade a failed snapshot to the ordinary path.
- **Held inode/path handle plus block evidence.** This can improve rename/replacement attribution, but source review rules out claiming that the ordinary handle alone is immutable. Complete block inventory and every refresh route would need bounded admission and chosen-client verification before stronger claims.

For every alternative, once source invalidation is detected, preserve already-retained evidence, monotonically disable that Session's unsafe live reads, and require explicit fresh Open for a new state. Source change or final validation failure must not publish successful Query rows for the previous Target Revision. Those are existing Prisena obligations, not new HDFS guarantees.

## Smallest disposable proof and remaining gaps

No experiment was run in this research session. A later isolated, authenticated, fixed-version test should use one Parquet file spanning multiple HDFS blocks and deliberately separate footer, first-block and later-block reads. Record native RPC/block witnesses and byte hashes in test-only evidence. Exercise rename, delete+recreate, overwrite, append/close, truncate+append with restored mtime, open-file growth, snapshot capture false/true, snapshot delete+same-name creation, and failover/location/token refresh. Test both one retained input stream and the actual range-reader strategy; prove failure or exact old bytes rather than merely “the request succeeded.” All mutations belong only in the disposable test namespace.

The minimum composition proof must then run actual Prisena Open, bounded Preview and single-file SQL in the confined macOS Worker with Kerberos, cancellation, finite read budgets and final Query validation. This research does not qualify a client library, C ABI, macOS packaging, file-ID/closed/snapshot API exposure, encryption/erasure coding, arbitrary server versions, malicious administrators, atomic multi-RPC metadata acquisition, cancellation/drain, or native acceptance. The source-contract decision should keep these as explicit prerequisites rather than infer them from upstream Java tests.

## Primary sources

[S1]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/hdfs.proto
[S2]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/ClientNamenodeProtocol.proto
[S3]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java
[S4]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSInputStream.java
[S5]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/HdfsPathHandle.java
[S6]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DistributedFileSystem.java
[S7]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSClient.java
[S8]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-common-project/hadoop-common/src/site/markdown/filesystem/introduction.md
[S9]: https://hadoop.apache.org/docs/r3.4.2/hadoop-project-dist/hadoop-hdfs/HdfsSnapshots.html
[S10]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs/src/main/resources/hdfs-default.xml
[S11]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs/src/test/java/org/apache/hadoop/hdfs/server/namenode/snapshot/TestOpenFilesWithSnapshot.java
[S12]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-common-project/hadoop-common/src/site/markdown/filesystem/filesystem.md
[S13]: https://github.com/apache/hadoop/blob/84e8b89ee2ebe6923691205b9e171badde7a495c/hadoop-hdfs-project/hadoop-hdfs/src/test/java/org/apache/hadoop/hdfs/server/namenode/snapshot/TestSnapshotFileLength.java
