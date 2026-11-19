# ADR-0232: Implement native HDFS with a controlled pure Rust client

> **Superseded in part, 2026-11-19:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md) replaces item 5 (enctype 20 GSSAPI with auth-conf on both links), item 6 (the operator-controlled server cohort and explicit GSS mappings) and the post-range observations kept by item 4; it adds `getServerDefaults` and `getDataEncryptionKey` to the read-only calls. [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) replaces the Reader delivery, confinement and receipt preserved by item 4, and [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) its funding obligations. The pure Rust client, the controlled Kerberos provider, the `getLocatedFileInfo` observation, Host-only keytab, TGT and KDC acquisition and staged delivery stay. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below remains verbatim.

- **Date:** 2026-10-28
- **Status:** Accepted route and staged implementation direction under the owner's direct instruction to keep the client and authentication pure Rust, connect HDFS to the application in the independent worktree, and create/merge verified incremental PRs. The exact implementation recommendations below use the standing configuration delegation; the owner did not separately answer dependency-version or Rust-module design questions. Application dependency selection and native acceptance remain separately evidenced.
- **Scope:** Native HDFS directory browsing and one Parquet file's Inspection Document, bounded Preview and read-only SQL. Preserve the existing first macOS Apple Silicon/Hadoop3.5.0/one-NN/ordinary replicated-file cohort.
- **Related:** ADR-0220/0224/0225/0226/0227/0228/0230/0231; [HDFS implementation plan](../HDFS_IMPLEMENTATION_PLAN.md), [pure Rust feasibility](../research/hdfs-pure-rust-client-feasibility-20261028.md), [verified Docker client](../../spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md).

## Context

The owner clarified that Prisena's client and authentication must be pure Rust;
Docker may run Hadoop and the existing server patches. The isolated native
client now completes actual keytab AS/TGS, NN/DN GSS privacy and file/range
comparisons in the permitted normal Linux cohort. [The first implementation
PR](https://github.com/prisena/prisena/pull/856) preserves exact sources,
failed-first evidence, successful runs, cleanup and the limits of that result.
It does not qualify application credentials, source ownership or macOS runtime.

The old route selected a controlled hdfs-native backend and delivered MIT
Kerberos. That client dependency/delivery choice conflicts with the owner's
new direction. Its protocol, security, authority and lifecycle requirements
remain useful and must not be lost in a provider replacement.

## Decision

1. Implement the HDFS client and Kerberos/GSS path in Rust. Replace the
   hdfs-native/MIT client dependency direction of ADR-0220 with Prisena-owned
   bounded read-only protocol modules and a controlled Rust Kerberos provider.
   Do not invoke a client JVM, kinit, MIT/Heimdal GSS, system Kerberos framework,
   credential helper, ambient profile/cache or WebHDFS/gateway fallback for
   application HDFS acquisition or reads. Ordinary Rust standard-library OS
   interfaces do not constitute a Kerberos provider.
2. Use the exact published **krb5 1.0.0** archive as the controlled provider
   source baseline:516135 bytes, SHA256
   `88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`,
   VCS `cfb5cae9561349eb4067015c60421977cfd066de`. Defaults remain disabled.
   Preserve its complete original manifest/license/source inventory, original
   archive identity and exact reviewed patch. An app-selected controlled copy
   needs its own checked source/build identity, independent locked production
   interface harness and reviewed root manifest/lock change. The unmodified
   library and the excluded prototype do not have application authority.
3. Concentrate identity/configuration/path/source contracts in an engine-free
   HDFS contract module shared by native Host, authentication and transport.
   Keep Rust authentication and read-only NN/DN behind focused modules. Reuse
   the existing Parquet random-access interface and guarded Query provider;
   add no format plugin, directory SQL table or unrestricted DataFusion HDFS
   store. A configuration value itself grants neither network access nor
   credential/source authority.
4. Preserve Host-only bounded keytab/TGT/KDC acquisition, native vault keytab
   import and original Binding, exact service-only Reader delivery, same-binary
   per-Job Reader confinement, expiry/revocation, shared funding, range
   quarantine, initial/post-range/final observations and actual exit/reap
   publication receipt. ADR-0224/0226/0227/0228 continue to govern those rules.
   Only their MIT-specific client/provider/loading references are replaced.
   Existing numerical ceilings survive as Rust ownership/buffer ceilings;
   removing a C provider does not erase funding obligations.
5. Preserve standard enctype20 GSSAPI/auth-conf on both links, every relevant
   key-role check before use, cryptographic integrity, strict directional
   sequences and no fallback. Requested flags remain labelled requested;
   they are not actual protection evidence. Qualify the Rust provider's actual
   established identity, mutual exchange and owned message-protection state
   rather than copying requested flags into an inquiry result. Missing actual
   required evidence refuses activation. ADR-0225's policy is not relaxed.
6. Keep the operator-controlled Hadoop/DataNode/JDK server cohort permitted by
   the owner. ADR-0230's independent stock/GSS ports and ordinary-only server
   legacy exception survive; Prisena still connects only to explicit GSS
   mappings. ADR-0231 continues to govern server Java maintenance. Java and
   infrastructure kinit may prepare disposable test services/data, but their
   result cannot stand in for application Rust authentication or file reads.
7. Deliver independently reviewed PRs, with implementation, verification and
   activation recorded separately. Start with pure contracts and source
   adoption, then Host authentication/native vault/Connection/discovery,
   Reader transport and supervision, and existing Parquet Open/Preview/Query
   integration. Enable application access only when its required source,
   authority, protection and native gates are met. Existing S3 behavior,
   engine pins, credential-vault source policy and generic Worker contracts
   remain unchanged unless a later reviewed slice explicitly extends them.

## Required implementation and qualification

The provider must add a bounded service-only constructor, strict structured
principal/keytab handling, redacted diagnostics, explicit secret ownership and
retirement, actual20 checks before decryption/derivation, no-referral same-realm
AS/TGS and externally driven deadline/cancellation/funding-aware KDC transport.
A blocking login wrapped in timeout or a permissive ccache decoder is not the
selected interface. Inventory remaining transient copies honestly; process exit
or a zeroizing owner does not prove whole-process secret erasure.

Use one bounded getLocatedFileInfo observation with original field presence and
complete content witness, and bounded getListing for Host discovery. The
prototype's separate getFileInfo/getBlockLocations calls are not production
observation authority. Reader endpoints, source/Generation/Job correlation and
private completion are enforced independently of successful authentication.

Require the selected coherent source/artifact/native matrix, actual native
keytab/vault/Check/list/Open/Preview/SQL, paid retained aliases, process/final
fences and normal cleanup before support claims. Linux Docker evidence remains
separate from macOS runtime and final distribution evidence. All previously
stopped validation remains stopped and unqualified; this record neither resumes
it nor silently waives the corresponding required assurance.

## Consequences and alternatives

Rust removes client JVM and Kerberos C-library delivery/ambient-provider seams,
but adds maintenance of exact Kerberos source patches and a small native HDFS
wire implementation. Reusing hdfs-native would also require replacing its
native GSS, Digest DataNode, discovery/cache and ownership paths. Direct owned
modules fit the already demonstrated normal route and existing range interface.
A Java client, unchanged MIT client or gateway conflicts with the current owner
instruction. Neither a dependency-only build nor the positive prototype is an
application acceptance shortcut.

This record partially supersedes ADR-0220's client/provider selection and the
MIT-specific implementation/loading references in ADR-0224/0228. Their original
bodies remain immutable and their surviving scope/security/authority contracts
remain in force. No server deployment, credential weakening, production-cluster
operation or release/distribution acceptance is granted.
