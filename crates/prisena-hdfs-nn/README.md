# HDFS NameNode client

The H2 NameNode client consumes the shared `HdfsConnectionConfigV2` with
SIMPLE authentication and one NameNode. Each read-only RPC sends Hadoop IPC
version 9, the SIMPLE user context and one correlated request. The four
methods are `getListing`, `getFileInfo`, `getLocatedFileInfo` and
`getServerDefaults`. A NameNode that requires Kerberos returns a distinct
authentication-method failure. The optional `kerberos` feature compiles the
bounded GSSAPI offer parser and SASL security layer.

The SASL layer checks the signed offer and chooses the strongest offered
protection in order of privacy, integrity and authentication. It applies the
configured minimum before returning the signed selection. The NameNode must
send a valid SASL success message before application records are admitted.
Authentication has no application security layer. Integrity and privacy
derive their record overhead from the effective GSS message key. Sends are
capped at 16 KiB plaintext and the peer's advertised limit. Receives advertise
and enforce the exact token size for 1 MiB plaintext. The layer verifies each
incoming sequence and retires on an invalid record. The stock NameNode RPC
transport follows in [#1149](https://github.com/prisena/prisena/issues/1149).
[RFC 4752](https://www.rfc-editor.org/rfc/rfc4752.html#section-3) ·
[ADR-0250](../../docs/decisions/0250-bound-namenode-application-receive-records.md)

Stock OpenJDK includes a receive size in authentication-only offers. The
client accepts the signed offer and selects authentication with a zero receive
size. [OpenJDK GSSAPI server](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/GssKrb5Server.java#L207-L235)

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
