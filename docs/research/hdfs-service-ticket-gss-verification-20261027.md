# Native HDFS service-ticket GSSAPI verification

Recorded 2026-10-27 Asia/Shanghai from experiments on 2026-10-26 UTC. This is the
finite owner-authorized prerequisite for [Define HDFS cipher admission and
negotiated protection](https://github.com/prisena/prisena/issues/763), executed
under [Prove service-ticket-only GSSAPI for native HDFS with controlled DataNode
changes](https://github.com/prisena/prisena/issues/776). It does not supersede
[ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md), adopt a
server/client dependency or qualify application HDFS support.

## Result and its boundary

A finite modern authenticated native HDFS path **worked with the controlled
DataNode changes**. The Host used an explicit synthetic keytab and MEMORY TGT
to obtain exact NN and DN service credentials. The confined native child
received only those service credentials through private IPC, imported one
credential into each of two fresh MEMORY caches, and completed both native
NameNode RPC and DataTransfer GSSAPI privacy. Actual initiator/acceptor names,
mechanism, context flags, context enctype and protected-record confidentiality
were checked. The reader's four ranges equalled the independent Parquet oracle.

This changes the proposed Worker credential boundary: a Kerberos service
credential includes a secret session key and is not an HDFS Delegation Token.
It also requires a checked server cohort. The same final native client against
the same stored file with stock DN classes refused DataTransfer. Neither
result establishes a configuration-only solution for stock Hadoop or generic
cluster interoperability.

The prototype's process-global explicit profile is still file-backed and can
reload. Its fixed fixture configuration and single credential owner allowed
this experiment; neither immutable configuration nor multi-Job isolation has
been proved. Production adoption requires a new credential/protection decision
and the unresolved integration gates below.

## Exact executed cohort

| Item | Identity |
| --- | --- |
| Client archive | `hdfs-native` 0.14.6, SHA-256 `8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`; 85-file original inventory, original manifests/licenses retained |
| Client proof patch | Eight changed/added files, SHA-256 `47c8d9e33232671b55290f74d7622af49fe8008aa39144453e2a5bce6c9c84a8` |
| MIT archive | 1.22.2, 8,747,729 bytes, SHA-256 `3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13` |
| MIT proof patch | Seven files, SHA-256 `5e0ea575d117072ac24831492b6b00f21e561a66cc2de36c53806e782c0d6ed2` |
| Native client binary | Final matrix and stock control: SHA-256 `3c31a4578950fbef982e3da4fbe1aa3b3bd23aec6557d5e69ba9407bf2692a2b` |
| Server | Hadoop 3.5.0 commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`, Temurin 17.0.18+8, Linux arm64 |
| Cached fixture image | `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775` |
| Server patch | Two class roots, SHA-256 `ff02e74dd95a3a3b532d28e2210c4ab7a2b9a7a56245b997f9a7e67c05f7e61e` |
| Final server JAR | SHA-256 `8af4ebf0e1ab376309046c7084ea9817a7f6c492860a61ae5a96f6abbab8829a` |
| Parquet oracle | 346,300 bytes, SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`, 65,536-byte blocks, six stored blocks |

The [native artifact record](../../spikes/hdfs-service-ticket-gss-proof/evidence/native-artifact-cohort.json)
binds bridge, helper, dylib graph and build observations. The MIT v2 build failed
on the private `profile_copy` symbol; v3 used exported context/profile APIs and
was incrementally rebuilt and installed in that same build tree. That actual
cohort must not be described as a clean v3 rebuild. A later source replay has
its own identity and cannot retroactively replace the executed artifact.
A separate [clean v3 build](../../spikes/hdfs-service-ticket-gss-proof/mit-build/clean-v3-build-record.json)
then passed from the public archive and final patch. All 4,595 source files
matched the earlier successful source bytes/modes; 35 installed dylib entries
were recorded at the new prefix. That artifact has not rerun HDFS.

The [final native matrix](../../spikes/hdfs-service-ticket-gss-proof/runtime/evidence/native-matrix.json)
records its exact Rust source/lock/build identities. The independent fixture was
copied unchanged. Only a fixture-admin native writer seeded that finite HDFS
path, using the same GSS privacy route; this does not add application write
authority.

## Executed native cases

All final cases used an empty-environment confined child, the final binary and
private FD198 credential transfer. Each successful import enumerated exactly
one expected non-TGT credential per target cache. The captured
`explicitSealedProfile` flag means the proof hook accepted the explicit profile;
it does **not** certify immutable profile contents.

| Case | Observation and result |
| --- | --- |
| Reader | Exit 0. Ranges `0:4`, `65520:32`, `131056:64`, `346292:8` returned 108 bytes, including block crossings, all equal to the oracle. No full-file staging fallback. |
| Denied user | Exit 2. Authenticated NN returned `AccessControlException`; no successful range result. |
| NN record tamper | Exit 2. Actual GSS major 393216 (`BAD_MIC`), owner retired; no successful publication. |
| DN record tamper | Exit 2. Actual GSS major 393216; no successful publication. |
| NN record replay | Exit 2. Actual GSS supplementary status 2 (`DUPLICATE_TOKEN`), owner retired; no successful publication. |
| DN record replay | Exit 2. Actual GSS supplementary status 2; no successful publication. |
| Invalid block token | Exit 2 after successful GSS DN privacy. Client altered only the readBlock token password. An unchanged server `DataXceiver.checkAccess` warning in this exact case window witnesses failed token verification. |
| Actual ticket expiry | Exit 2 at Worker import, stage 4/code 6. Finish time `1793028962.748595` exceeded actual expiry `1793028957`; no imported credential or operation success. |
| Stock server control | Same final client, same volume/file: NN GSS privacy succeeded, DN did not complete a GSS context and operation exited 2. |

Tampering flips a protected record before local unwrap. Replay submits the same
valid protected record twice before publication. These are actual GSS refusal
controls at a synthetic client record boundary, not an external network MITM
or reordering test. The fixed native case driver itself captures outcomes;
the evidence verifier separately checks expected outcomes.

The block-token witness retains a fixed warning template and source/class/JAR
identities, not raw token identifiers, passwords or addresses. It is a
source-bound reason witness, not an authenticated `BlockOpResponse.status` or
a literal server exception-class observation. See the
[separate witness](../../spikes/hdfs-service-ticket-gss-proof/runtime/evidence/invalid-token-validation-witness.json).
The stock refusal does not isolate the two-evaluation handshake from stock
acceptor-name and Subject differences. The earlier
[source analysis](hdfs-service-ticket-gss-native-viability-20261026.md) describes
those as separate obligations.

## Actual protection and authority observations

- Both client legs established the Kerberos GSS mechanism with expected
  `reader@PRISENA.GSS.PROOF` initiator and exact `nn/localhost` or `dn/localhost`
  acceptor in that realm. Actual context flags were 318 (`0x13e`): required
  mutual/replay/sequence/confidentiality/integrity flags present, delegation and
  anonymous flags absent. Actual context/acceptor-subkey enctype was 20.
- Worker credential session enctypes were separately 20/20. Sanitized KDC
  AS/TGS observations separately record reply, ticket and session enctype 20;
  requesting allowed types alone was not treated as that observation.
- Wrap/unwrap checked returned confidentiality state and default QOP. The
  positive read recorded 27 encrypted wraps and 43 authenticated encrypted
  unwraps. The DN marker recorded GSSAPI, actual `auth-conf`, three exchange
  rounds and `rawCipher=false`. No raw AES/CTR stream replaced GSS records.
- Server token-MAC configuration selected HmacSHA256/256 bits. Actual selected
  generator and a public known vector were verified with 32-byte output; this
  did not export a secret generator key. The actual invalid readBlock-token
  refusal is additional evidence. CRC and GSS protection remain distinct.
- The controlled server patch supplies an exact acceptor, login UGI `doAs`, a
  finite generic handshake, actual `auth-conf` checks and principal allowlist.
  Original readBlock/token-manager classes stay unmodified. Block tokens remain
  bearer authorization and are not automatically bound to the GSS identity.
- The modified Seatbelt profile admitted only the fixture NN/DN TCP endpoints
  and explicit library/worker files. Direct probes admitted those two endpoints
  and refused the KDC and an unrelated loopback endpoint. This is the finite
  modified profile, not an acceptance of the application's original profile or
  a complete system-service/UDP/inherited-capability audit.

## Failed controls and repair history

The [first matrix](../../spikes/hdfs-service-ticket-gss-proof/evidence/rejected-first-matrix.json)
is rejected evidence. NN tamper and replay raised the actual GSS failure, but
upstream RPC reconnected after the one-shot fault had been consumed and the
operation then returned success. This showed why record refusal alone is
insufficient. The final patch makes a protection failure terminal for the
single proof credential owner and prevents the clean reconnect from turning
that Job into success. The exact
[two-file delta](../../spikes/hdfs-service-ticket-gss-proof/evidence/historical-retry-terminal-fix.patch)
links the rejected and final source snapshots. Its process-global owner is
not a production concurrent-Job design.

Other observed setup failures were retained: the initial internal Docker
network did not publish Host ports; the numeric Seatbelt address spelling was
rejected by the compiler; a Host minimum-life input below the bridge's admitted
range was refused before HDFS activity; the first MIT build failed as described
above. None is relabelled as a native pass. The fixed runtime bridge provides
no server-egress-isolation claim.

## Source-only or unrun gates

| Area | Status and next obligation |
| --- | --- |
| Framing and budgets | C framing selftest and eight Java frame tests passed; keytab/credential/frame/round caps exist. Complete hostile allocation, metadata/block-count, aggregate IPC, source-byte and original P/W funding proofs are unrun. Returned 108 bytes is not a wire-byte total. |
| Other identity/protection refusals | Source checks cover exact principals/endpoints, service-only contents, types, required flags/QOP, expiry and no fallback. Dedicated runtime wrong/missing ticket, wrong SPN/endpoint, insufficient-QOP and reordering controls are unrun. |
| Configuration | Explicit owner-owned bounded profile/keytab inputs, no ambient Worker acquisition and no KDC endpoint grant were exercised. Profile reopening/reload and immutable per-owner configuration remain unresolved. |
| Lifecycle | Finite parent/process and operation deadlines ran. Some final observations still had live runtime tasks. All-stage cancellation, socket/task drain, source quiescence and Job account-zero are unproved and explicitly false in records. |
| Concurrency | One credential owner and sealed process hook per process. Concurrent profiles/Jobs, principal/key rotation, per-Generation failure isolation and renewal are unrun. |
| Source consistency | Fixture contents were stable. Live-file revision admission, copied block vectors, snapshots, path changes and before/after fences were not tested here. See the [source admission audit](hdfs-snapshot-source-admission-20261027.md). |
| Application | Native keytab sheet/vault, Host four-lane Worker admission, source authority/discovery, Session/Hello, Open/Preview/SQL, native UI, signed bundle and distribution were not changed or tested. |
| Wider topology | No HA, multiple DNs, EC, encryption zones, other Hadoop/JVM versions, Intel Mac or production-cluster qualification. |

## Publication checks

The original runtime evidence was preserved byte for byte. Offline verification
checks all eight sealed JSON identities, the final/rejected/stock outcomes,
expiry and cleanup chronology. The separate source verifier checks 55 captured
Rust files, seven native files, final binary identity agreement and the exact
two-file rejected-to-final delta. Client archive reconstruction matched all
86 patched files; eight archive admission tests and four offline controller
tests passed. The isolated Rust harness passed formatting, two locked/offline
unit tests and Clippy with warnings denied. Cargo still emits its non-root
resolver notice from the unchanged upstream manifest.

A fresh bridge compiled with C warnings denied and its framing selftest passed.
The separate clean v3 MIT build passed as described above. Two network-none
strict Java rebuilds passed the eight framing checks and produced the exact
historical JAR, with 328 classpath JARs and compiler/runtime tools inventoried
in the [compile audit](../../spikes/hdfs-service-ticket-gss-proof/server/audit/rebuild-observations.json).
The first new classpath guard rejected legitimate directories before
compilation; the corrected guard's successful rebuilds and that failed attempt
remain separate. All owned compiler containers/private Docker configs were
removed. Current portable controllers have not rerun the HDFS services or native
cases. Local links, Python/shell/JSON syntax and Git whitespace were checked;
these checks add no application acceptance.

## Cleanup and decision handoff

Services exited on the unchanged lease at `2026-10-26T15:47:30.479704377Z` with
exit 124. Owned container/volume/network and Host-side generated credential
files were removed at `2026-10-26T15:50:22.971803+00:00`, **after** the lease
deadline. All native cases were terminal first. The
[cleanup receipt](../../spikes/hdfs-service-ticket-gss-proof/runtime/evidence/cleanup-receipt.json)
records zero residual credential matches and verified absence of the owned
Docker resources. Public source/oracle/artifact snapshots remain outside the
repository for hash checks; no global Docker prune or unrelated target cleanup
was performed.

This prerequisite establishes finite mechanism feasibility and a concrete
server/credential tradeoff for the human. It does not itself decide whether
Prisena should require a controlled DN patch, replace token-only Worker policy,
admit a particular production MIT API or narrow ordinary-file consistency.
Those remain named decisions on the [HDFS map](https://github.com/prisena/prisena/issues/752).
