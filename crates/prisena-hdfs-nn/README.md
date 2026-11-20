# HDFS NameNode client

The H2 NameNode client consumes the shared `HdfsConnectionConfigV2` with
SIMPLE authentication and one NameNode. Each read-only RPC sends Hadoop IPC
version 9, the SIMPLE user context and one correlated request. The four
methods are `getListing`, `getFileInfo`, `getLocatedFileInfo` and
`getServerDefaults`. A NameNode that requires Kerberos returns a distinct
authentication-method failure. The optional `kerberos` feature compiles the
bounded GSSAPI offer parser for the future authentication implementation.

The RPC frame has an 8 MiB ceiling. Directory decoding bounds the entry
count and checks Hadoop's signed-byte name order. Readable file observations
require a nonzero File ID and retain bounded block and replica identities.
The decoder distinguishes `erasure-coded`,
`encryption-zone`, `symlink` and `under-construction`. An ordinary empty file
can have no blocks and no complete last block.

The caller provides one deadline and logical request, physical attempt,
source byte and wire byte limits. TCP operations record bytes sent and
received, including partial results before failure. A logical request uses up
to three attempts and a 15-second window within the original deadline.
DNS uses two process-wide
blocking threads and at most eight addresses per endpoint. Resolution stops
waiting after five seconds or the original deadline, whichever comes first.
The occupied slot stays with a lookup until the system resolver returns.
The operation freezes each resolution before its first connection attempt.
DataNode reads use file and server-defaults observations from the same
NameNode client and operation. Those observations retain the original
Connection configuration.

The protobuf reader and RPC headers derive from Prisena `71f2d41a1`.
Hadoop's version 9 IPC and stock `ClientProtocol` definitions were checked at
the Hadoop 3.5.0 source revision `dbcc7cd79710`. H3 attaches the client to the
Host Storage Access Layer and H7 owns stock-cluster application acceptance.
[Hadoop RPC headers](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/proto/RpcHeader.proto) · [Hadoop ClientProtocol](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/proto/ClientNamenodeProtocol.proto)

```sh
cargo test --locked -p prisena-hdfs-nn --no-default-features
cargo test --locked -p prisena-hdfs-nn --features kerberos
cargo clippy --locked -p prisena-hdfs-nn --all-targets --all-features -- -D warnings
```
