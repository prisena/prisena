# HDFS DataNode client

Bounded file reads use block observations and server defaults from the same
NameNode client and operation. A SIMPLE cluster with unprotected data transfer
uses the plain record adapter and stock `OP_READ_BLOCK`. The packet parser
checks lengths, sequence, aligned block offsets, terminal status and the
CRC32 or CRC32C of every checksum chunk
before returning bytes. It sends Hadoop's checksum acknowledgement after a
complete segment.

Each segment uses the configured IP or hostname from the NameNode. It
applies an explicit mapping to the advertised endpoint before checking the
optional allowlist and resolving the effective address. A failed connection
can advance to the next IP for that endpoint. A failure after connecting, or
a stock replica-unavailable response, can advance to a distinct replica.
Both use the original allowance. A protocol, checksum or protection refusal
ends the read. The caller receives the full verified range on success.

The original operation counts one logical request per block segment, every
TCP attempt and every byte sent or received. Source accounting includes
checksum-aligned bytes beyond the requested slice as they are consumed.
Protected records are checked before their content is consumed. Wire usage
also includes partial frames, SASL traffic, framing, checksums and acknowledgements.

The request, packet and checksum code derive from Prisena `71f2d41a1`.
Scripted local peers exercise cross-block reads, replica switching and
refusals. H7 owns the separate stock SIMPLE application acceptance.
[Hadoop DataTransferProtocol](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/datatransfer.proto)

## Stock block-token transfer

The opt-in `kerberos` leaf feature provides `read_token_range`. It completes
stock Hadoop DIGEST-MD5 server proof using the original NameNode's block token
before the block request. It chooses the strongest offered tier and checks
the Connection's minimum. A replica retry must meet the protection selected
from the earlier offer, even if that socket closed before server proof.
Authentication leaves block frames clear.
Integrity applies HMAC-MD5. Privacy uses two-key 3DES-CBC and HMAC-MD5.
The client verifies message type, sequence, padding and MAC before consuming
protected record contents. Its receive records are bounded at 64 KiB.
[Hadoop SASL client](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferClient.java) ·
[RFC 2831](https://www.rfc-editor.org/rfc/rfc2831.html) ·
[Security scope](../../SECURITY.md#hdfs-simple-and-host-network-authority)

Before issuing a protected block request, the operation reserves the
segment's largest legal checksum-aligned span. A record may read ahead into
that span before the packet header reveals the actual stride. The wire
counter charges the entire record. The source counter charges admitted
file bytes as the packet decoder consumes them. The original allowance
reclaims unused capacity when the segment ends or the attempt fails.

The managed fixture checks each of the three token modes with the pinned
Hadoop 3.5.0 DataNode. A successful 1,031-byte cross-block read matches the
local oracle and consumes 1,536 checksum-aligned data bytes. It also checks
the full fixture range across multiple protected records, the source budget,
a wrong token and the observed minimum-protection refusal.
The app's use of this leaf and its native gate are tracked by #1093.
[Reproduce the stock transfer tests](../../spikes/hdfs-app-acceptance/README.md#stock-secure-datanode-fixture)

```sh
cargo test --locked -p prisena-hdfs-dn --no-default-features
cargo test --locked -p prisena-hdfs-dn --features kerberos
cargo clippy --locked -p prisena-hdfs-dn --all-targets --all-features -- -D warnings
```
