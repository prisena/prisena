# Native HDFS remote reading

## Stock SIMPLE backend

The opt-in HDFS Storage Access backend implements list, stat and bounded
range reads for a V2 SIMPLE Connection with one NameNode. The Host speaks
stock Hadoop RPC and uses unprotected `OP_READ_BLOCK`. It keeps the original
operation's NameNode connection until the call sequence finishes. A clean
finish can return it to the Storage Session's idle slot. Cancellation, an
unclean finish or session expiry closes the corresponding connection.
[Storage Access Layer](ARCHITECTURE.md#storage-access-layer)

The Host uses the block locations supplied by the NameNode. For each segment
it selects the advertised IP address or hostname, applies any explicit
endpoint mapping, checks the optional allowlist and resolves the effective
endpoint. The DataNode client validates packet framing and CRC32 or CRC32C
before delivering bytes. Attempts on another address or replica share the
original operation envelope, including partial reads. The current profile
has scripted replica retry coverage and a stock single-DataNode fixture.
[DataNode client](../crates/prisena-hdfs-dn/README.md)

## Open an observed HDFS file

In the remote development selection, connect a saved HDFS Mount in Explorer.
**Open** recognizes a regular file by the selected plugin's extension hints.
**Open As → Parquet file** explicitly selects Parquet for a regular file
with any name. The Host validates the invoking Window, current Root, entry,
Connection Revision and selected plugin. Parquet checks the file's content
during Open. Browsing supplies discovery authority and Open grants read
authority for the selected file.
[HDFS Connections](HDFS_CONNECTIONS.md#check-and-browse-hdfs)

An ordinary Explorer Open binds the current file at the authorized literal
name. An intent for the same observed object also checks the listed File ID,
length and modification time. The encoded `hdfs://` display URI must fit the
Document text bound. A successful Open publishes its source display facts and
the authentication and per-link protection actually observed by the Host.
An unused link is shown as unobserved.

## Range Channel and file revisions

Open, Preview, Page detail, Page bytes and read-only SQL each use a per-Job
Range Channel bound to the file. The Format Worker gets safe display facts,
the file extent and a descriptor for the channel. It asks for bounded offset
and length pairs of at most 8 MiB per request. HDFS credentials, block tokens,
block locations and remote sockets stay in the Host. The Worker runs with its
local confinement profile.
[Plugin Range Channel](PLUGINS.md#remote-range-sources)

The Host obtains a fresh closed-file witness at Job start. Its File ID, length
and modification time are paired with ordered block identities, generation
stamps, offsets and lengths. The operation reads from that admitted
observation. Before publishing success, the Host drains the channel and
observes the file again. Later live Jobs compare their start and final
witnesses with the Session's original. A change that appears and disappears
between observations can go undetected. A confirmed change or disappearance
fences later live reads from the old Session and preserves retained evidence.
An under-construction refusal permits a later check against the original
witness. **Open Latest** obtains a new observation and opens a fresh Session
under the original authority.

The original envelope bounds RPCs, block segments, physical attempts, source
bytes, wire bytes and time across every request and retry. The shared process
pools bound range slots and memory, including fixed DataNode packet headroom.
Cancellation and deadline retire the affected range work and close its remote
connections.
[Operation and process limits](ARCHITECTURE.md#storage-access-layer) ·
[ADR-0299](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)

## Reading scope

| Status | Scope |
| --- | --- |
| Implemented in the development selection | A single ordinary closed replicated HDFS Parquet file on SIMPLE with unprotected transfer. Open and Open As, explicit Preview and Page reads, and read-only SQL. |
| Decided for later stages | Kerberos and RPC protection, stock DataNode SASL and encryption, and HA and multi-node qualification. Remote table access will have its own design. |
| Outside the supported scope | Erasure-coded files, encryption-zone files, symlinks, and files under construction. Remote writes, WebHDFS, whole-file download as a substitute for HDFS range reads and other remote formats are unavailable. |

The automated stock Hadoop 3.5.0 fixture compares the remote and local Parquet
workflows, exercises source changes and observes request cancellation and
deadline. The first paired macOS acceptance belongs to the native run-sheet.
[Stock fixture](../spikes/hdfs-app-acceptance/README.md) ·
[Native run-sheet](LOCAL_ACCEPTANCE.md#stock-simple-hdfs-native-acceptance)

## Historical reference

The paused implementation's source and discovery contracts are archived at
their original source. The restart uses the operation and process limits in
ADR-0299 and the Host authority in ADR-0298.
[Paused remote-reading guide](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md) ·
[ADR-0298](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)

### First policy ceilings

[Archived policy ceilings](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md#first-policy-ceilings)

### Discovery and cursor ownership

[Archived discovery contract](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md#discovery-and-cursor-ownership)

### Paths and endpoint authority

[Archived source authority](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md#paths-and-endpoint-authority)
