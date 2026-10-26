# Observed Java SASL/provider results — 2026-10-26

This is a negative result for the exact tested stock cohort, not a claim about
all possible SASL extensions. No production architecture or algorithm is chosen.

The environment owner executed `run.sh` in cached linux/arm64 fixture image
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`:
Hadoop 3.5.0 (`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`) and Eclipse Temurin
17.0.18+8. The container had no network, read-only root/source, dropped
capabilities, synthetic callbacks and dummy Kerberos settings. No GSS login,
HDFS connection, service, real cache/keytab or application path was exercised.

`javac -Xlint:all -Werror` passed. The main probe exited 0 in approximately
5.6 seconds; no OOM or parent timeout occurred. The main container was removed.
The separate NTLM auth-only control used the identical compiled probe class
and the same isolated image; its container was also removed.

| Experiment | Actual result | Interpretation |
| --- | --- | --- |
| DIGEST-MD5, requested auth-conf, provider-default cipher | Client/server QOP auth-conf, cipher `3des`; exact synthetic round trip; changed protected message delivered zero bytes | Valid legacy control, explicitly **not** modern admission |
| DIGEST-MD5, explicitly requested 3des | Same selection, byte equality and tamper rejection | The observation does not depend only on a requested label |
| CRAM-MD5 and PLAIN, requested auth-conf | Both complete with QOP `auth` | Provider presence and successful authentication do not satisfy privacy; the harness rejects the resulting QOP |
| NTLM, requested auth-conf | Actual creation fails with SaslException | No auth-conf success; no raw error text retained |
| NTLM, auth-only control | Both participants created; two exchanges; both QOP `auth` | Confirms an installed mechanism can work while failing the required protection level |
| EXTERNAL | Client exists, server creation returns null | No usable pair in this cohort |
| SCRAM-SHA-256, SCRAM-SHA-256-PLUS, SCRAM-SHA-512, SCRAM-SHA-512-PLUS, DIGEST-SHA-256, DIGEST-SHA-512 | Actual client and server creation return null; mechanisms absent from registered factories | No installed matching provider for these requested names/QOPs, rather than a conclusion based only on names |
| GSSAPI | Registered, deliberately not authenticated | Needs separately authorized Kerberos credentials and does not establish the selected TOKEN-only route |
| Hadoop default DIGEST factory | Both native NameNode TOKEN and DataTransfer select DIGEST-MD5; DataTransfer client/server participants create | Factory plumbing exists for the legacy control |
| Hadoop SCRAM-SHA-256/PLUS and DIGEST-SHA-256 overrides | Both TOKEN and DataTransfer select the requested name; participant construction fails with NullPointerException when the underlying factory returns null | Configuration changes selection but does not install or implement a provider |

The DataTransfer source/runtime uses `SaslMechanismFactory`; it is **not**
hardcoded to DIGEST-MD5 in Hadoop 3.5.0. No claim of a viable modern provider
follows from its configurable name. Public source:
[SaslParticipant](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java#L55),
[mechanism factory](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslMechanismFactory.java#L36).

The JDK labels negotiated legacy 3des strength `high`; that label is not an
algorithm-policy acceptance or key-length proof. Cipher reflection inspected
only the known `negotiatedCipher` field of synthetic participants. Protected
message tampering was one synthetic alteration, not a complete cryptographic
review, replay/ordering proof or real HDFS interoperability test.

Main source SHA-256:
`9aba268aabb35fcee38f6b56c32bcccf304f32e14636b25ff4585d5ade7cd0f9`.
Compiled main class SHA-256:
`be827b6d733e6781511f3cf6ff5369e320997cbca5c82c6a12ad815890437c65`.
Executed runner SHA-256:
`27ec2dae3a9b768dacbe21cddcff3a5a92496b9aec92f4bc94abded5d6fc40ea`.
The runtime records retain Java modules/Hadoop JAR hashes and exact container
limits. Outputs omit challenge/response/password/digest/payload bytes.

Main raw sanitized output:
`/private/tmp/prisena-hdfs-modern-proof-20261026.f1pwpz25/output`.
Separate NTLM control:
`/private/tmp/prisena-hdfs-modern-proof-20261026.qgilb1j3/output/control-ntlm-auth-only.jsonl`.
The sibling runtime evidence owns persistent cohort/results/cleanup records.
The NTLM control was an additional invocation of existing classes, rather than
a second complete provisioning/replay of `run.sh`.
