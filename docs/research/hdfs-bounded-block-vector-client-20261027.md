# Bounded HDFS block-vector client: exact source findings

Date: 2026-10-27. Research prerequisite for [Research bounded HDFS block-vector readers and current source integration](https://github.com/prisena/prisena/issues/787).
Repository baseline: `4ba666f055c4be41321dc9b07d97349639033490`.
**Source inspection only:** no service, credential operation, mutation experiment,
new test, application change, dependency adoption or consistency decision.

## Cohort and conclusion

The published `hdfs-native 0.14.6` archive SHA256 is
`8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`;
its VCS metadata names `52be0dc397e50396c681e7836a9f14d0bfd22e38`.
The checked local vendor matches the complete 85-file upstream inventory plus
all eight finite-proof file identities in the baseline's
[patch manifest][F1]; patch SHA256 is
`47c8d9e33232671b55290f74d7622af49fe8008aa39144453e2a5bce6c9c84a8`.
This is the **client** patch, distinct from the separate seven-file MIT patch.
Hadoop is exact 3.5.0, commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`.
Upstream links below describe published behavior; finite-patch differences are
identified separately. None is an adopted application client.

The useful existing seam is stronger than a path reopened for every range:
`FileReader` owns the initial `LocatedBlocks` and subsequent replicated reads
use those copied blocks. It does **not** automatically refresh the block map
by path. However, the public surface cannot admit or expose a bounded complete
file-ID/closed-state/block-vector observation, and neither response allocation,
retry ownership nor background activity has a Job-funded contract. A wrapper
around public `read_range()` cannot repair these internal gaps. This is not an
HDFS `If-Match` primitive or a demonstrated immutable-file guarantee.

The [source-admission note](hdfs-snapshot-source-admission-20261027.md) already
owns snapshot flags, historical closure and mutation semantics; this note
traces the reader mechanism rather than selecting ordinary-only or
snapshot-only support. Authentication and GSS production gaps remain in the
[service-ticket note](hdfs-service-ticket-production-seams-20261027.md).

## Actual open, refill and retry paths

| Path | Source-observed behavior | Required checked handoff |
| --- | --- | --- |
| `Client::get_file_info` | Converts raw status to public `FileStatus`; drops file ID, locations, symlink target/type distinction, flags and encryption/EC declarations. UTF-8 conversion uses `unwrap`. [Status projection][C1] | Preserve bounded raw identity/type/presence before projection; reject malformed names contextually. Public status cannot reconstruct discarded evidence. |
| `Client::read(path)` | Calls `getBlockLocations(path,0,i64::MAX)` once; resolves EC and optional KMS/file encryption, then passes locations into a private constructor. It does not acquire a file ID or reject under-construction inputs. [Open][C2] | Admit observation before constructing a reader; explicitly refuse unsupported EC/encryption rather than enter their allocation/network paths. |
| `FileReader::read_range_stream` | Scans its stored vector, clones every overlapping located block into an eagerly collected stream vector, then flattens streams sequentially. No later NameNode block-map fetch occurs here or in the replicated reader. [Reader][C3] | Construct from the exact admitted owned vector; select overlapping entries lazily or reserve the bounded clone/work cost first. Sequential flattening does not mean all blocks transfer concurrently. |
| Replicated refill | Walks only the captured `block.locs`; sends captured `ExtendedBlock`, token and current remaining offset/length. Cached-socket attempts precede a fresh connection. Fresh connection may fetch cached server defaults/data-encryption keys; these are **not** replacement block maps. [Requests][C4] [Metadata cache][C5] | Every socket attempt, auxiliary RPC and resumed suffix must retain the same Job/source/vector authority and consume funding. No hidden namespace lookup or new block identity. |
| Replica retry | Connect/response failures walk the captured replicas. After a listener's I/O error, code can decrement `next_replica` and reconnect the same replica at the remaining offset. There is no total attempt/work/deadline budget in this loop. [Retry][C6] | Bound total attempts and repeated bytes across partial progress; authentication, integrity, revocation and source-change failures must remain terminal. |
| NameNode retry | `ProxyConnection` retries one ambiguous read I/O failure; `NameServiceProxy` can repeat across configured endpoints with failover counters/sleeps, including one-endpoint configurations. Authentication errors are terminal, but opaque listener I/O is otherwise retriable. [RPC retry][C7] [Failover][C15] | Charge every physical attempt; bind permitted endpoints and one immutable authority. Failover count is not a Job deadline or evidence that each retry returned the same metadata. |

A concrete retry/drain hazard deserves its own gate: after a receiver error,
`next_packet` sets `listener=None`, dropping the old `JoinHandle`; it does not
stop/join that task. The listener loop sends `Err` through the shared channel
and continues reading instead of terminating on that error. A replacement
listener uses the same channel without an attempt tag. Source therefore permits
old/new attempt activity and queued results to overlap; this audit did not run
or demonstrate mixed data. Fix/qualify attempt isolation and stop/join before
accepting retry output. [Retry and producer loop][C6]

## RPC evidence that must survive admission

Hadoop's `getLocatedFileInfo(src,needBlockToken)` returns one
`HdfsFileStatus` containing file ID, length, type and optional locations; the
server builds those from the resolved inode under its filesystem read lock.
Located blocks include construction/last-complete flags, file-relative offset,
block-pool ID/block ID/generation stamp/optional byte length, corruption flag,
locations and block tokens. The server's location builder uses a maximum of
`Integer.MAX_VALUE`, not a client-negotiated collection bound. [RPC schema][H1]
[Block schema][H2] [Located/status schemas][H7] [Status construction][H3]
[Filesystem lock][H8] [Block builder][H4]

For an ordinary **live** path, located `underConstruction` is taken from that
inode; this allows an ID+live-state+vector observation in one response if a
new checked client exposes it. Empty files need their explicit zero-length,
empty-vector case: Hadoop returns last-complete false for that case.
Snapshot flags have the different semantics documented in the earlier note.
`isFileClosed(src)` returns only a boolean; neither that request nor
`getBlockLocations` has an expected-file-ID parameter. Calling it next to a
separate status lookup does not make the pair identity-conditioned. [Status
construction][H3] [Block builder][H4] [Closure schema][H1]

Exact 0.14.6 already generates `GetLocatedFileInfo` and `IsFileClosed` protobuf
types, but `proto`/`hdfs` and `NamenodeProtocol::call` are private, and the
protocol wrapper exposes neither operation. `get_file_info` and
`get_block_locations` alone are exposed internally. Merely making prost
messages public would expose unbounded materializers, not a checked API.
[Visibility][C8] [Protocol][C5] [Generated types][C9]

A copied witness should require present, nonzero file ID; admitted file type
and live/snapshot interpretation; visible length; a canonical complete ordered
vector with checked offset/length arithmetic, no gaps/overlaps/duplicates and
coverage of the admitted visible interval. Preserve optional-field presence
rather than treating absent `numBytes` as a trustworthy zero. Validate the
separate `lastBlock` consistently rather than appending a duplicate. Bound
block, replica, string/token and aggregate wire/decoded bytes. Keep mutable
locations/access tokens distinct from the content witness, with their own
Job authority and lifetime; never publish tokens as retained evidence. These
are proposed admission obligations, not implemented validation.

On wire, `READ_BLOCK` carries an `ExtendedBlock`, token and range; it carries
no file ID or expected whole-file vector. Responses carry checksum information
and packet offsets/sequence/data length, not an attested echo of the actual
replica generation stamp. Hadoop `BlockSender` **accepts a newer replica
stamp and bumps the supplied block object**. Therefore sending the captured
stamp is necessary binding evidence but not an exact-stamp server precondition.
Client checks/final vector fences cannot simply be labelled conditional reads.
The existing mutation proof remains required. [Data transfer request][H5] [Packet/response schemas][H9]
[Generation handling][H6]

## Bounds, authority and lifetime gaps below public APIs

- **NameNode materialization:** `RpcListener::read_response` reads an untrusted
  u32 logical length and immediately allocates that many bytes; subsequent
  prost decoding allocates repeated block/status/string/token fields. Requests
  are encoded into fresh vectors; pending calls use an unbounded map and a
  1,000-message queue, not a byte quota. Validate/pay for logical frame and
  nested collection/work bounds before allocation, including unknown fields,
  duplicate fields and failed responses. [RPC transport][C10]
- **DataNode materialization:** packet payload/header lengths drive zeroed
  allocation and unchecked subtraction; signed `data_len` is cast to `usize`.
  Later slicing/checksum consumption assumes coherent header/checksum/data
  lengths. A reader creates a 100-message packet channel per selected block,
  not a byte bound. Validate nonnegative lengths, checked arithmetic, checksum
  count/stride, packet sequence and exact requested coverage before allocation
  or delivery. Count actual checksum-aligned read-ahead and discarded/retried
  bytes separately from bytes returned to the format reader. [Packet parser][C11]
  [Producer][C6]
- **Public range shape:** `offset+len` can overflow, out-of-bounds requests
  panic, `read_range` reserves the whole requested length, and
  `read_range_buf` returns success without checking that all requested bytes
  were filled. A gapped input vector could therefore yield a short stream
  without that method reporting exact-read failure. This is a source-level
  failure path, not an executed hostile-server result. [Reader][C3]
- **Pool scope:** the global `DATANODE_CACHE` is keyed by host/IP+transfer port,
  with three-second expiry and no Connection Revision, credential Generation,
  Job, security-policy or source identity in its key. Reuse bypasses a new SASL
  handshake, although each read still sends its own operation/block token.
  Entry counts/queued sockets have no explicit capacity, and expiry is checked
  only on `get`. A per-authority/per-Job pool or disabling reuse still needs
  bounded ownership and drain. [Pool][C12] [Pool key/expiry][C16] [Requests][C4]
- **Drop is not drain:** the RPC sender is spawned without retaining its
  handle; the listener handle has no explicit reader-side stop/join contract.
  Dropped range streams rely on channel failure after another read completes;
  a stalled read can remain live. `NamenodeProtocol::Drop` aborts the writer
  lease renewer only. Register tasks/sockets/queued buffers under the Job,
  stop admission, close/abort, join all actual work, then settle accounting and
  run final source validation before success/publication. [RPC tasks][C10]
  [Producer][C6] [Protocol drop][C13]
- **Logging:** raw request/response `Debug` calls include token-bearing
  protobufs when debug logging is enabled. A checked boundary needs bounded,
  sanitized errors and telemetry, not full block/token response dumps.
  [Protocol][C5] [Requests][C4]

The finite eight-file patch disables global DN cache get/release while its
single process-global proof is installed; it adds selected 1 MiB SASL frame
limits, a DN handshake bound and explicit credential liveness checks. It does
**not** cap the reassembled NameNode logical length or inner DN packet length,
preflight complete vectors, add per-Job collection funding or join the reader's
background tasks. A logical response may span multiple bounded protected
records. Its once-installed credential owner/terminal flag is not a general
multi-Job authority API. [Cache bypass][F2] [Finite frame/liveness changes][F3]
[Single proof owner][F4]

## Minimal checked API and staged gates — proposed only

Keep the application-facing reader source-neutral: length, exact checked
`read_at_into`, source validation, and source-activity/drain hooks. HDFS-only
IDs, vectors, paths, endpoints and secret tokens belong in an opaque native
source owner; do not add Hadoop protobufs to format or WebView contracts.
Internally the checked client needs these **separate** operations:

1. **Bounded observation:** explicit read-only endpoint/path authority plus
   pre-funded RPC/decode limits produces an owning `FileObservation` from
   checked located status. Discovery has a separate bounded one-page API,
   maximum bytes/entries and monotonic continuation checks; stopping the public
   iterator after N entries cannot bound its already-decoded server batch.
   [Listing][C14]
2. **Captured-vector reader:** accept the admitted owned observation, exact
   per-Job access owner and funded range limits. It must not call `read(path)`
   again. Every packet/replica retry uses the captured tuple and validated
   range, with explicitly owned task/attempt state. If new locations/tokens
   are ever acquired, compare fresh identity against the original witness
   first; a changed map fails the operation instead of replacing the witness.
3. **Explicit validation:** fetch a fresh bounded observation and compare it
   against the original according to the eventual source contract. Per-action
   checks, actual reads and post-drain/final publication fence share the same
   Job/Connection Revision/credential Generation. A successful observation does
   not mint authority and does not silently update a Session Revision.
4. **Activity owner:** resource reservation precedes allocation/dispatch;
   retries/read-ahead/auxiliary RPCs retain the original payment. Revocation,
   expiry, integrity failure or cancellation closes admission and joins real
   activity before returning a settled result. Keeping a value `Arc` alive or
   timing out the caller is insufficient.

First qualify bounded raw frames/collections and the owned observation API;
then exact-range packet validation, attempt isolation and pool/task drain;
then the ordinary/snapshot mutation and final-publication proof from the
source-admission note. Only afterward assess application integration, exact
source/dependency adoption, authentication-route acceptance and native macOS
qualification. The existing finite cryptography fixture establishes none of
these source guarantees. No numerical production limit, credential route,
server extension or file-consistency policy is selected by this note.

## Primary source references

[F1]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/spikes/hdfs-service-ticket-gss-proof/client/patch-manifest.json
[F2]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/spikes/hdfs-service-ticket-gss-proof/client/hdfs-native-proof.patch#L45-L66
[C1]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/client.rs#L1442-L1482
[C2]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/client.rs#L738-L769
[C3]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/file.rs#L35-L190
[C4]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/block_reader.rs#L62-L127
[C5]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/protocol.rs#L52-L163
[C6]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/block_reader.rs#L174-L342
[C7]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/proxy.rs#L102-L155
[C8]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/lib.rs#L46-L66
[C9]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/proto/hadoop.hdfs.rs#L2685-L2716
[C10]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L136-L439
[C11]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L648-L684
[C12]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L752-L801
[C13]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/protocol.rs#L493-L498
[C14]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/client.rs#L1339-L1377
[H1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/ClientNamenodeProtocol.proto#L547-L562
[H2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/hdfs.proto#L262-L277
[H3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java#L424-L497
[H4]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/blockmanagement/BlockManager.java#L1580-L1629
[H5]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/datatransfer.proto#L55-L83
[H6]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/BlockSender.java#L274-L283

[C15]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/proxy.rs#L408-L515
[C16]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L32-L49
[H7]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/hdfs.proto#L372-L485
[H8]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java#L3495-L3523
[H9]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/datatransfer.proto#L236-L308
[F3]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/spikes/hdfs-service-ticket-gss-proof/client/hdfs-native-proof.patch#L568-L805
[F4]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/spikes/hdfs-service-ticket-gss-proof/client/hdfs-native-proof.patch#L810-L1099
