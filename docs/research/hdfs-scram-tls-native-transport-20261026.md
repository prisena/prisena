# Native HDFS SCRAM plus TLS: transport and identity source audit

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Date: 2026-10-26. Follow-up to [modern protection viability](hdfs-modern-protection-viability-source-20261026.md) and [Verify modern authenticated protection for native HDFS](https://github.com/prisena/prisena/issues/771). This is source-only investigation. It changes no policy, issue, source dependency, server configuration or application implementation. No service, TLS handshake or credential operation was run.

## Answer

**SCRAM-SHA-256 (`auth`) plus TLS 1.3 is not a direct, existing native NN/DN transport option in the traced stock Hadoop 3.5.0 services.** The standard native listeners accept ordinary TCP and run the Hadoop IPC/DataTransfer protocols; their HTTPS information servers are separate. SASL mechanism configuration and `CustomizedCallbackHandler` do not add TLS transport. A client socket factory alone does not give the unmodified server a TLS listener.

Moreover, SASL SCRAM has no data security layer. Combining its `auth` result with a real authenticated TLS transport would require explicitly changing the accepted requirement for **actual SASL `auth-conf` on both native legs**. It must not be labelled an original-constraint pass. A TLS layer that merely surrounds legacy DIGEST/3DES also continues to execute the rejected legacy mechanism.

This is a negative finding about the exact existing service paths below, not a universal impossibility result for patched Hadoop, externally terminated native streams or new providers. Such extensions need their own named scope and proof.

## Exact sources and execution limits

Apache Hadoop 3.5.0 source commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0` (`rel/release-3.5.0`) was read through the official repository. Local source copies are under `/tmp/prisena-hdfs-modern-source`. The fixture/version/provider identities in the preceding note remain distinct from executed results; this follow-up did not execute the fixture. The known SCRAM provider examined previously is Elytron 2.6.0.Final (`05eab9e75121e3688e4764fc944944c395e3047a`), not a stock fixture dependency or qualified Hadoop integration.

The main checkout contains existing owner documentation changes. Only this new note was written by this follow-up. Accepted ADR-0220/0221, root manifests/lockfile and application code remain untouched.

## Native socket trace

| Path | Actual source trace | TLS implication |
| --- | --- | --- |
| NameNode client RPC | `NameNodeRpcServer` builds the `ClientNamenodeProtocolPB` server through `RPC.Builder`, using its native RPC port and delegation-token SecretManager. [NN entry][N1] | This is not the NameNode HTTPS service. |
| Hadoop IPC accept/read | `Server.Listener` opens a `ServerSocketChannel`, accepts `SocketChannel`s and registers them directly with IPC readers. The connection header parser requires `RpcConstants.HEADER` (`hrpc`), before SASL. [Listener/parser][N2] | The traced native entrypoint does not perform an SSL/TLS handshake or unwrap TLS records. A direct TLS ClientHello is not a valid native header. This conclusion comes from the read path, not just absence of a TLS configuration name. |
| Native RPC client | `Client.Connection` uses a configurable `SocketFactory`, then writes the Hadoop connection header and performs SASL. `NetUtils` can instantiate a supplied client factory class. [Client][N3] [Factory][N4] | Client extensibility can reach a separately provided TLS endpoint, but does not add the matching server endpoint or establish TLS 1.3/certificate validation. |
| DataNode streaming | `DataNode.initDataXceiver` constructs `TcpPeerServer`; both its normal constructor and `SecureDataNodeStarter` streaming resource use ordinary `ServerSocket`/`ServerSocketChannel`. [DN entry][D1] [TCP server][D2] [Privileged starter][D3] | “SecureResources” here concerns pre-bound/privileged resources, not a TLS ServerSocket. |
| DataTransfer negotiation | Ordinary TCP peers report no secure channel. The SASL receiver reads and validates `SASL_TRANSFER_MAGIC_NUMBER`, then exchanges SASL protocol messages. [TCP peer][D4] [SASL receiver][D5] | Stock TLS records are not accepted/decrypted as the DataTransfer preamble. |
| DataNode web service | `startInfoServer` creates a separate `DatanodeHttpServer` and stores HTTP/HTTPS information ports. [Web entry][D6] | HTTPS_ONLY/HTTPS certificates for that server do not wrap the streaming socket. Using its REST file interface would be a different, excluded path. |

`EncryptedPeer` is an abstraction over supplied protected streams, not proof that a stock TLS listener exists. Likewise, `peer.hasSecureChannel()`/trusted-peer branches can bypass DataTransfer SASL; marking a TLS wrapper “secure” and taking that bypass would not establish the required actual SASL privacy or the proposed SCRAM authentication. [Protected-stream abstraction][D7] [SASL bypass][D5]

## Actual QOP checks

Both Hadoop NN TOKEN and DataTransfer factories use `SaslMechanismFactory`; changing the name can request a registered provider but cannot create one. The stock default is DIGEST-MD5. [Mechanism factory][Q1] [DataTransfer participant][Q2]

SASL SCRAM-SHA-256's result is authentication, with no SASL confidentiality/integrity record layer; channel binding to external TLS is a different facility. [SCRAM standard][S1] Hadoop's DataTransfer `checkSaslComplete` normalizes null QOP to `auth` and refuses a result outside the requested set. The normal client and server both call this check. Thus a requested set containing only `auth-conf` cannot truthfully accept SCRAM `auth`. [QOP check][Q3]

The NN connection sets `useWrap` only when negotiated QOP is present and is not `auth`; otherwise it disposes SASL wrapping. This does not make `auth` equivalent to privacy. A provider is expected to obey the requested properties, and a checked client must independently reject an insufficient actual result. Lowering properties to `auth` to enable SCRAM changes the protection contract; an external TLS implementation would then carry confidentiality/integrity instead. [NN wrap selection][N2]

TLS 1.3 with authenticated endpoints could be a distinct modern channel policy, but neither a successful SCRAM exchange nor availability of TLS 1.3 in the JDK proves that this channel surrounds all native messages on every connection/retry. No such handshake was executed here.

## Customized callbacks do not create token identity mapping automatically

**NN:** `SaslRpcServer.SaslDigestCallbackHandler` interprets `NameCallback` as an encoded HDFS token identifier, obtains its password through the actual SecretManager, and normally requires authentication and authorization IDs to match. After SASL, `Server.getAuthorizedUgi` decodes the authorized ID as that token identifier and derives the user from it. Passing an ordinary principal/user string as SCRAM authorization ID therefore does not preserve TOKEN semantics. [NN callbacks][I1] [UGI derivation][I2]

**DN:** the normal callback obtains the password from the encoded block-token identifier and `BlockPoolTokenSecretManager`; its authorization callback sets the resulting ID. Actual block/file operation authority still has to be checked. Arbitrary username/password callbacks or a separate SCRAM user database would not prove equivalence to existing block-token rights. [DN callbacks and token password][D5]

Both handlers pass unknown callback types, the current name and token-derived password to `CustomizedCallbackHandler`. Its stock default throws on unknown callbacks; a configured implementation must actually adapt the exact provider's callbacks and preserve token kind/service/owner/expiry/authorization. It receives no existing generic TLS session/verified certificate/channel-binding parameter. Adding a callback class alone neither registers a SCRAM provider nor supplies TLS. [Callback extension][I3]

A proposed adapter can use the HDFS token's high-entropy secret as the SCRAM password without introducing user-password login, but that is still an unqualified server/client integration. Exact SCRAM name encoding, salt/iteration policy and bounds, token validation/expiry, authorization ID, channel binding, refusal behavior and two-identity isolation must be demonstrated. There is no positive interoperability result in this note.

## Minimum boundary changes if this alternative is pursued

| Extension | What must actually change | Why the original constraints have not passed |
| --- | --- | --- |
| In-process TLS on native NN and DN listeners | A named, maintained server transport implementation/patch must terminate TLS before the native parser; the client must speak matching TLS, verify endpoint certificates and keep all native traffic protected. Add the real SCRAM provider and token callback adapter on both services. | Not an existing stock 3.5.0 listener. SASL would be `auth`, so ADR-0220's actual dual-SASL-privacy requirement needs explicit replacement by the TLS+SCRAM policy. |
| External TLS termination for native byte streams | Separate trusted terminators/endpoints/certificate policy, explicit backend-hop protection/confinement, routing for advertised NN/DN endpoints, and SCRAM provider/callback integration. | Native protocol inside a tunnel may avoid WebHDFS, but TLS termination is an added trust/topology boundary. A clear backend hop or unbound endpoint cannot be ignored. It is not direct use of the original NN/DN TLS listeners, because those do not exist in the traced stock path. |
| Client-side SSL SocketFactory only | Works only if a matching separately supplied server endpoint exists. | Stock native servers still expect Hadoop preambles; this is not a complete transport. |
| Mark peers secure/trusted and skip SASL | A bypass of the present policy, not this alternative. | Does not establish SCRAM, TOKEN negotiation or actual SASL auth-conf. |
| Put TLS around existing DIGEST/3DES | Adds outer channel protection while leaving rejected inner algorithms active. | Violates the owner's explicit no-legacy requirement; cannot be counted as a modern pass. |

An explicitly selected TLS alternative must additionally define exact TLS versions/suites, certificate and native-service identity, authenticated binding of the SCRAM exchange, downgrade/cleartext refusal, backend exposure and all reconnect/cache paths. `SCRAM-SHA-256-PLUS` requires real channel-binding information; it cannot be asserted from the mechanism name or a callback receiving only token username/password. This note does not choose PLUS/non-PLUS or implement that bridge.

The smallest decision-enabling next step would first identify an existing exact TLS-capable native server implementation and exact SCRAM provider/callback artifacts. Only then design bounded synthetic NN/DN interoperability, wrong-token/identity, bad-certificate, missing-TLS, downgrade, tamper and reuse tests. If no such named server implementation is found, report the server-transport component as missing; do not start production crypto/proxy work to fabricate a passing proof.

No current authority permits calling the proposed configuration an accepted modern HDFS route. This source result supports an explicit architecture/protection discussion and a separately scoped proof, while keeping native HDFS, Kerberos and no-legacy requirements intact.

## Primary sources

[N1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/NameNodeRpcServer.java#L465
[N2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/ipc/Server.java#L1492
[N3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/ipc/Client.java#L655
[N4]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/net/NetUtils.java#L95
[D1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataNode.java#L1661
[D2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/net/TcpPeerServer.java#L47
[D3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/SecureDataNodeStarter.java#L112
[D4]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/net/BasicInetPeer.java#L132
[D5]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L217
[D6]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataNode.java#L1492
[D7]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/net/EncryptedPeer.java#L30
[Q1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslMechanismFactory.java#L36
[Q2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java#L55
[Q3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/DataTransferSaslUtil.java#L97
[I1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L310
[I2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/ipc/Server.java#L2230
[I3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/CustomizedCallbackHandler.java#L82
[S1]: https://www.rfc-editor.org/rfc/rfc5802.html#section-3
