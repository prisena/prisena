# Native HDFS token cryptography — 2026-10-26

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

This is a source-backed investigation for [Define HDFS cipher admission and
negotiated protection](https://github.com/prisena/prisena/issues/763). It makes
no algorithm, dependency or security-policy decision. The selected architecture
has Host-owned Kerberos acquisition and token-only Workers; its implementation
and cryptographic admission remain unproved.

The client source is published `hdfs-native` **0.14.6**, archive SHA-256
`8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`, upstream
`52be0dc397e50396c681e7836a9f14d0bfd22e38`, package path `rust`. Hadoop sources
below are pinned to `rel/release-3.5.0`; the earlier fixture recorded revision
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`. These are source observations,
separate from executed compatibility evidence.

## Four distinct protection legs

| Leg | Source-observed mechanism | Admission implication |
| --- | --- | --- |
| Host → KDC | Kerberos AS/TGS exchanges; long-term keys, reply-encrypting keys and ticket session keys have distinct enctypes | A library version or an AES keytab entry does not establish every negotiated enctype |
| Host → NameNode | GSSAPI Kerberos privacy using the established context | Check actual mechanism, negotiated protection and message confidentiality; requesting privacy is insufficient |
| Worker → NameNode | TOKEN authentication; default Hadoop mechanism DIGEST-MD5; candidate `auth-conf` wraps the entire RPC stream | The DataNode AES option does not upgrade this RPC stream |
| Worker → DataNode | Block-token DIGEST negotiation, followed by SASL protection or an optional cipher stream | AES/CTR replacement has different integrity properties from the SASL stream |

**Host/Kerberos.** MIT distinguishes the service's long-term key, session key
and reply-encrypting key. Selection depends on client/KDC/service capabilities
and policy; `permitted_enctypes` is relevant but installed MIT alone proves no
exact result. [MIT 1.22 encryption types](https://web.mit.edu/kerberos/krb5-1.22/doc/admin/enctypes.html#enctypes-in-requests).
The candidate chooses the strongest offered GSS layer but accepts integrity or
none if confidentiality is absent. Its `gss_wrap` and `gss_unwrap` calls pass
null for returned confidentiality state. A checked implementation must observe
actual protection rather than treating its request flag as evidence.
[Layer selection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L787),
[wrap/unwrap](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L545).

**Worker/NameNode.** The candidate's DIGEST implementation selects only
`3des` for confidentiality and instantiates two-key EDE 3DES-CBC
(`TdesEde2`). Its protected messages contain a sequence-associated HMAC-MD5
truncated to ten bytes (80 bits). The RPC reader/writer retain that SASL
session for subsequent RPC traffic: this is whole-stream legacy protection,
not merely a legacy initial handshake followed by AES.
[Cipher types](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/digest.rs#L22),
[cipher selection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/digest.rs#L89),
[message protection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/digest.rs#L481),
[RPC session installation](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L172).

Hadoop maps privacy to `auth-conf`. TOKEN uses its mechanism factory;
`DIGEST-MD5` is the default, while a configuration/environment override can
change the requested mechanism name. That configurability is not proof that
a modern privacy-capable provider exists, interoperates with this client, or
is admitted in the selected cohort.
[RPC mechanisms](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L225),
[default](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/fs/CommonConfigurationKeysPublic.java#L739),
[factory](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslMechanismFactory.java#L36).

**Worker/DataNode.** After DIGEST negotiation, the candidate offers optional
AES/CTR/NoPadding. A returned cipher option selects a raw cipher reader/writer;
without one it retains SASL. In the AES reader, bytes come directly from the
underlying stream and receive `apply_keystream`, bypassing SASL decode/MAC.
[Negotiation](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L670),
[stream selection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L729),
[AES read](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L449).
Hadoop likewise selects either cipher streams over the underlying connection
or SASL streams. AES/CTR here supplies no replacement cryptographic MAC.
The client's CRC32/CRC32C block checksums are corruption checks, not keyed
authentication. Thus an AES option plus a completed privacy handshake does
not establish cryptographic integrity for subsequent payloads.
[Server selection](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L387),
[cipher streams](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/DataTransferSaslUtil.java#L380),
[checksum verification](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/hdfs/connection.rs#L486).

## What the earlier proof actually measured

The [compatibility proof resolution](https://github.com/prisena/prisena/issues/761#issuecomment-6412041995)
records macOS arm64 native reads in an **unconfined diagnostic**, using explicit
MIT keytab/cache credentials to the NameNode and normal block-token reads to
the DataNode. Both server protection settings were privacy. The fixture did
not configure a DataNode AES cipher suite. Successful reads are consistent
with the source's default SASL path, but no negotiated cipher/enctype capture
was collected. The empty-environment Worker delivery failed.

It did **not** exercise the chosen token-only Worker → NameNode architecture,
DataNode AES, ciphertext tampering, complete downgrade rejection or exact
algorithm admission. No such new tests were performed for this note.

## Decision consequences, not a policy choice

An explicitly accepted legacy SASL compatibility profile and a requirement
for modern algorithms in every phase are materially different choices.
The latter is not supplied by the investigated token-only/default mechanism
through a configuration change or defensive allocation/cancellation patch.
A different mechanism, transport or authentication architecture needs a new
viability investigation and explicit authority; no automatic fallback follows.
There is no demonstrated “AES payload everywhere” middle option: NameNode
TOKEN RPC remains legacy, and DataNode AES/CTR loses the SASL MAC.

As external algorithm guidance, NIST's 2017 revision disallowed 2TDEA, and its
transition disallowed applying TDEA protection after 2023. This does not impose
a new project FIPS mandate or decide the owner's compatibility policy.
[NIST withdrawal notice](https://csrc.nist.gov/News/2023/nist-to-withdraw-sp-800-67-rev-2).

Exact source inventories, bounded parsing, resource accounting and task-drain
gates remain necessary but cannot substitute for actual negotiated algorithm,
message-protection and tamper/downgrade evidence on every admitted path.
