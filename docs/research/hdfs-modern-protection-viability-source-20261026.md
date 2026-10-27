# Native HDFS modern protection: source viability audit

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Date: 2026-10-26. Source investigation for [Verify modern authenticated protection for native HDFS](https://github.com/prisena/prisena/issues/771), following [Define HDFS cipher admission and negotiated protection](https://github.com/prisena/prisena/issues/763). The owner rejected the legacy profile. This note selects no alternative, changes no accepted ADR, and does not implement a provider, proxy or cryptography.

## Result and scope

**No qualifying stock path has been identified for the reviewed token-only client/cohort with modern encryption, cryptographic message integrity and actual SASL privacy on both native HDFS legs.** This is a bounded negative result for the named sources, not a proof that all Hadoop extensions are impossible. Hadoop 3.5.0 has real mechanism/provider extension points on **both** NameNode RPC and DataTransfer; a configurable string is not an implementation or interoperability proof.

A source-only client patch can enforce rejection, but cannot unilaterally make an unchanged peer implement a new modern protected mechanism. Stock DataNode AES/CTR is not a fix: it replaces SASL message protection and supplies no keyed message authentication. Extra TLS that merely encloses still-rejected legacy negotiation does not meet the rejection. No qualified modern provider or new-version cohort is adopted here.

This audit read public sources and sanitized existing fixture metadata only. No runtime negotiation, provider installation, credential/cache/keytab access, service start or cluster mutation occurred. Companion Java provider/negotiation probes are owned by the root task; their executed results must be recorded separately before resolving the whole prerequisite.

## Exact inputs and evidence levels

- Repository: `d9c769852e4cfeb85a9fc008fbd527280a70ee67`, main checkout. Existing owner changes, including accepted policy drafts, were preserved; this note was uncommitted at that research checkpoint.
- Published `hdfs-native` 0.14.6 archive SHA-256 `8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`, VCS `52be0dc397e50396c681e7836a9f14d0bfd22e38`, package `rust`.
- Apache Hadoop `rel/release-3.5.0`, annotated tag `7b92f0bc7f8fb8f243635493da76e8f59475ef87`, peeled commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`. The earlier disposable fixture recorded this same Hadoop revision, Temurin **17.0.18+8**, linux/arm64, local image `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775` over official base `ghcr.io/apache/hadoop@sha256:41b5460a5206e469b9e77331500ca574abc4490d3785b42652473a919484c224`. Its floating apt reconstruction limit remains; source identity does not establish every deployed binary byte.
- Matching upstream OpenJDK source: `jdk-17.0.18+8`, peeled commit `20a272cada273ceeec432dc027ddb62a93304143`. This is a source reference, not a claim that a locally rebuilt JDK was executed.
- Concrete alternative-provider audit: WildFly Elytron **2.6.0.Final**, peeled commit `05eab9e75121e3688e4764fc944944c395e3047a`. It was inspected, not installed, linked or tested against Hadoop.
- Public downloads were read under `/tmp/prisena-hdfs-modern-source`. Existing fixture metadata came from the prior isolated worktree's `environment/observed-cohort.json`; no credential content was read. See also the existing [token cryptography note](hdfs-native-token-cryptography-20261026.md).

## Four protection legs

| Leg | Reviewed behavior | Remaining requirement |
| --- | --- | --- |
| Host → KDC | Kerberos has distinct long-term, ticket session and reply-encrypting key enctypes. Modern AES-based combinations exist; the selected principal/keytab alone does not prove all negotiated keys. [MIT enctypes][M1] | Record and enforce allowed actual enctypes, no weak fallback, memory-only ownership and finite authentication work. |
| Host → NameNode | Candidate GSSAPI can wrap the RPC stream, but currently chooses integrity or no layer if confidentiality is absent. [GSS implementation][R1] | Require the selected privacy/algorithm result and actual wrap/unwrap confidentiality, not just request flags. |
| Worker → NameNode TOKEN | Candidate selects `DigestSaslSession` and retains it for the whole RPC stream. Its auth-conf cipher is only two-key EDE 3DES-CBC, with a ten-byte HMAC-MD5 message authenticator. [RPC][R2] [DIGEST][R3] | That known path is rejected. DataNode AES does not upgrade NameNode RPC. |
| Worker → DataNode block token | Candidate uses DIGEST negotiation, then either SASL records or optional raw AES/CTR streams. [DataTransfer client][R4] | Both bootstrap and payload require a qualifying modern authenticated route; neither stock branch supplies the required combination. |

## Hadoop factories: configurable on both legs

For NameNode, `SaslRpcServer.AuthMethod.TOKEN` obtains its mechanism from `SaslMechanismFactory`; token password and owner mapping are supplied through the SecretManager callback. `SaslMechanismFactory` reads `hadoop.security.sasl.mechanism` (default DIGEST-MD5), and also has a higher-priority environment override. A future checked configuration must stay explicit; this source capability authorizes no application environment mutation. [NameNode mapping][H1] [Factory][H2]

**DataTransfer is not hardcoded to DIGEST-MD5 in Hadoop 3.5.0.** `SaslParticipant.MECHANISM_ARRAY` also comes from that factory; server and client factories use it at construction. The normal callbacks provide Name/Password/Authorize material, and DataNode and NameNode callbacks both have a `CustomizedCallbackHandler` extension for other callback types. Therefore a new actual provider/callback may be investigated; its existence cannot be inferred from the mechanism property. [DataTransfer participant][H3] [DataNode callbacks][H4]

The candidate Rust client does not use those Java factories. Its TOKEN and DataNode paths instantiate DIGEST directly. A mechanism change would require both an actual server provider/callback and a matching checked Rust implementation, with token/owner/service authentication and full protected streams tested. Changing only the Hadoop property can produce unsupported negotiation, not modern protection. [RPC][R2] [DataTransfer client][R4]

## Available provider evidence

| Concrete source | What exists | Why it is not a qualifying drop-in |
| --- | --- | --- |
| OpenJDK 17.0.18 SunSASL and JdkSASL | SunSASL registers DIGEST-MD5, CRAM-MD5, NTLM, plus client EXTERNAL/PLAIN; JdkSASL registers GSSAPI. [SunSASL][J1] [JdkSASL][J2] | A modern-looking mechanism string does not register a provider. GSSAPI needs the appropriate Kerberos identity/context, rather than an HDFS token password. Source listing must be paired with the actual fixture enumeration. |
| OpenJDK DIGEST-MD5 | auth-conf cipher list is 3des, rc4, des, rc4-56, rc4-40. [DIGEST source][J3] | No AES/AEAD security layer is selected by requesting stronger QOP. Rejecting every legacy cipher leaves no admissible member of this reviewed list. |
| Elytron 2.6.0 DIGEST-SHA-256/384/512 and related variants | Actual factory implementations exist, not merely names in documentation. [Factory][E1] | Its shared protection code still lists DES/3DES/RC4 variants, and shared `DigestUtil.HMAC_algorithm` is HmacMD5. A stronger authentication hash does not modernize its confidentiality/MAC record layer. [Record layer][E2] [Digest utility][E3] |
| Elytron SCRAM-SHA family | An actual SCRAM SASL client implementation exists. [SCRAM source][E4] | SASL SCRAM provides no SASL security layer; RFC 5802 explicitly relies on external channel protection. It cannot satisfy actual auth-conf by itself. [RFC 5802][S1] |
| GS2-KRB5/other GS2 mechanisms | Standardized GSS-to-SASL bridge | GS2 does not protect subsequent application messages; RFC 5801 intentionally omits SASL security layers. It is not a substitute for GSSAPI SASL auth-conf under the current requirement. [RFC 5801][S2] |

This is not an exhaustive survey of every custom provider. It establishes why two real provider families and the exact stock JDK do not solve the issue just by changing a name. No modern token/password-based auth-conf provider with complete Hadoop NN+DN interoperability was qualified in this audit.

## DataNode AES and TLS are separate propositions

Hadoop's DataTransfer client checks the completed SASL QOP, then chooses **either** a cipher stream over the underlying connection **or** SASL streams. Its reviewed `CipherOption` path admits AES/CTR/NoPadding and SM4/CTR/NoPadding; a missing configured/negotiated option retains SASL. The utility constructs CryptoInput/OutputStream directly; it is not an AEAD replacement. [Hadoop client][H5] [Cipher utility][H6]

The Rust AES path likewise applies a stream-cipher keystream directly instead of invoking SASL decode/MAC. Its data verification uses CRC32/CRC32C (or no checksum) rather than a keyed authenticator. Packet CRCs can detect ordinary corruption but are not a cryptographic integrity boundary. Negotiated key/IV/suite authenticity, framing, replay/order, and byte-lifetime accounting still require scrutiny even if an outer channel is later proposed. [AES selection][R4] [Checksum verification][R5]

TLS can provide modern confidentiality and authentication for the channel it actually terminates, but these cases must stay distinct:

- TLS around existing DIGEST/3DES still executes the rejected legacy protocol internally.
- TLS plus SASL auth/SCRAM avoids that legacy cipher only by replacing the requirement for actual SASL auth-conf; it is a protection-contract change, not a passing result under the present contract.
- A gateway/proxy introduces new endpoints, identity/trust/forwarding and topology. No native HDFS end-to-end claim follows from an HTTPS connection to that intermediary. This task neither designs nor implements one.
- TLS that ends before NameNode/DataNode does not prove the remaining hop's protection, nor make payload CRC into a MAC. Every actual leg needs explicit authentication, modern cipher/integrity and downgrade evidence.

## Constraint/change matrix

| Alternative | Feasibility status here | Minimum explicit change/proof |
| --- | --- | --- |
| Enforce current candidate's QOP/ranges only | Cannot remove its fixed rejected DIGEST record layer | Keep refusal; a client-only patch cannot make the stock peer negotiate a new mechanism. |
| Install/configure reviewed Elytron digest or SCRAM | Insufficient for the named reasons above; Hadoop integration unrun | Do not adopt based on SHA/AES primitives or mechanism listing. |
| Identify an existing modern token-compatible SASL auth-conf provider | No qualifying implementation found in the bounded audit | First name exact provider/version/license/protocol. Prove full NN/DN callback identity mapping, mutual authentication, authenticated records, privacy and modern algorithms, then inventory/patch/ABI/bounds/drain. No custom production cryptography in this task. |
| GSSAPI for Worker RPC using a service ticket/context | Modern Kerberos protection is plausible; token-only compatibility is not | Would change ADR-0221 item 6's explicit TOKEN-only/no Worker Kerberos or MIT import. A service ticket is not an HDFS Delegation Token. Host-only TGT does not by itself preserve that boundary. DataNode protection remains a separate problem. |
| Switch client to JVM/libhdfs | Unqualified; not disproved | Does not change default server mechanism/cipher list. Changes ADR-0220's chosen first Rust route and still needs all native/bundle/authority gates. |
| Add outer TLS/proxy, or change server/version/provider cohort | Unqualified extension | Must state the actual protection contract/topology/credential changes; TLS cannot hide rejected legacy use. A newer version name is not evidence of an authenticated modern token layer. No newer qualified cohort was identified here. |
| Custom modern SASL/provider and matching client changes | Extension points exist, implementation absent | Separate source/protocol/security scope and viability review; do not relabel newly invented cryptography as stock Hadoop support. |

## Smallest next proof and decision consequence

The source result enables a **negative stock-cohort finding** while preserving the hard rejection of legacy protection. It does not justify dropping privacy, passing TGTs to Workers, installing a provider, changing client route, or declaring HDFS impossible. ADR-0220/0221 remain unchanged; the cipher-policy/adoption gate stays closed until the resulting route is both explicitly selected and qualified.

For the existing cohort, the root's finite, synthetic Java probes should enumerate actual client/server factories and request auth-conf, demonstrate the rejected DIGEST control separately, and show unsupported/insufficient mechanism refusal. Report negotiated mechanism/QOP/cipher/key length and protected wrap/unwrap tamper behavior; no network cluster or credential is needed for these provider facts. That is not a proof of actual HDFS integration.

Before a new candidate deserves implementation planning, require: (1) an existing exact implementation and peer support, (2) documented record confidentiality and keyed integrity without rejected algorithms, (3) compatibility with token-only identity callbacks on **both** NN and DN, (4) no hidden TLS/legacy/privacy downgrade, and (5) a bounded isolated interoperability/tamper test design. If none passes, report that concrete missing component and return to an explicit architecture/protection decision. Do not force a positive artifact to keep the implementation schedule moving.

## Primary sources

[M1]: https://web.mit.edu/kerberos/krb5-1.22/doc/admin/enctypes.html
[R1]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L760
[R2]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L186
[R3]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/digest.rs#L22
[R4]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L614
[R5]: https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L486
[H1]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L225
[H2]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslMechanismFactory.java#L36
[H3]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java#L55
[H4]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L217
[H5]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferClient.java#L578
[H6]: https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/DataTransferSaslUtil.java#L294
[J1]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.security.sasl/share/classes/com/sun/security/sasl/Provider.java#L109
[J2]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/jdk.security.jgss/share/classes/com/sun/security/sasl/gsskerb/JdkSASL.java#L84
[J3]: https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.security.sasl/share/classes/com/sun/security/sasl/digest/DigestMD5Base.java#L90
[E1]: https://github.com/wildfly-security/wildfly-elytron/blob/05eab9e75121e3688e4764fc944944c395e3047a/sasl/digest/src/main/java/org/wildfly/security/sasl/digest/AbstractDigestFactory.java#L33
[E2]: https://github.com/wildfly-security/wildfly-elytron/blob/05eab9e75121e3688e4764fc944944c395e3047a/sasl/digest/src/main/java/org/wildfly/security/sasl/digest/AbstractDigestMechanism.java#L75
[E3]: https://github.com/wildfly-security/wildfly-elytron/blob/05eab9e75121e3688e4764fc944944c395e3047a/sasl/digest/src/main/java/org/wildfly/security/sasl/digest/_private/DigestUtil.java#L57
[E4]: https://github.com/wildfly-security/wildfly-elytron/blob/05eab9e75121e3688e4764fc944944c395e3047a/sasl/scram/src/main/java/org/wildfly/security/sasl/scram/ScramSaslClient.java
[S1]: https://www.rfc-editor.org/rfc/rfc5802.html#section-3
[S2]: https://www.rfc-editor.org/rfc/rfc5801.html#section-12
