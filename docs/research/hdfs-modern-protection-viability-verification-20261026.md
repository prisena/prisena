# Native HDFS modern protection: verification record

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Date: 2026-10-26. Evidence for
[Verify modern authenticated protection for native HDFS](https://github.com/prisena/prisena/issues/771).
The owner rejected the legacy profile. This record changes no accepted policy
and grants no application HDFS capability.

## Current finding

The reviewed stock Hadoop 3.5.0 / Temurin 17.0.18+8 cohort and candidate
`hdfs-native` 0.14.6 do not have a qualified path satisfying all of: token-only
Worker authentication, actual SASL privacy on both native HDFS legs, modern
encryption and cryptographic message integrity. This is a finding about the
named cohort and inspected alternatives, not every possible Hadoop extension.

The stock Java probe completed successfully **as an experiment**. Its successful
DIGEST privacy controls selected the rejected `3des` cipher. No case was marked
as modern admission. An exit-zero runner is not a passing HDFS protection gate.

## Executed evidence

| Check | Observed result | Limit |
| --- | --- | --- |
| Exact stock provider enumeration and actual participant construction | SCRAM-SHA-256/512 variants and DIGEST-SHA-256/512 had no matching client/server; Hadoop mechanism overrides selected the names but did not create their missing provider | Configuration capability is not interoperability |
| DIGEST privacy, default and explicitly requested cipher | Both peers selected `auth-conf` / `3des`; synthetic payload round trip succeeded and one altered protected message delivered zero bytes | Rejected legacy control, not an admitted cipher or a complete tamper/replay review |
| Installed weaker-mechanism controls | CRAM, PLAIN and the additional NTLM control completed only with `auth`; NTLM requested with `auth-conf` failed | Authentication does not satisfy privacy |
| Hadoop native mechanism factories | Both NameNode TOKEN and DataTransfer use the mechanism factory | Neither leg is universally hardcoded to DIGEST; an actual extension still needs qualification |
| Isolation and cleanup | No network, HDFS/KDC service or GSS login; read-only root/source, finite container resources; owned containers and private generated configurations removed | Synthetic Java provider evidence, not native Rust or application acceptance |
| Artifact consistency | Java source/runner and captured outputs match recorded SHA-256 values; accepted ADR-0220/0221 bodies are unchanged | The exact cached image is replayable locally; its earlier floating apt construction is not a reproducible distribution build |

The [Java findings](../../spikes/hdfs-modern-protection-proof/java/RESULTS.md)
hold the detailed matrix. The
[runtime guide](../../spikes/hdfs-modern-protection-proof/runtime/README.md)
holds replay commands and isolation limits, with
[sanitized observations](../../spikes/hdfs-modern-protection-proof/runtime/probe-results.json),
[exact cohort](../../spikes/hdfs-modern-protection-proof/runtime/observed-cohort.json)
and [cleanup receipt](../../spikes/hdfs-modern-protection-proof/runtime/cleanup-receipt.json).
The [artifact cross-check](../../spikes/hdfs-modern-protection-proof/runtime/reference-audit.json)
also verified all 26 original suite outputs and both additional control outputs,
including equality of their 19+1 JSON records with the persistent observations.

## Additional concrete provider experiment

A separate networkless run added the exact published Elytron 2.6.0.Final
provider and its fixed runtime dependency closure to the same cached image;
it did not change the stock observations or application dependencies. Strict
javac and the 11-case experiment completed, in approximately 4.5 seconds,
without OOM. The owned container was removed.

- An ordinary stateful Name/Password/Authorize handler authenticated through
  Elytron's unsupported-CredentialCallback-to-PasswordCallback fallback. An
  official public CredentialCallback adapter also authenticated. Wrong
  passwords, unknown authentication identities and denied authorization
  identities were rejected separately for both handlers.
- Both ordinary `auth` and requested-`auth-conf` positive exchanges returned
  raw QOP `null`, which Hadoop interprets as `auth`. Both peers rejected
  wrap/unwrap. No TLS or channel binding was supplied. These are authentication
  observations and explicitly fail the present privacy admission.
- A narrow diagnostic instantiated the actual Hadoop Digest callback handler
  with deliberately absent transport/SecretManager context. It observed a
  PasswordCallback without a NameCallback in the same batch and failed. That
  diagnostic does not prove complete original-handler incompatibility or a
  working token adapter; live token/owner/expiry validation was not exercised.

Generic-handler success therefore cannot be reported as a drop-in Hadoop
token-provider success. The separate
[SCRAM probe guide](../../spikes/hdfs-modern-protection-proof/elytron-scram/README.md)
describes the callback variants and limits.

## Source evidence and remaining boundary

The [source audit](hdfs-modern-protection-viability-source-20261026.md) records
the exact client/Hadoop/JDK/Elytron source identities and primary citations.
It distinguishes Host-to-KDC, Host-to-NameNode, Worker-to-NameNode TOKEN and
Worker-to-DataNode block-token protection:

- The candidate's TOKEN RPC protection applies the rejected DIGEST record
  layer to the complete RPC stream. DataNode AES cannot upgrade that stream.
- DataNode AES/CTR replaces the SASL record protection; its CRC checks do not
  supply a cryptographic message authenticator.
- The reviewed Elytron DIGEST-SHA implementations retain legacy record
  ciphers and HMAC-MD5. SCRAM supplies authentication without a SASL security
  layer, as specified by [RFC 5802](https://www.rfc-editor.org/rfc/rfc5802.html#section-3).
- A TLS envelope around the rejected legacy negotiation still runs the
  rejected algorithms. SCRAM plus external TLS would instead change the
  accepted actual-SASL-privacy contract and require a concrete peer/transport
  implementation; it is not a passing result under the current policy.

The [native transport audit](hdfs-scram-tls-native-transport-20261026.md) traces
the actual NameNode `hrpc` and DataNode SASL-magic entrypoints. Their stock TCP
listeners do not provide the proposed TLS endpoint; separate web HTTPS servers
do not protect those native streams. A TLS alternative therefore needs a named
server implementation or an explicit new termination boundary in addition to
the provider and token-identity callback work.

The [limited GSSAPI audit](hdfs-service-ticket-gss-native-viability-20261026.md)
examines a different possible boundary: exact Host-issued NN/DN service tickets
and GSSAPI in the Worker. It identifies DataTransfer's fixed exchange sequence,
acceptor-name and Subject obligations. That is source evidence, not an executed
GSS failure or success. It would change the accepted TOKEN-only Worker policy
and may require checked server changes; configuration alone is not a qualified
route. No such credentials or code changes were supplied by this investigation.

No modern native HDFS end-to-end negotiation, Host-issued token-only Worker
handoff, production client patch, file inspection, Preview or SQL was verified
by these experiments. Cipher admission and application adoption remain gated.
