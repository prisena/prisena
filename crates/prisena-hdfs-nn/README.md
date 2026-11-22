# HDFS NameNode client

The client consumes the ordered NameNodes of one nameservice from the shared
`HdfsConnectionConfigV2`. It uses Hadoop IPC version 9 and keeps one correlated
RPC in flight per connection. The read methods are `getListing`, `getFileInfo`,
`getLocatedFileInfo` and `getServerDefaults`, plus `getDataEncryptionKey` for
the Kerberos transfer-key path. SIMPLE sends the configured user context.
With the `kerberos` feature the Host supplies an opaque ticket for the exact
service of each configured NameNode, in the same order, under the admitted
Credential Generation. `for_kerberos_session` is the single-NameNode entry
point. A mismatched authentication method has a fixed refusal.

Start with the operation's loan, the session's clean idle socket, or the first
configured endpoint, in that order. An exact correlated Hadoop
`org.apache.hadoop.ipc.StandbyException` application error or a transport
failure before accepting the reply can move to the next configured NameNode.
The alternatives share the same request deadline, attempt allowance and
frozen endpoints. A failed socket is discarded. The operation retains the
strongest verified SASL offer as its minimum for later attempts. A clean
operation returns only its exact successful socket to its session. The
first expiry across the original tickets bounds any candidate and the entire
file read. [ADR-0297](../../docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md)

The SASL layer checks the signed offer and chooses the strongest offered
protection in order of privacy, integrity and authentication. It applies the
configured minimum before returning the signed selection. The NameNode must
send a valid SASL success message before application records are admitted.
Authentication has no application security layer. Integrity and privacy
derive their record overhead from the effective GSS message key. Sends are
capped at 16 KiB plaintext and the peer's advertised limit. Receives advertise
and enforce the exact token size for 1 MiB plaintext. The layer verifies each
incoming sequence and retires on an invalid record. The RPC client reassembles
one correlated application reply within the 8 MiB logical ceiling. Cancellation,
an expired ticket or a failed exchange retires the socket. A protected RPC
derives file metadata and errors from the authenticated inner reply. A complete
RPC records its authentication, explicit service principal, service-ticket
enctype and negotiated protection on the caller's operation. A refusal below
the configured minimum carries the authenticated service, ticket type and
signed offer separately. Stock
NameNode verification is recorded in [#1149](https://github.com/prisena/prisena/issues/1149).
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

Use the [stock HA fixture](../../spikes/hdfs-app-acceptance/README.md#stock-ha-and-replica-fixture)
with `nn2` Active to exercise the actual Standby reply and reuse of the
successful peer. Set `PRISENA_TEST_HA_NAME_NODES` to the ordered loopback
endpoints, for example `127.0.0.1:18020,127.0.0.1:18021`.

```sh
cargo test --locked -p prisena-hdfs-nn stock_ha_fixture_uses_the_active_peer -- --ignored
```

`stock_name_node_serves_negotiated_sasl_rpcs` uses an isolated stock Hadoop
3.5.0 NameNode and KDC with loopback publications. Configure `PRISENA.TEST`,
`hdfs/namenode.prisena.test@PRISENA.TEST`, and `client@PRISENA.TEST`. Set
Kerberos authentication, enable block access tokens, choose a protection
level and start with an empty filesystem. Set `PRISENA_TEST_NAMENODE_ADDRESS`
and `PRISENA_TEST_KDC_ADDRESS` to the loopback addresses,
`PRISENA_TEST_KDC_KEYTABS` to a private fixture directory containing
`client.keytab`, and `PRISENA_TEST_NAMENODE_PROTECTION` to the configured
level. The test exercises three read-only RPCs on the same connection, missing
file and minimum-protection refusals, handshake cancellation and ticket expiry.
The owned fixture controller can also pause the NameNode during a post-SASL
RPC and verify cancellation. In that run, `PRISENA_TEST_NAMENODE_CONTROL`
names the private fixture directory and the controller acknowledges
`pause-request` with `paused`, then resumes on `resume-request`.

```sh
cargo test --locked -p prisena-hdfs-auth stock_name_node_serves_negotiated_sasl_rpcs -- --ignored
```

`stock_namenode_failover_authenticates_the_configured_service_and_honors_the_minimum`
uses the owned `kerberos` fixture with integrity or privacy and an additional
`hdfs/unavailable.prisena.test@PRISENA.TEST` service in its disposable KDC.
Create the second service inside that owned fixture before running the test.

```sh
docker exec --env KRB5_CONFIG=/state/conf/krb5.conf \
  --env KRB5_KDC_PROFILE=/state/conf/kdc.conf prisena-hdfs-kerberos-acceptance \
  kadmin.local -q 'addprinc -randkey hdfs/unavailable.prisena.test@PRISENA.TEST'
```

Use the same loopback and keytab environment. The test allocates a closed
first endpoint, acquires each exact service ticket, and verifies the stock
peer's actual service and protection. It also exercises a misbound ticket
and, on integrity, a privacy requirement.

```sh
cargo test --locked -p prisena-hdfs-auth stock_namenode_failover_authenticates -- --ignored
```
