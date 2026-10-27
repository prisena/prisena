# Observed Elytron SCRAM results — 2026-10-26

The separate 11-case experiment completed with strict
`javac -Xlint:all -Werror`, exit zero and no OOM, in approximately 4.5 seconds.
It used cached image
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`
(Hadoop 3.5.0 / Temurin 17.0.18+8, linux/arm64), network none, read-only
root/source/dependencies, finite container limits and synthetic memory-only
callbacks. The owned container was removed. No GSS login, TLS handshake,
HDFS connection or real credential was used.

The published dependency closure contains 21 selected JARs (1,694,172 bytes):
Elytron 2.6.0.Final modules, WildFly Common 1.6.0.Final and JBoss Logging
3.5.3.Final. The separate acquisition record includes an initially downloaded
provided Servlet JAR; that artifact was excluded from the actual classpath.
Versions, public URLs, POMs, exclusions and SHA-256 values are recorded in the
sibling runtime manifests. These are experiment inputs, not application pins.

| Handler / control | Actual result | Meaning |
| --- | --- | --- |
| Ordinary stateful Name/Password/Authorize, positive `auth` | Authentication completed; unsupported CredentialCallback fell back to a separate PasswordCallback | A generic compatible callback exists; no live HDFS token semantics were exercised |
| Public CredentialCallback adapter, positive `auth` | Authentication completed using official ClearPassword/PasswordCredential APIs, without PasswordCallback fallback | Provider API interoperability only, not a new cryptographic implementation |
| Wrong password, unknown authn ID and denied authz ID, both handlers | All six controls failed authentication | The finite synthetic identity/password controls were enforced |
| Positive with requested `auth-conf`, both handlers | Authentication completed, raw QOP null on both peers; Hadoop effective QOP `auth` | Requested privacy did not create an actual security layer |
| wrap and unwrap after each successful exchange | Both operations rejected with IllegalStateException on both peers | No SASL protected payload; no TLS or channel binding supplied |
| Actual Hadoop Digest handler, callback-grouping diagnostic only | Failed with SaslException / NullPointerException; trace observed PasswordCallback without same-batch NameCallback | Deliberately null transport/SecretManager context; not a full original-handler/token compatibility test |

All cases retain `privacyAdmission: false`, `hdfsInteroperabilityProven: false`
and `originalHadoopHandlerFullIntegrationProven: false`. A runner completing
successfully is not a passing protection gate. Generic-handler authentication
does not establish Hadoop TOKEN authorization-ID encoding, SecretManager
lookup, owner mapping, token expiry, native RPC/DataTransfer framing or source
authority. No conclusion about a complete callback adapter follows from the
grouping-only diagnostic.

Source SHA-256:
`21c78d73e9ba4deaf130651e9df743539f1026d2a56826444fdf7fd329ccbec2`.
Runner SHA-256:
`b12678e55f758f9fe6f7b6cd179f85334068661fab818c546dfff9d2fd6c5319`.
Compiled main-class SHA-256:
`b0225786243a9b7eb5232f79943b21f1c66bce2cbf90bb2515b50771f3c9c268`.

The raw sanitized output and compiled classes remain at
`/private/tmp/prisena-hdfs-modern-proof-20261026.0fof_gs_/output`.
The sibling `runtime/elytron/` records preserve the observations, exact cohort,
dependency/classpath manifests and cleanup. No JAR or class binary is included
in this source directory. The previous stock probe records are unchanged.
