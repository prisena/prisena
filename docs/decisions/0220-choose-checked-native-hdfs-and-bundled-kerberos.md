> **Superseded in part, 2026-11-19:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md) replaces item 4's requirement of Kerberos and privacy on both links and its refusal of lower protection, SIMPLE authentication and privileged-port DataNodes, and lifts the single-NameNode limit of item 3. [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replaces the "actual Job account zero" evidence this record requires. The native protocol route, the macOS Apple Silicon cohort, the Hadoop 3.5.0 first acceptance claim, the single-file scope and the exclusion of WebHDFS and whole-file download stay. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below remains verbatim.

> **Pure Rust client successor, 2026-10-28:** [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md) replaces the client/provider and MIT-specific delivery/loading direction under the owner's direct pure Rust application instruction. First-cohort scope, native keytab/vault, Host-only acquisition, exact service-only Reader, protection, source/funding and actual publication gates survive. The original record below is preserved byte for byte; application dependency selection and native acceptance remain separate.

**ADR-0220: Canonical HDFS record identity**

> **Identity correction — 2026-10-26.** This accepted HDFS record was first
> written under provisional ADR-0210. Published main already assigned that
> number to another decision. ADR-0220 is the canonical identity; the complete
> originally accepted record below is preserved byte for byte, including its
> provisional heading and links. This correction changes no accepted policy.
> The companion HDFS record is [ADR-0221](0221-own-hdfs-keytabs-and-delegate-job-tokens.md).
> Current implementation and proof status belong to the owning guides and
> [HDFS decision map](https://github.com/prisena/prisena/issues/752).

Original accepted body SHA-256: `df72734e010e2e9926d72cfe9b8c9f442a0a01cfe6990d81863e8184e4777584`.

---

# ADR-0210: Choose a checked native HDFS client and bundled Kerberos route

- **Date:** 2026-10-26
- **Status:** Accepted by the owner on 2026-10-26 for route and initial-scope policy only. The owner selected controlled Rust source patches, application-delivered MIT Kerberos, the initial compatibility cohort and privacy on both channels. No application dependency, credential source, sandbox exception or native capability is adopted by this record.
- **Scope:** Native HDFS directory discovery and single-file Parquet inspection, bounded Preview and read-only SQL; implementation remains a later effort.
- **Related:** ADR-0003/0152/0155/0161/0167; [client decision](https://github.com/prisena/prisena/issues/756), [HDFS map](https://github.com/prisena/prisena/issues/752).

## Context

The owner requires native `hdfs://` NameNode/DataNode access and Kerberos from
the first delivery. WebHDFS and a whole-file download fallback do not meet that
destination. HDFS is another source/access path for the existing Parquet plugin,
not a new Format Plugin or a directory-as-table Query capability.

The [isolated compatibility proof](https://github.com/prisena/prisena/issues/761#issuecomment-6412041995)
demonstrated macOS arm64 native listing and exact noncontiguous reads through
explicit MIT configuration against a disposable secure Hadoop 3.5.0 fixture.
The unmodified client failed the current empty-environment Worker delivery
contract. Independent source review also identified unbounded-before-allocation
network/metadata paths, connection-reuse authority questions, incomplete task
ownership and missing enforcement of required protection. Small-file success
and one stalled-read observation do not clear those gates.

## Decision

1. Choose the **Rust native client route with controlled source patches**.
   Published `hdfs-native` **0.14.6** is the reviewed source baseline, archive
   SHA-256 `8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551`,
   VCS `52be0dc397e50396c681e7836a9f14d0bfd22e38`, package path `rust`.
   Preserve the complete original archive, manifests, licenses and source/mode
   inventory, with exact patches and source/tamper verification. The eventual
   checked artifact must have its own immutable identity and independent locked
   checks. This baseline is not an approved root dependency pin or an approval
   of an as-yet-unwritten patch. Exact artifact selection and the resulting
   application graph require a separate adoption record and verification.
2. Deliver a **determined MIT Kerberos library cohort with the application**.
   Qualify its exact source/build inputs, transitive libraries, architecture,
   loading location/timing, licenses and signing/library-validation behavior.
   The proof's existing Homebrew MIT 1.22.2 installation is diagnostic evidence,
   not the selected distributable artifact. Resolve libraries and configuration
   explicitly; preserve the empty Worker environment and current Seatbelt
   boundary. This choice grants no ambient credential chain, arbitrary config/
   keytab/cache reads, authentication-file sandbox extension or additional
   pre-confinement credential acquisition. A needed security-boundary change
   requires its own explicit decision.
3. Limit the **first acceptance cohort** to macOS Apple Silicon, exact Hadoop
   **3.5.0**, one NameNode and ordinary replicated standalone Parquet files.
   Inspection, bounded Preview and read-only SQL retain their single-file
   scope. Intel Mac, other Hadoop versions/vendor distributions, HA,
   federation, erasure-coded files and encryption zones/KMS are outside this
   first acceptance claim and need separately approved scope and evidence.
   The proof used one DataNode and replication one; it establishes no broader
   DataNode/replica-failover matrix. The acceptance decision must state and
   exercise the actual supported topology before making such a claim.
4. Require **Kerberos and privacy on both NameNode RPC and DataNode transfer**.
   Check the actual negotiated protection, including all reconnect/retry/reuse
   paths; refuse a lower or absent QOP, SIMPLE fallback and trusted/privileged-
   path protection bypass. Merely setting `hadoop.rpc.protection` or
   `dfs.data.transfer.protection` does not satisfy this policy. The original
   candidate's negotiation behavior must change or be wrapped at a checked
   internal seam, with positive and downgrade/omission tests.
5. Keep **algorithm admission explicitly unresolved and blocking adoption**.
   Privacy is a QOP, not an AES or all-phase cipher guarantee. The reviewed
   client has a 3DES DIGEST handshake and optional AES payload path; Hadoop can
   retain SASL when no payload cipher is selected. The prior fixture recorded
   neither negotiated algorithms nor key lengths. The separate
   [cipher-admission decision](https://github.com/prisena/prisena/issues/763)
   must choose permitted RPC algorithms, DataNode handshake/key exchange,
   payload suites and key lengths, and the actual enforcement/evidence needed.
   No algorithm or legacy-handshake exception is implicitly approved here.
6. Keep **credential ownership and source authority as separate decisions**.
   The client must accept explicit native configuration and authorization
   inputs. Credential sources, acquisition/renewal, Host/Worker placement,
   Binding/Generation handoff and cleanup remain in the
   [credential decision](https://github.com/prisena/prisena/issues/757).
   HDFS path/file/snapshot identity, revision guarantees, source scope and
   finite read/accounting contracts remain in the
   [source decision](https://github.com/prisena/prisena/issues/758).
   S3 bucket/ETag and HTTP transport definitions do not become HDFS contracts
   by renaming them. Native-only secret entry, vault-lock semantics and
   separate revocation under ADR-0152 remain in force.

## Required patch and adoption gates

The controlled client must expose finite admission before peer-sized RPC,
packet, SASL, block-inventory and listing allocations; checked range arithmetic
and contextual errors; actual retry/source-byte/buffering limits; and an
authority-aware connection lifecycle. Capability failures must terminate rather
than enter ordinary failover backoff. Authentication and negotiated protection
must remain bound to the admitted Connection Revision and per-reading-Job
Credential Generation through reuse, cancellation and revocation.

Task registration/stop/join, all-stage cancellation, held sockets/buffers,
source quiescence, final validation, retained values and actual Job account zero
need separate source-bound evidence. Public-future timeout, dedicated-runtime
destruction, a zero task snapshot or small-fixture RSS does not substitute for
those proofs. The exact bounds and ownership contracts are inputs from the
remaining decisions, not numeric allowances invented by this record.

Application adoption remains blocked until the cipher, credential, source and
acceptance decisions are settled and the exact patched source/MIT/build cohort
passes its source, locked, strict, feature/ABI, confinement and native gates.
Review any root manifest/lock changes together and preserve every existing
source pin, engine identity and truthful toolchain floor; this record grants no
exception for a dependency/feature conflict. Keep the engine-free Host and the
existing generic Worker/Document/Query lifecycle. Real native Open, Preview,
SQL/Run evidence, drift/failure/cancel/revocation and retained-evidence behavior
must pass before exposing a support claim. Final bundle/signing/distribution
and an untested architecture remain distinct gates.

## Alternatives and consequences

The owner accepts maintenance of a checked Rust source and native-library
cohort to avoid making a JVM/JNI/helper delivery route the first implementation.
The official Java route remains an unqualified alternative if this route cannot
meet the frozen gates; it has not been disproved. Adopting the unmodified Rust
crate, relying on system/Homebrew discovery, relaxing Worker authority or
interpreting diagnostic success as application acceptance would leave measured
failures and source boundaries unresolved.

This record changes policy documentation only. Current root dependencies,
build selections, credential sources, remote authority and supported product
remain unchanged. Follow-up implementation may proceed only within the
completed map's decisions and its explicit adoption gates.

## Source references

- [Exact client GSS capability checks](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L291)
- [Client RPC protection negotiation](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L787)
- [Client DIGEST cipher selection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/digest.rs#L89)
- [Client optional payload cipher and fallback](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/sasl.rs#L670)
- [Hadoop 3.5.0 secure-mode contract](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/SecureMode.html)
- [Hadoop payload cipher negotiation](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/DataTransferSaslUtil.java#L294)
