# Native HDFS service-ticket-only GSSAPI: limited source feasibility

**Later evidence:** the owner subsequently authorized the finite native
prototype. Its [verification record](hdfs-service-ticket-gss-verification-20261027.md)
reports the actual controlled-server result and remaining gates. The source-only
findings below describe the pre-experiment investigation; their “unrun”
statements are historical.

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Date: 2026-10-26. Read-only source follow-up to [modern viability](hdfs-modern-protection-viability-source-20261026.md) and [SCRAM/TLS transport](hdfs-scram-tls-native-transport-20261026.md). This examines a candidate **only if the accepted token-only boundary is explicitly reconsidered**: Host-issued exact NN/DN service tickets, no Worker TGT/keytab/KDC, GSSAPI privacy with approved AES-based Kerberos protection, and retained readBlock tokens. No policy, issue, server configuration or implementation was changed; no credential or negotiation was executed.

Sources are exact Hadoop 3.5.0 `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0` and matching OpenJDK 17.0.18+8 `20a272cada273ceeec432dc027ddb62a93304143`. Source copies were inspected under `/tmp/prisena-hdfs-modern-source`. This is not a claim that those binaries or a particular MIT import path passed.

## Result

**No configuration-only, client-only route is established for both stock NN RPC and DataTransfer.** The NN has a normal GSSAPI route, but the DN candidate has concrete naming, Subject and handshake-framing obligations. A finite single-DN `hdfs/0@REALM` arrangement could address one naming mismatch; it does not establish Subject availability, the required complete GSSAPI handshake or protected readBlock interoperability.

The strongest identified code obstacle is the DataTransfer **fixed two-evaluation handshake**, versus the normal mutual GSSAPI context plus separate SASL security-layer negotiation. That needs a source-bound runtime confirmation and potentially a client/server handshake change, even when an exact acceptor principal and Subject are supplied. It cannot be called a successful configuration workaround.

## What the stock paths actually do

1. **NN RPC GSSAPI already has a specific identity path.** `SaslRpcServer` treats KERBEROS separately from TOKEN, derives protocol/server name from the daemon login principal, and constructs the GSS server inside the daemon UGI's `doAs`. IPC uses a state-driven SASL exchange rather than DataTransfer's fixed sequence. A Worker authenticating with GSSAPI would follow KERBEROS, not the HDFS token-password callback. That is an authentication-boundary change from ADR-0221 item 6. [NN factory][H1] [RPC state machine][H2]

2. **DN GSS target is not derived from its ordinary principal.** `SaslParticipant` fixes `PROTOCOL="hdfs"` and `SERVER_NAME="0"`, while taking only the mechanism name from `SaslMechanismFactory`. OpenJDK's GSS server converts protocol/server name into the host-based GSS target `hdfs@0`, then explicitly acquires an acceptor credential for that name. An ordinary `dn/<actual-host>@REALM` Subject is not automatically the requested acceptor. [DN factory][H3] [JDK credential target][J1]

   The proposed single-DN `hdfs/0@REALM` credential is therefore a **specific naming hypothesis**, not inherently impossible. Exact GSS name canonicalization/default realm and the actual ticket server name must be observed. It authenticates that configured service principal, not arbitrary DN hostnames. Sharing this same artificial principal across several DNs would create a different identity scope. This note does not provision it or verify that changing the daemon login principal preserves registration/ACL behavior.

3. **Configured login UGI is not proof of a current acceptor Subject.** Normal DataNode startup calls `SecurityUtil.login`/`loginUserFromKeytab`, which sets the global Hadoop login UGI. It then constructs ordinary Daemon threads for DataXceiver handling. `SaslParticipant.createServerSaslParticipant` does not have the explicit UGI `doAs` seen in the NN path. The normal source path therefore does not itself prove that the exact `hdfs/0` acceptor credentials are available in the JGSS calling Subject. A Subject-aware bootstrap/wrapper or server change may be required; relying on ambient JAAS/cache fallback is not a passing substitute. [DN startup][H4] [UGI login][H5] [DN factory][H3]

4. **Mutual GSSAPI needs more than the DN's two evaluations.** DataTransfer server evaluates the first client payload, sends its response, evaluates a second client payload, and immediately calls `checkSaslComplete`. The client likewise has a fixed two-response sequence. [Server exchange][H6] [Client exchange][H7]

   OpenJDK GSS privacy defaults to mutual authentication. When accepting AP-REQ yields an AP-REP, the server first establishes the GSS context, then on another evaluation sends its wrapped four-byte security-layer offer, and completes only after receiving the client's protected selection/authzid. In that ordinary AP-REP path, the second DN evaluation produces the layer offer rather than completion; the stock completion check fails. This is a source-traced obstacle, not an executed error record. Do not disable mutual authentication to manufacture a pass. [JDK server stages][J2] [JDK client mutual/final stages][J3]

5. **Null GSS authzid avoids one token-name confusion, not all authorization work.** OpenJDK's GSS server uses the authenticated peer as authzid when the client supplies none, then calls `AuthorizeCallback`. DN's existing callback authorizes the supplied authorization ID, without a principal-to-block-token comparison. Supplying a base64 block-token identifier as a GSS authzid would request a different identity and is not required merely to preserve readBlock's token. A checked client must freeze the intended principal and observe actual initiator/acceptor identities. [GSS authzid][J4] [DN callback][H6]

6. **readBlock retains a real, separate token check.** `DataXceiver.readBlock` calls `checkAccess` with the original block token and READ mode before constructing its sender. The token-object overload checks block pool/block ID, mode, expiry and token password. Its expected userId is passed as **null** on this route, so it does not bind token owner to the GSS peer principal automatically. That is a distinct bearer authorization layer; correct source/Generation/connection association remains a caller/checked-integration obligation. [readBlock and call][H8] [Token validation][H9]

7. **Disabling optional raw cipher upgrade preserves SASL records only after genuine completion.** If no cipher option is selected, DataTransfer returns SaslInput/OutputStream wrappers around the negotiated participant. This can preserve GSS message confidentiality/integrity in principle; it does not repair the preceding credential/stage issues or establish actual AES enctypes. Reject trusted/privileged/no-protection bypasses, and test that the entire payload remains wrapped. [Stream construction][H3] [Server choice][H6]

## Minimal explicit boundary changes and unrun facts

- This candidate requires revising ADR-0221's **Worker TOKEN-only/no Worker Kerberos or MIT import** rule. A Kerberos service ticket plus its session key is not an HDFS Delegation Token. Keeping TGT/keytab and KDC work in the Host narrows, but does not preserve unchanged, the current Worker credential surface. The actual Worker GSS runtime/library loading/import and no-KDC behavior need their own proof.
- Host delivery of an exact, finite service-ticket set must preserve principal, endpoint/service identity, Job/Generation, expiry, correlation and no refresh/fallback. Service-ticket-only initiation without a TGT is unverified for the chosen native API. No claim follows merely from an installed GSS library.
- A single-DN `hdfs/0` Subject can be a narrowly scoped experiment, but it is not a generic advertised-DN naming solution. Server Subject setup, daemon identity effects and the two-evaluation constraint must be resolved before a complete native-read proof. Changing server handshake/bootstrap is a new checked server/cohort dependency; it is not solely a Rust client patch.
- Actual approved KDC/ticket/session enctypes, GSS confidentiality/integrity flags, mutual authentication, replay/order/tamper rejection, no raw AES/CTR replacement, block-token refusal, wrong service/principal, expiry and resource/drain behavior remain unrun.

A smallest future experiment, if separately authorized, should first show the exact Subject/target and count GSSAPI/SASL exchanges for an actual service-ticket-only initiator, including the expected stock two-step refusal. Only after a precisely identified framing/bootstrap solution should it attempt one protected readBlock with a valid and an invalid original block token. This source audit does not implement that solution or claim a modern HDFS route.

## Primary sources

[H1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L97
[H2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/ipc/Server.java#L2396
[H3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java#L53
[H4]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataNode.java#L3242
[H5]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/UserGroupInformation.java#L1130
[H6]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L379
[H7]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferClient.java#L515
[H8]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataXceiver.java#L580
[H9]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/security/token/block/BlockTokenSecretManager.java#L345
[J1]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/GssKrb5Server.java#L85
[J2]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/GssKrb5Server.java#L147
[J3]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/GssKrb5Client.java#L134
[J4]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/GssKrb5Server.java#L305
