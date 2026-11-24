# Native HDFS remote reading

## Stock SIMPLE backend

The opt-in HDFS Storage Access backend implements list, stat and bounded
range reads for a V2 SIMPLE Connection. The Host speaks stock Hadoop RPC and
uses unprotected `OP_READ_BLOCK`. Each operation keeps the responding NameNode
connection and can switch on Standby or transport failure within its original
allowance. A clean finish can return it to the Storage Session's idle slot. Cancellation, an
unclean finish or session expiry closes the corresponding connection.
[Storage Access Layer](ARCHITECTURE.md#storage-access-layer)

The Host uses the block locations supplied by the NameNode. For each segment
it selects the advertised IP address or hostname, applies any explicit
endpoint mapping, checks the optional allowlist and resolves the effective
endpoint. For an unmapped hostname, the client gives first preference to the
advertised IP when it is one of the frozen DNS answers. The
DataNode client validates packet framing and CRC32 or CRC32C
before delivering bytes. Attempts on another address or replica share the
original operation envelope, including partial reads. The stock HA fixture
checks the original retained replica plan after a selected DataNode stops.
[DataNode client](../crates/prisena-hdfs-dn/README.md)

## Protected Host range reads

The `hdfs-kerberos` Storage Access feature can bind a stock Kerberos file for
the Host Range Channel. The admitted operation keeps the original ticket
expiry, closed-file witness and NameNode-issued read plan. A scoped transfer
key is prepared only when the server defaults select key mode. The original
expiry bounds DataNode socket waits, descriptor delivery and acknowledgement,
Worker computation between range calls and the final NameNode observation.
A Vault Lock stops new operations. A previously admitted operation can finish
with its existing read plan, within its original credential and operation
deadlines.

The Host records the NameNode that issued the file witness and the DataNode
protection for successful range calls. If a minimum refuses the selected DataNode transfer,
the operation reports the observed protection and withholds the range.
The operation exposes the DataNode protection common to the completed calls.
The managed fixture covers the six ordinary token, AES/CTR and transfer-key
modes through the Host and a confined Parquet Worker. The native Explorer
uses the same protected Host read path.
[#1193](https://github.com/prisena/prisena/issues/1193) ·
[Native acceptance](LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-native-file-acceptance)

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

Explorer keeps erasure-coded files and encryption-zone files visible with
their respective labels, length and modification time. The containing
directories remain navigable. An attempted Open receives the specific
refusal from the Host, including when an ordinary file changed to one of
these layouts after it was listed.

## Range Channel and file revisions

Open, Preview, Page detail, Page bytes and read-only SQL each use a per-Job
Range Channel bound to the file. The Format Worker gets safe display facts,
the file extent and a descriptor for the channel. It asks for bounded offset
and length pairs of at most 8 MiB per request. HDFS credentials, block tokens,
block locations and remote sockets stay in the Host. The Worker runs with its
local confinement profile.
[Plugin Range Channel](PLUGINS.md#remote-range-sources)

Open reads Page headers, not Page bodies: at most 16 KiB at each Page
header, with runs of Pages of at most 64 KiB read whole, eight Column Chunks
at a time. A Column Chunk of at most 1 MiB still takes one request. A 513 MiB
file with 1 MiB Pages opens after reading about 8 MiB in 519 requests. Each
Page larger than 64 KiB costs one request, so the Open envelope's 8,192
requests bound the largest files.
[Parquet range backing](PLUGIN_NATIVE_LIFECYCLE.md#remote-range-sources)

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

If a fresh observation identifies an erasure-coded or encryption-zone file
at a previously opened name, the Host fences subsequent live reads in the
original Session with the specific refusal. Its retained projections
remain available.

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
| Implemented in the development selection | A single ordinary closed replicated HDFS Parquet file on SIMPLE or stock Kerberos with its selected DataNode protection, including SASL and AES/CTR. Open and Open As, explicit Preview and Page reads, and read-only SQL. |
| Decided for later stages | Remote table access has a [design proposal](research/remote-table-formats-design-20261125.md) that awaits the owner's decisions; nothing is implemented. |
| Outside the supported scope | Erasure-coded files, encryption-zone files, symlinks, and files under construction. Remote writes, WebHDFS, whole-file download as a substitute for HDFS range reads and other remote formats are unavailable. |

The paired native HA run refreshed the same Explorer Root and opened a fresh
File Tab after the Active NameNode switched and one DataNode stopped. Open
counts, sampled Preview trip IDs and the SQL aggregate matched the local
oracle. The automated stock Hadoop fixture also
exercises retained replica plans, source changes, cancellation and deadline.
[Native HA Gate 3](LOCAL_ACCEPTANCE.md#stock-ha-hdfs-native-gate-3) ·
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
