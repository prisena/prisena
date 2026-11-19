# ADR-0297: Target stock HDFS clusters and follow their protection

- **Date:** 2026-11-19
- **Status:** Accepted by the owner. Decisions only: nothing here is
  implemented, and HDFS Check, browsing, Open, Preview and SQL remain
  unavailable on `main`.
  - On 2026-11-19 the owner wrote: "HDFS的目标是普通集群，如果原生集群没加密就
    不要求额外保护" (the HDFS target is ordinary clusters; where the cluster
    itself is not encrypted, require no additional protection).
  - The detailed items below were recommended in the
    [restart plan](../research/remote-storage-restart-plan-20261119.md) and
    accepted the same day by the reply "全部按推荐" (all as recommended). The
    owner did not review them item by item and may correct any of them.
- **Scope:** HDFS product scope, authentication and protection policy,
  Kerberos credential lifetime, DataNode endpoint authority and the timing of
  source witness checks.
- **Supersedes:**
  - [ADR-0220](0220-choose-checked-native-hdfs-and-bundled-kerberos.md):
    item 4, which required Kerberos and privacy on both links and refused
    lower protection, SIMPLE authentication and privileged-port DataNodes;
    and the single-NameNode limit of item 3's first cohort.
  - [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md):
    item 5 (enctype 20 GSSAPI with auth-conf on both links) and item 6 (the
    operator-controlled server cohort and explicit GSS mappings).
  - [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md): the
    operator-installed controlled DataNode cohort, the exact NameNode and
    DataNode service-credential set, and clause 2's rule against a credential
    cache across operations.
  - [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md): the
    enctype 20 only, auth-conf only and HmacSHA256 block-token policy.
  - [ADR-0230](0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) and
    [ADR-0231](0231-maintain-controlled-java-cohorts-for-hdfs.md): retired with
    the controlled server cohort.
  - [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md):
    the mandatory DataNode endpoint-to-service mapping, the 20-only privacy
    preset and the single-NameNode limit. Its ban on defaultFS, ViewFS and
    connection-time `_HOST` derivation stays.
  - [ADR-0226](0226-validate-closed-hdfs-file-witnesses-before-publication.md):
    only the timing of witness comparison (item 10).
  - [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md):
    D-H8 and D-H14. [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md)
    and [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
    replace its other role and funding decisions.
- **Keeps:** ADR-0220's native protocol route, macOS Apple Silicon first
  cohort and single-file scope; ADR-0232's pure Rust client and controlled
  Kerberos provider;
  [ADR-0221](0221-own-hdfs-keytabs-and-delegate-job-tokens.md) clauses 1 and 2
  (native keytab input, vault ownership, explicit principal); ADR-0226's
  closed-file observed witness; ADR-0245 D-H3, D-H6, D-H7, D-H9, D-H15 and
  D-H16.

## Context

The earlier policy admitted only Kerberos enctype 20 with GSSAPI
confidentiality on both the NameNode and the DataNode leg. Stock Hadoop does
not offer GSSAPI on DataNode transfer, so that policy needed an
operator-installed DataNode derivative and a controlled Java runtime. A
finished client would still have refused every unmodified cluster.

The existing pure Rust code is close to a stock client. Its Kerberos provider
implements enctypes 17 to 20 and restricts use to 20 by policy. Its NameNode
client lacks SIMPLE authentication, the authentication-only and integrity
paths and failover. Its DataNode client speaks only the custom GSS handshake;
the request, packet, checksum and status code are independent of that
handshake. The restart plan lists these gaps with their sources.

## Decision

1. **Target.** Unmodified Apache Hadoop 3.x clusters. Prisena requires no
   server patch, controlled runtime or cluster configuration change. The first
   cohort stays macOS Apple Silicon. The acceptance fixture is Hadoop 3.5.0;
   other versions and distributions are unverified until tested.
2. **Authentication.** Follow `hadoop.security.authentication` as the NameNode
   offers it: `simple` or `kerberos`. SIMPLE sends only the configured user
   name. Kerberos uses a keytab from the Credential Vault with an explicit
   principal, TCP to the configured KDCs in order, and the same realm.
3. **Kerberos encryption types.** Admit 17, 18, 19 and 20. RC4 and DES types
   stay unsupported.
4. **NameNode protection.** Follow `hadoop.rpc.protection`: authentication,
   integrity or privacy. Select the strongest quality of protection the
   NameNode offers.
5. **DataNode protection.** Follow the cluster:
   - no SASL where security is off or the DataNode uses a privileged port;
   - block-token SASL DIGEST-MD5 at the offered quality of protection;
   - AES/CTR where the cluster negotiates it;
   - the `dfs.encrypt.data.transfer` key mode.

   A stock DataNode needs no Kerberos service credential. MD5 and 3DES are
   admitted only for this handshake and need a dependency decision at
   adoption. RC4 needs a later decision.
6. **Minimum Protection Requirement.** Each Connection states one: follow the
   cluster (default), at least integrity, or privacy required. An operation
   whose negotiated protection is below it is refused with the negotiated
   values. The client never retries an operation at a protection weaker than
   the server offered.
7. **Evidence.** Connection Check and Session provenance show the
   authentication method, service principal, ticket encryption type, NameNode
   protection, and DataNode protection and cipher. A cleartext or
   authentication-only link is visibly marked, as S3 cleartext HTTP already
   is.
8. **Credential lifetime.** A Storage Session (ADR-0298) holds the TGT and
   the NameNode service ticket in Host memory and reuses them until expiry.
   They are never persisted. Vault Lock, a new Connection Revision, session
   close and application exit clear them.
9. **DataNode endpoints.** Use the addresses the NameNode returns with block
   locations, as IP addresses or host names per Connection setting, with the
   bounded resolution of ADR-0245 D-H6. A Connection may restrict them with an
   allowlist. The explicit per-DataNode mapping becomes an optional override.
10. **Source witness.** Keep ADR-0226's witness: file ID, length,
    modification time and ordered block list. Compare it at the start and at
    the end of each reading Job. Reads in between are bound to the block ID
    and generation stamp. A mismatch ends the Job as a changed source and
    publishes nothing.
11. **NameNode high availability.** A Connection lists the NameNodes of one
    nameservice, each with an explicit endpoint and service principal. The
    client fails over on a standby reply or a connection failure. An import
    of the cluster's client configuration may fill these values in for the
    user to confirm; nothing is derived at connection time. ViewFS and
    client-side mount tables stay out of scope.
12. **Refused with a specific reason.** Erasure-coded files, encryption zones,
    symlinks and files under construction.
13. **Unchanged scope.** Native `hdfs://` RPC only. WebHDFS, HttpFS, gateways
    and whole-file download are not substitutes for range reads
    ([#752](https://github.com/prisena/prisena/issues/752)). Prisena keeps its
    own protocol Driver and stays read-only.

## Consequences

- Protection can be weaker than before wherever a cluster allows it. The
  application shows what was negotiated, and the Minimum Protection
  Requirement lets a Connection refuse it.
- The Host connects to DataNode addresses named by the NameNode. `SECURITY.md`
  records this network reach when it is implemented.
- The controlled DataNode, GSS listener and Java runtime work becomes history
  on `remote-storage-development`.
- Support is claimed only for fixture-tested combinations. Connection Check
  must name the failing step for the rest.

## Alternatives considered

- **Keep the controlled cohort.** Rejected: it excludes ordinary clusters,
  which are the owner's target.
- **WebHDFS over TLS.** Not chosen: the owner's scope keeps the native
  protocol.
- **Require privacy by default.** Rejected by the owner's decision. It stays
  available per Connection.

## Revisit when

- a real cluster needs RC4, cross-realm trust or another credential source;
- erasure-coded files or encryption zones block common use;
- another platform or a Hadoop major version enters scope.
