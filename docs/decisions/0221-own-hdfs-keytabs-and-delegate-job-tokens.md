> **Partially superseded — 2026-10-27:** The owner accepted [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md) through a direct live reply after review of the service-credential/controlled-DataNode proposal. ADR-0224 replaces clauses 3–6, clause 9's HDFS-token server-cancellation route and the token-only proof requirement with Host-acquired exact service credentials and explicit local retirement/issuer expiry. Clauses 1–2 and original Binding, non-refreshing Generation, lock/revocation and retained-evidence constraints survive. Application/dependency/native acceptance and exact cipher/source/Connection/handoff decisions remain gated. The entire prior canonical file follows byte for byte; its TOKEN-only statements describe the earlier policy.

**ADR-0221: Canonical HDFS record identity**

> **Identity correction — 2026-10-26.** This accepted HDFS record was first
> written under provisional ADR-0213. Published main already assigned that
> number to another decision. ADR-0221 is the canonical identity; the complete
> originally accepted record below is preserved byte for byte, including its
> provisional heading and links. This correction changes no accepted policy.
> The companion HDFS record is [ADR-0220](0220-choose-checked-native-hdfs-and-bundled-kerberos.md).
> Current implementation and proof status belong to the owning guides and
> [HDFS decision map](https://github.com/prisena/prisena/issues/752).

Original accepted body SHA-256: `7b7f2411a2b52b36080bff089f751f51ad3ae42e09b2a04a0fdaaee95370d1c2`.

---

# ADR-0213: Own HDFS keytabs in the vault and delegate per-Job tokens

- **Date:** 2026-10-26
- **Status:** Accepted by the owner on 2026-10-26 for credential-source and delegation policy only. The owner selected native keytab import into the vault and Host-acquired HDFS tokens for token-only Workers, after disclosure of server-controlled validity, authentication-state operations and best-effort cancellation. Implementation and adoption remain gated.
- **Scope:** The first native HDFS cohort of [ADR-0210](0210-choose-checked-native-hdfs-and-bundled-kerberos.md). Existing S3 behavior, vault protection/storage policy and source pins remain unchanged.
- **Related:** [Credential decision](https://github.com/prisena/prisena/issues/757), [cipher decision](https://github.com/prisena/prisena/issues/763), [required token-only proof](https://github.com/prisena/prisena/issues/769); ADR-0152/0167/0210.

## Context

The current vault/authority resolvers and Worker credential protocol understand
AWS static credentials and anonymous access. A bounded opaque vault payload is
not implemented keytab support, and the published HDFS client does not expose
the required explicit in-memory token/identity handoff. The earlier successful
keytab/cache diagnostic did not prove this architecture.

The chosen route keeps long-term Kerberos keys and KDC acquisition in the Host.
The Worker uses HDFS delegation and block tokens under its existing source
authority. This reduces the Worker's credential surface but requires checked
token-only APIs, actual protection enforcement and a complete cleanup owner.

## Source, import and identity

1. The first credential entry is **native keytab import into Credential Vault**.
   Store an owned copy as a strict versioned/tagged secret kind under
   `vaultStatic`; retain AWS envelope compatibility and reject type mismatches.
   Native input bounds and the serialized envelope must fit the existing vault
   limits (64 KiB payload, 2 KiB metadata); this record does not increase them
   or change SQLCipher/rusqlite pins or physical vault format. Keytab bytes do
   not enter settings, portable export, WebView state/DTOs or diagnostics.
2. Bind one explicitly configured principal to the exact Connection Revision
   and Credential Binding. Verify that it is present and use it explicitly;
   another entry, first/default principal or different credential source is
   never a fallback. A multi-principal file does not authorize the other
   principals. Its original location is only an import input; later file edits
   do not change the saved credential. Explicit replacement creates a new
   Binding/Revision using current OCC, staging, compensation and deferred vault
   cleanup. External FILE/KCM/OS cache login and password login are outside the
   first source scope. Bounded principal/realm/KDC/NameNode settings are
   non-secret configuration, distinct from the key material.

## Host acquisition and frozen delivery

3. Each reading Job, and each Host discovery/check Access Lease operation,
   resolves fresh authorization from its **original Binding**. The Host owns
   bounded native MEMORY keytab/TGT/context state and explicit approved
   KDC/NameNode configuration; there is no Session token or cross-operation
   credential cache. Restore alone triggers no login/network activity. No
   global environment or system/user Kerberos configuration is changed or
   implicitly consulted. This Host path remains engine-free and grants no
   DataNode file-reading role.
4. The Host authenticates strongly to the selected NameNode, mints a token and
   performs one bounded **pre-Generation renew** to obtain its actual current
   expiry. These are explicit authentication-state operations; Hadoop treats
   mint/renew/cancel as WRITE-category/SafeMode-sensitive operations. They grant
   no data-file mutation or cluster-administration authority. Disable needless
   GSS credential-forwarding/delegation flags and request no TGT forwarding to
   NameNode; successful authentication does not authorize delegation of the
   Host TGT. Long-term keytab and TGT material never enters the Worker.
5. Establish cleanup ownership immediately when a returned token is known,
   including if renewal, correlation checks or supply later fails. Lost mint
   responses may leave unknown server tokens; lost renew responses give no
   known expiry. Refuse delivery in either uncertain case. Validate bounded,
   fallibly parsed token/identifier shape, exact kind/service and the explicitly
   verified principal-to-owner mapping. `maxDate`, server defaults and keytab
   longevity are not the token's current expiry. Validate the actual returned
   expiry against its maximum, conservative clock/skew and safety allowance,
   acquisition deadline and sufficient remaining life before freezing it.
   Local monotonic deadlines do not remove Host/NameNode wall-clock skew or
   promise availability until expiry; anomalous/unknown timing fails closed.
6. Supply **only typed bounded token material and its frozen validity** through
   private native IPC, correlated to original Binding/Connection Revision,
   source, Job, Worker epoch, Generation and current readiness request. The
   Worker uses explicit NameNode TOKEN and DataNode block-token authentication.
   It performs no default GSS identity probe, Kerberos/keytab/TGT acquisition,
   KDC access or MIT credential import, and has no KERBEROS/SIMPLE fallback or
   authentication-file grant. Preserve its empty environment and Seatbelt.
   Every connection/retry/reuse path must enforce actual dual privacy and the
   still-pending cipher policy. A token does not replace Delegated Source
   Authority, path containment, Target Revision or read/accounting fences.

## Expiry, lock, retirement and residual authority

7. A supplied Generation is **non-refreshing**. Its finite local validity is
   bounded by validated server validity and the frozen operation policy; Job
   execution cannot renew or silently replace it. Gate later cache lookups,
   requests and retries on expiry. Already-dispatched requests retain the
   existing completion rules; expiry alone does not retroactively cancel them.
   Cancellation, owner release and Connection revocation still reject late
   results. Credential failure preserves retained evidence; a later explicit
   operation can acquire a new Generation from the original still-live Binding.
8. Preserve vault semantics: lock/reset stops later vault acquisition, without
   recalling material already obtained by an admitted operation or canceling
   its work. Pending resolution/supply still revalidates cancellation,
   revocation and exact request correlation; abandoned operations publish no
   token. A Connection edit never moves an old Session to a new Binding. TGT,
   runtime token, MEMORY cache and Generation are not persisted in vault,
   settings, exports or restart recovery. Vault keytab tombstones and runtime
   token cleanup are different obligations.
9. Stop and drain actual work, connections, tasks and aliases before bounded
   **best-effort server cancellation**. Cleanup retains only the minimum token
   and original endpoint/identity context, may attempt token-authenticated
   cancel, and grants no restored user-read authority. It must not unlock the
   vault, reacquire keytab/TGT, switch Connection or extend the Generation.
   Cancel failures, expired-token authentication, SafeMode and uncertain
   transport outcomes are recorded truthfully; release local state when its
   bounded cleanup ends. A crash or unknown orphan can leave remote material
   valid until server expiry. Cancel does not retract existing authenticated
   channels, block tokens or in-flight bytes, and local destruction is not
   proof of cryptographic erasure or remote cancellation.

HDFS controls actual token validity; its protocol offers no per-request TTL.
Default renewal interval is 24 hours and maximum lifetime seven days in Hadoop
3.5.0. A per-Job association and shorter local deadline do not cryptographically
limit the token to that Job/path or shorten server validity. This policy accepts
the disclosed best-effort-cleanup/server-expiry residual; it makes no
crash-surviving immediate-revocation or few-minute lifetime claim.

## Required proof and remaining decisions

The [token-only Host/Worker proof](https://github.com/prisena/prisena/issues/769)
must exercise actual bounded native/vault inputs, memory-only Host acquisition
without TGT forwarding, native mint/renew/cancel and exact expiry, isolated
token-only Worker reads, two identities, false/malformed/stale material,
oversize admission, SafeMode, time anomalies, lost responses, late supply,
lock/revocation, all-stage cancellation/drain and cleanup failures. Identify
every checked source/patch/MIT/build artifact; distinguish a finite fixture from
production constructor/accounting or application acceptance. A failed proof
returns to the relevant policy decision; no automatic service-ticket, keytab,
default-cache or WebHDFS substitute is permitted.

Acquisition, IPC, clock/remaining-life, read and cleanup bounds must be explicit
and tested before activation. Root dependency selection, exact secret/private
protocol changes, negotiated algorithms, source revisions/budgets, native
Open/Preview/SQL, final bundle and distribution remain gated by the map. No
credential was imported or service started while recording this policy.
ADR-0152 storage/protection and ADR-0210 route bodies remain unchanged; this
record supplies the HDFS credential policy they did not implement.

## Primary evidence

- [Hadoop native token protocol](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/proto/Security.proto#L52)
- [NameNode strong-auth and SafeMode checks](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java)
- [Server expiry and cancel authorization](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/token/delegation/AbstractDelegationTokenSecretManager.java)
- [Hadoop 3.5.0 token defaults](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/resources/hdfs-default.xml)
- [Candidate GSS delegation flags](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/gssapi.rs#L455)
- [Candidate token parsing/selection](https://github.com/Kimahriman/hdfs-native/blob/52be0dc397e50396c681e7836a9f14d0bfd22e38/rust/src/security/user.rs#L356)
