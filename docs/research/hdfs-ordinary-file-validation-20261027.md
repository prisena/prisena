# Ordinary closed HDFS file: source-decision input, 2026-10-27

Read-only investigation for [Define HDFS source authority, revision checks and bounded reads](https://github.com/prisena/prisena/issues/758). No policy, service, credential, application,
worktree, issue or dependency changes. Hadoop 3.5.0 source commit is
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`; client is published hdfs-native
0.14.6 SHA `8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`
plus the inventoried eight-file finite GSS proof patch. [The source inventory](hdfs-ordinary-file-source-inventory-20261027.json)
records the seven additional public source downloads and three path-check downloads. No mutation
or failure-injection proof was run.

## Recommended target

Preserve ordinary closed replicated single-file inspection/Preview/read-only
SQL. The honest implementable gate is **frozen-witness validation with
provisional results**: capture one nonzero file ID, closed live state, visible
length and complete ordered block vector; retain that exact source/Job owner;
read only captured tuples into bounded private range buffers; verify fresh
NameNode identity/state/vector after the range before returning it as a
successful range; then drain all payload/retry activity and repeat final
validation before success/row publication. Observed mismatch, missing metadata,
recovery/under-construction state, expiry or an inability to finish a fence
fails the operation. No adopting replacement maps or publishing successful
partial results.

What that can presently promise is precise and useful: every successful result
passed all required observations; every request used the captured block tuple,
range and original authority; no successful result survives an observed
revision change. It is **not** a native conditional read, read lease, file
snapshot, cryptographic content version or proof that every intermediate
mutation was detected. A stronger “all bytes are the captured closed version”
claim is a viable qualification target, not established by source inspection.
Do not silently equate the observable witness with that stronger assertion.

A coherent ordinary-file design therefore remains supportable as a candidate;
absence of If-Match does not force snapshot-only support. Conversely, a target
requiring an unconditional no-mixture guarantee cannot be declared implemented
merely by accepting the observational protocol. Keep the strong ordinary-file
source gate open until the exact client/server mutation proof supports it.

## Why the candidate is materially stronger than length/mtime

- A located status can return file ID plus length and the live inode's UC flag
  and blocks in one NameNode filesystem-read-lock operation; this is preferable
  to pairing a boolean-only `isFileClosed(path)` with an unrelated status call.
  Snapshot paths have the already documented different UC interpretation.
  [status construction](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java#L424-L497),
  [lock](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java#L3495-L3523).
- Normal append first sets UC under the global write lock. Preparing an
  appended block calls a new generation-stamp path; a partial truncate uses
  a new GS on the original block or a newly allocated copy-on-truncate block.
  Recovery also obtains a new recovery GS and eventually commits GS/length.
  Thus restoring length/mtime does not generally restore the original vector.
  [append](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirAppendOp.java#L179-L226),
  [append GS](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java#L6035-L6064),
  [truncate](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirTruncateOp.java#L219-L284),
  [recovery](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java#L3878-L3889).
- Sequential contiguous block allocation increments and skips conflicts, and
  rejects wrap into negative IDs. Normal GS allocation increments and is logged.
  This is evidence for ordinary-operation monotonicity, not an eternal global
  version identity: counters have load/reset/set paths; replica reconciliation
  can replace its in-memory GS from disk, and failed metadata rename can restore
  an old replica GS. Do not claim every replica metadata field is monotonic.
  [block allocator](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/blockmanagement/SequentialBlockIdGenerator.java#L48-L71),
  [GS allocation](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java#L5903-L5933),
  [disk reconciliation](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/fsdataset/impl/FsDatasetImpl.java#L2913-L2956),
  [failed GS bump](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/LocalReplica.java#L375-L394).
- Some harmless ABA operations can return to the same vector: append whole new
  tail blocks then truncate them, or move a file away and back, need not change
  the retained original prefix. Concat appends source blocks and deletes source
  inodes. A vector match need not mean “nothing happened”; the qualification
  must establish that any undetected normal transition leaves the admitted
  bytes unchanged. [concat](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirConcatOp.java#L229-L258).

## DataNode identity and locking: additional patch only for additional claims

Current `BlockSender` rejects older replicas but **accepts a newer replica GS
and rewrites the requested block's GS**. The normal read response carries no
attested actual-replica GS/length. Current controlled server inventory changes
only `SaslParticipant` and `SaslDataTransferServer`; it does not change this
behavior. An actual exact-GS receipt/refusal would require additional source
and probably response/client admission changes beyond the accepted finite
handshake experiment.
[GS comparison](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/BlockSender.java#L259-L284),
[read response fields](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/datatransfer.proto#L279-L308),
[current server inventory](https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/spikes/hdfs-service-ticket-gss-proof/server/source-inventory.json).

Changing `< / >` to `!=`, or echoing a GS once, does **not** freeze the range.
The BlockSender dataset lock ends after fetching the replica reference/visible
length; `FsDatasetImpl.getBlockInputStream` does another short locked lookup
then opens its data stream outside that lock. The retained volume reference
keeps storage available, not immutable file contents. Streaming uses those
streams without holding a lifetime mutation lock. Data/checksum files can be
truncated with `RandomAccessFile.setLength`; existing FDs are not snapshots.
A stronger controlled-DN design must qualify stable data+checksum handles,
replica state/GS/length at the right points and all append/recovery/replacement
paths, with a real reader lease/immutable copy or a proven bounded guarded
range protocol. This would be a new server source boundary to review, not an
implicit extension of modern SASL/privacy proof.
[stream construction](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/BlockSender.java#L298-L436),
[open lookup](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/fsdataset/impl/FsDatasetImpl.java#L835-L877),
[truncate data/checksum](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/LocalReplica.java#L475-L524),
[stream loop](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/BlockSender.java#L796-L844).

## Real remaining choices and qualification gates

1. **Guarantee wording:** choose the above observable frozen-witness contract
   as the immediate implementation gate, or keep publication blocked until a
   stronger coherent-version claim is proved. Do not call the first the second.
2. **DN change:** first test whether the existing protocol plus complete final
   vector checks meets the stronger ordinary-file target across the mutation
   matrix. Add exact-GS metadata/refusal only if that target requires it; a new
   read-isolation protocol needs its own approval/adoption and cannot be hidden
   in the current two-file handshake patch.
3. **Range delivery:** quarantine funded range bytes until the post-range fence;
   no parsing/row success may consume an unvalidated range as settled evidence.
   A range accepted earlier remains provisional with respect to the final
   source fence. Final failure prevents successful publication, not the fact
   that provisional native work already occurred. No whole-file unbounded spool.
4. **Necessary proofs:** full vector and exact range validation, signed/overflow
   checks, no hidden path/vector replacement, replica-pool authority, attempt
   isolation and real task drain precede mutation tests. Then force barriers
   during append/new-block append, partial/boundary truncate+regrow, concat ABA,
   rename/replacement ABA, lease/pipeline recovery, reconciliation/error paths,
   stale/newer replicas, and final-fence failure. Prove only the exact
   trusted-correct server/client/configuration cohort; monotonicity alone and
   the existing crypto fixture cannot close these gates.

## Numerical proposals and selection

The original temporary research note also proposed numerical ceilings. This published excerpt omits that candidate table; the separate [budget recommendation](hdfs-source-budget-options-20261027.md) retains its own proposed values. [HDFS remote reading](../HDFS_REMOTE_READING.md) is the selected contract and may choose different ceilings. Neither research table establishes implemented enforcement.

## Confinement limit

The actual application remote Worker profile currently grants
`(allow network-outbound (remote ip))` and mDNS; it is not per-Job NN/DN
endpoint confinement, and does not OS-deny KDC traffic. The prototype's narrow
Seatbelt helper cannot be cited as the application's sandbox behavior.
[actual profile](https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-worker-runtime/src/sandbox.rs#L62-L70).
An HDFS logical owner must admit only its frozen endpoints and credential
Generation; controlled Worker MIT must exclude KDC acquisition/fallback in its
qualified path. That is separate from proving an OS network restriction.
Whether the prior no-KDC requirement demands an OS-denied capability needs an
explicit handoff interpretation if not already settled; this research adds no
helper process, Host socket broker or changed sandbox boundary.

## Final path/authority check

The exact NameNode RPC wiring matters: `getLocatedFileInfo` calls
`namesystem.getFileInfo(src, true, true, needBlockToken)`. The first `true`
selects `DirOp.READ` through FSDirStatAndListingOp; it does **not** mean the
NameNode follows the symlink. `FSDirectory.checkTraverse` maps READ to
`resolveLink=true`, and FSPermissionChecker checks all existing ancestors as
directories plus checks the final inode for symlink, throwing
`UnresolvedPathException` rather than traversing the target. This applies even
to permission-disabled/superuser traversal through checkSimpleTraverse.
[getLocatedFileInfo wiring](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/NameNodeRpcServer.java#L1228-L1245),
[READ selection](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java#L98-L116),
[operation mapping](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirectory.java#L1924-L1938),
[ancestor/final checks](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSPermissionChecker.java#L862-L924).

`getListingInt` also resolves its requested directory using READ, so an
intermediate or final symlink on that requested path throws. However, child
symlinks in a real directory are returned as symlink status entries; discovery
must retain their type and refuse traversal/Open rather than flattening them
into ordinary file candidates. Continuation must be a bounded validated local
child-name marker, not a caller-supplied reserved inode path.
[listing resolution](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java#L55-L82),
[child construction](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java#L250-L263).

The exact Rust client contains no UnresolvedPath target parser/retry resolver:
non-standby/observer RPC errors return directly, with only two unrelated
exception-type conversions. Its mount table can route explicitly configured
viewfs mounts, and its NameServiceProxy can route configured HA/observers;
those are separate from following a symlink. Fixed explicit `hdfs` authority
with port, no viewfs/defaultFS/ambient authority chain, and typed canonical
absolute component paths avoid those additional first-cohort routes.
[RPC error handling](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/proxy.rs#L468-L525),
[mount construction](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/client.rs#L485-L569).

Recommended first-cohort path admission: at most 4,096 UTF-8 bytes total and
255 bytes/component; absolute paths constructed from validated mount-root plus
relative components; no dot/dotdot, repeated slash, NUL/control characters,
reserved or `.snapshot` namespace components, arbitrary URI or returned
symlink-target interpretation. Compare membership by components, not a textual
prefix. These restrictions do not by themselves prove lifetime containment:
NameNode resolution is one operation, DN reads authorize captured block IDs,
and a block token is not path/Job-scoped. Keep the frozen inode/vector checks,
endpoint/Generation ownership and final fence; do not claim a Root read lease
or OS per-endpoint firewall from successful status bookends.

Harmless namespace ABA and content mutation must remain separate: moving the
same inode away and back can evade namespace bookends without changing its
bytes; adding/removing only whole appended tail blocks can similarly preserve
the originally admitted interval. This audit found no concrete normal-HDFS
mutation demonstrated to change that original interval, restore the exact
same complete file-ID/closed/block-ID/GS/length/offset witness and deliver wrong
bytes successfully. That is **not** a proof that no such transition/error path
exists. The exact source/mutation qualification gate is
[#788](https://github.com/prisena/prisena/issues/788); the strict checked reader
and the failure/recovery matrix must supply that evidence before stronger
claims. No new server data-plane extension is recommended as an automatic
consequence of this investigation.
