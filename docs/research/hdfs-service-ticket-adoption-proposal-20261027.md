> **Later status — accepted policy, 2026-10-27:** The owner directly answered “接受提案，继续实施（推荐）” after the question disclosed the service-credential route, operator-maintained DataNode patch, current GSS-only behavior and unqualified ordinary-client coexistence. [ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) records that acceptance and partially supersedes ADR-0221. This snapshot's original “proposed/confirmation outstanding” wording below is retained verbatim as publication history. Acceptance grants continued staged implementation, not root dependency/application/native acceptance or real-production deployment authority; cipher/source/Connection/handoff gates and shared-client validation remain open.

# Proposed first HDFS route: service credentials and controlled DataNodes

Date: 2026-10-27. **Proposed; human confirmation outstanding.** This is the concrete asset for [Choose service-ticket credentials and patched DataNode compatibility](https://github.com/prisena/prisena/issues/786). It does not supersede an ADR, adopt a dependency, enable application HDFS or authorize a real-cluster deployment. Existing commit/push/PR/merge authorization covers publication of this proposal.

The decision is whether the first supported HDFS cohort may require an operator-deployed, tested DataNode modification and exact Kerberos service credentials inside a confined Worker. The recommendation is to select that route conditionally, qualify it first in an owned local/Docker cluster, and activate the application path only after the remaining gates pass. If the actual target cluster cannot accept server changes, select the unmodified-Hadoop requirement and return to native modern-protection feasibility research.

## What the proposed choice changes

| Boundary | Proposed first route |
| --- | --- |
| Credentials | Keep native vault-owned keytab input and explicit principal. Host owns keytab, TGT and KDC acquisition. Worker receives only a finite set of exact NN/DN service credentials, each containing secret session-key material, plus frozen source/Job authority. This replaces the intended TOKEN-only delivery rule; service credentials are not HDFS Delegation Tokens. |
| NameNode | The finite proof used ordinary NN GSSAPI with privacy and configured modern token MACs. It did not patch NameNode code. Its result does not admit arbitrary server configurations or identity mapping. |
| DataNode | Require a separately inventoried and qualified server cohort derived from Hadoop 3.5.0 and the controlled GSSAPI changes. Preserve actual mutual privacy and original readBlock token checks. Prepare production delivery separately from the finite proof JAR. |
| Application | Deliver a controlled Rust/MIT cohort with immutable configuration, per-Generation ownership, explicit endpoint/service scope, actual protection checks and complete terminal cleanup. The current process-global file-backed prototype API is not qualified for this role. |
| Operations | The operator installs and validates the server cohort. Prisena gains no cluster administration, automatic patch installation, production rollout or HDFS data-mutation authority from this choice. |

The first product goal stays native directory browsing and one Parquet file's Inspection Document, bounded live reads and read-only SQL on macOS Apple Silicon, Hadoop 3.5.0, one NameNode and ordinary replicated files. The one-DN experiment does not certify a wider DN topology. File consistency, listing/recognition and numerical source limits remain their own decisions; this choice does not select snapshot-only support or directory-as-table Query.

## Exact credential and authority boundary

The proposed flow is:

```mermaid
flowchart LR
    V[Native vault: keytab] --> H[Host: explicit KDC acquisition and TGT]
    H -->|Exact service credentials and frozen source authority| W[Confined Worker]
    W -->|GSSAPI privacy| N[NameNode]
    W -->|GSSAPI privacy and original readBlock token| D[Controlled DataNode]
```

Service credentials remain native secret material: private bounded IPC only, excluded from WebView DTOs, settings, logs, retained evidence and runtime credential persistence. No Worker keytab/TGT/KDC grant, ambient cache/profile/password resolver, silent identity substitution or automatic fallback is proposed. Credential imports and every GSS name/context/use/release path must belong to the same immutable native configuration and exact Job/Generation owner.

The set of issued services, Connection Revision, original Binding, actual validity and local authority must remain explicit. A new or renewed service-credential set belongs to a new Generation rather than silently extending an existing one. Vault lock stops later acquisition; already issued task credentials follow their frozen validity. Local revocation/retirement and releasing native owners do not establish retraction of already issued secret bytes. This proposal makes no per-ticket server-cancellation guarantee; the HDFS-token cancellation flow cannot be carried over as a Kerberos-service-ticket claim. Expiry, clock policy and failure cleanup need their own tested contract.

GSS authenticates service identity and negotiated protection. Deployment records separately bind the tested server artifact; a successful GSS context is not remote binary attestation. Original block tokens remain bearer authorization checked by the unchanged readBlock path. They do not automatically bind their owner to the GSS peer or create a cryptographic Job/path restriction. The source kernel must enforce the original local source/Job association.

## Compatibility and maintenance cost

The finite patched DN is **GSS-only on its admitted receive path**. Disabling its proof flag refuses startup; the receive path enters the fixed GSSAPI factory without per-connection DIGEST/GSS negotiation. Keeping the ordinary factory in the source is not an implemented mixed-client route. This is a source finding, not a reverse-client execution result. [Startup guard][D1] [Receive and GSS exchange][D2] [Factory][D3]

The executed stock control was the final native Rust client against a stock DN with its GSS configuration. It was not an ordinary Java client against the patched DN. Existing Hadoop-client coexistence, rolling changes and shared-cluster interoperability are unqualified. A shared production deployment needs an explicit supported-client/upgrade/rollback matrix and operator validation; the isolated proof alone cannot supply it. See the [server scope](../../spikes/hdfs-service-ticket-gss-proof/server/README.md) and [stock control](../../spikes/hdfs-service-ticket-gss-proof/runtime/evidence/stock-control.json).

Selecting this route therefore accepts server-source maintenance and a precise compatibility cohort as part of first HDFS delivery. It does not assert compatibility with every unmodified Hadoop cluster or authorize a legacy protection exception. The source/build/patch/native-library inventories and actual negotiated behavior must remain reviewable across upgrades.

## Evidence and gates before application activation

The [finite verification record](hdfs-service-ticket-gss-verification-20261027.md) establishes exact service-only cache import, confined native NN/DN GSSAPI privacy, oracle-equal block-crossing ranges and the recorded refusals. It retains the rejected first NN retry result, exact repairs and cleanup chronology. Actual context enctype20/flags318 were observed; exact production algorithm admission remains in [Define HDFS cipher admission and negotiated protection](https://github.com/prisena/prisena/issues/763), preserving the prior rejection of legacy 3DES/HMAC-MD5 and unauthenticated raw AES/CTR.

Before root dependency adoption or application activation:

1. Qualify immutable non-file-backed configuration, all ambient mechanism/credential paths, concurrent identities, actual expiry and all GSS cleanup paths. The [production audit](hdfs-service-ticket-production-seams-20261027.md) records the current gaps.
2. Complete [source authority and revision semantics](https://github.com/prisena/prisena/issues/758), then [native source bounds, revision fences and terminal drain qualification](https://github.com/prisena/prisena/issues/788). Include the selected mutation matrix, exact block/replica authority, pre-allocation limits, every retry/read-ahead and actual source/task/resource fences. Current client findings are in the [checked-reader audit](hdfs-bounded-block-vector-client-20261027.md).
3. Qualify the coherent server/client/MIT cohort, supported DN topology and required identity/protection/error cases. Wrong/missing tickets, wrong service/endpoint, inadequate protection, record order and full cancellation/drain are not all covered by the finite matrix.
4. Implement native keytab/vault, private four-lane Worker transport, Connection/discovery, Parquet Open/live reads and SQL through the [staged plan](../HDFS_IMPLEMENTATION_PLAN.md). Run real native acceptance for each backend/bridge slice. Distribution/signing remains separately evidenced.

A confirmed route would be recorded in a new ADR that explicitly supersedes the relevant delivery/cleanup clauses of [ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md), preserving its body. [ADR-0220](../decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md)'s controlled client route and existing first-scope restrictions remain. The older token-only proof task needs an explicit scope resolution rather than a fabricated pass. Cipher, source, interaction and handoff decisions stay open until resolved on their own evidence.

**Confirmation requested:** accept the first-route server/credential boundary described here and proceed through those gates, or require unmodified Hadoop compatibility. Publication of this proposed asset is not that confirmation.

[D1]: https://github.com/prisena/prisena/blob/20c2dad352e5ea7abe2b035e59d7a20821c1336e/spikes/hdfs-service-ticket-gss-proof/server/src/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L127-L129
[D2]: https://github.com/prisena/prisena/blob/20c2dad352e5ea7abe2b035e59d7a20821c1336e/spikes/hdfs-service-ticket-gss-proof/server/src/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L413-L467
[D3]: https://github.com/prisena/prisena/blob/20c2dad352e5ea7abe2b035e59d7a20821c1336e/spikes/hdfs-service-ticket-gss-proof/server/src/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java#L91-L97
