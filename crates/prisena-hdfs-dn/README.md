# HDFS DataNode client

H2 reads bounded file ranges using the NameNode's block observations and
server defaults. A SIMPLE cluster with unprotected data transfer uses the
plain record adapter and stock `OP_READ_BLOCK`. Protected transfer requires
a later adapter. The packet parser checks lengths, sequence, aligned block
offsets, terminal status and the CRC32 or CRC32C of every checksum chunk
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
TCP attempt and every byte sent or received. Decoded packet data includes
checksum-aligned bytes beyond the requested slice and payload received in a
partial body before failure. Wire usage also includes framing, checksums and
acknowledgements.

The request, packet and checksum code derive from Prisena `71f2d41a1`.
Scripted local peers exercise cross-block reads, replica switching and
refusals. H7 owns the separate stock-cluster acceptance.
[Hadoop DataTransferProtocol](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/datatransfer.proto)

```sh
cargo test --locked -p prisena-hdfs-dn --no-default-features
cargo test --locked -p prisena-hdfs-dn --features kerberos
cargo clippy --locked -p prisena-hdfs-dn --all-targets --all-features -- -D warnings
```
