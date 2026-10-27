**Accepted direction on2026-10-27.** The owner directly answered “接受受控 Java 组合路线，继续实施（推荐）” in [the recorded answer](https://github.com/prisena/prisena/issues/839#issuecomment-6444335025). [ADR-0231](../decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md) records the conditional runtime/module maintenance policy. No shipping JDK/version or application activation is selected, and no qualification gate is waived. The complete published proposal below is preserved verbatim as review history; its then-pending statements describe that proposal revision. Current implementation/evidence belongs to [Controlled DataNode](../HDFS_CONTROLLED_DATANODE.md) and the [implementation plan](../HDFS_IMPLEMENTATION_PLAN.md).

# Proposed controlled-JDK direction and update model

2026-10-27. **Proposed; awaiting the owner's runtime-direction choice.** The
packaging, startup and update requirements below are designs, not implemented
installers or qualified delivery artifacts. This selects no shipping JDK,
activates no application capability and authorizes no production deployment.

## Decision to make

Accept the non-exporting metadata seam as the conditional direction for actual
controlled DataNode integration, with the operator maintaining one qualified
Java runtime and two controlled module overlays alongside the already accepted
DataNode changes. The proposed initial delivery form is a versioned, immutable
server bundle containing the exact Java base and both `--patch-module` JARs;
ordinary classpath installation cannot provide this API. A fully rebuilt JDK
would be a separately inventoried and qualified delivery form, not an equivalent
interchangeable binary.

Only the additional long-term runtime/module maintenance boundary needs this
choice. General implementation, local/Docker fixtures, commits/pushes/PRs/merges
after checks, configuration delegation and separate ordinary/GSS ports are
already authorized.

The owner answered **“允许受控 JDK 有限原型（推荐）”** in
[Choose a runtime boundary for strict DataNode GSS metadata](https://github.com/prisena/prisena/issues/830#issuecomment-6438634403).
That question expressly limited the permission to a prototype and excluded
application adoption and full authentication acceptance. The original
[provider comparison](hdfs-gss-provider-options-20261027.md#reviewable-next-action-and-later-evidence)
requires an exact proposed API/module manifest, a distributable update model
and one normal RFC4752 positive proof. This proposal supplies the maintenance
model; the linked exact manifests and normal proof supply the other review
surfaces. Successful finite proof alone cannot adopt an operator-supported JDK.
[Choose controlled JDK runtime direction for DataNode integration](https://github.com/prisena/prisena/issues/839)
records this still-open human choice.

## Completed finite result

[Verify controlled JDK metadata on real GSS contexts](https://github.com/prisena/prisena/pull/838)
records genuine metadata/fresh-array and confidential-message GREEN after the
original healthy-context `UNAVAILABLE` RED. It remains GSS-only evidence. The
[normal RFC4752 follow-up](../../spikes/hdfs-jdk-metadata/rfc4752-positive/README.md)
now completes the original proposal's separate normal offer/selection and
confidential application-record item:

- The retained acceptor reports `[1,1,1,20,32,1,62,62,0]` before layer negotiation,
  after it and after the application message: actual enctype20,32-byte key,
  observed role1, required effective services and no already-held delegated
  credential. Earlier independent-array checks remain separately recorded.
- The actual final empty GSS adapter response precedes an integrity-only server
  offer `04 01 00 00` and selection `04 00 80 00`, permitting only auth-conf with
  server/client receive maxima65536/32768. Selection has no authzid; explicit
  default self-authorization is checked against the actual principal.
- Two44-byte control tokens have actual privacy=false/QOP0/clear supplementary
  results. Actual directional wrap-size limits and peer protected-token maxima
  govern one32-byte confidential message,104-byte token and108-byte
  length-prefixed RFC4422 record, with privacy=true/QOP0/clear supplementary
  results on the same contexts.
- Source22/core14, modules/classes/tools and actual PID-owned loopback sockets
  match. All eight child PIDs exited0 and were waited; private state removal and
  owned Docker wait/remove/explicit absence are recorded after those waits.

The [protocol verification](../../spikes/hdfs-jdk-metadata/rfc4752-positive/verification.json)
binds exact source/cohort/consumer/controller/receipt hashes. Independent
fixed-head reviews checked source/evidence consistency, including the same-
context, metadata-only/no-extra-acquisition seam. The narrow inquiry reads only
provider-owned state; its borrowed key array is used for length and never copied
or returned. This source property does not qualify all provider/default/native
paths. The real proof observed one protection-key role only. This is manually
driven normal RFC4752 mechanism evidence, not stock SASL success-PDU handling,
Hadoop receiver/NN/DN, ordinary-client coexistence, complete authentication,
expiry, funding, native app or distribution acceptance.

## Exact proposed API and two-module manifest

The experimental selector is
`InquireType.PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1` through the existing
`ExtendedGSSContext.inquireSecContext` bridge on the actual retained acceptor.
Its fresh caller-owned `int[9]` contains, in order: schema1, GSS-established
phase1, acceptor side1, actual selected protection-key enctype, actual key byte
length, actual key role0/1/2, directly stored flag subset, non-acquiring effective
flag subset and already-held delegated-credential presence0/1. This phase is not
SASL-ready. Strict consumers validate all fields/coherence,20/32, required
services and absent delegation; actual names/OID, protocol phase and each
message's protection remain separate checks on that same context. Stored flags
are observations, not an extra original request-checksum equality policy.

The exact [source manifest](../../spikes/hdfs-jdk-metadata/source-changes.json),
[patch](../../spikes/hdfs-jdk-metadata/controlled-source.patch) and
[build verification](../../spikes/hdfs-jdk-metadata/metadata-build-verification.json)
are the canonical finite manifest. They retain original sources/notices and every
produced class/JAR hash. OpenJDK17u source commit
`20a272cada273ceeec432dc027ddb62a93304143` is the experimental source identity;
it does not prove a complete vendor runtime source/build match.

| Finite manifest entry | Exact identity / change |
| --- | --- |
| `java.security.jgss` | `sun/security/jgss/krb5/Krb5Context.java`: one31-line case; modified source SHA-256 `3956f1e6b2951d8673196a706da9336ad900465c3e89c2d97dc85bc99bb78811`. Existing original bytes are retained. Five produced classes: outer changes, four nested classes remain byte-identical to the control. |
| `jdk.security.jgss` | `com/sun/security/jgss/InquireType.java`: append selector/docs without changing existing ordinals; modified source SHA-256 `04ff6267c6c90e1a485647ccab77bf2e71d0d85da210f4e45557ee94a764ebfb`. One produced enum class. |
| Exact derivative patch | SHA-256 `3bcb8fee10eb71313ad431fc8c29117ff7a6fc9de12afec7ad0bd896eee78135`. No module-info/exports/opens, provider order, ordinary SASL/factory, key selection, login/acquisition or wrap/unwrap path changes. |
| Experimental `java.security.jgss` overlay JAR | SHA-256 `13863b7f1a987c3c1972c1e9f094eb223b85bd450136728435621d61c20578ee`; exact five classes plus manifest. |
| Experimental `jdk.security.jgss` overlay JAR | SHA-256 `fadf2c1bcf2cb2e033abd76d0d1d4a4f5ab336b581dfbe61686e170b34a57a85`; exact enum class plus manifest. |

The case preserves existing `NO_CONTEXT` checks and refuses unsupported side or
incoherent/unavailable key/helper/role metadata with `UNAVAILABLE`. It returns no
key bytes, credential, context handle or helper alias; it calls no acquiring
getter, delegation probe, login or reflective private access. The retained
source-bound API review is independent of the observed metadata values. Exclusive
context ownership is required; concurrent disposal is not qualified by this
fixture. Original notices and current warning/diagnostic baseline remain exact,
not a blanket warning exception for another build.

These hashes identify experimental inputs/results, **not delivery artifacts**.
The cached Temurin17.0.18+8 experiment is not a recommended shipping baseline.
Actual integration must select and verify a maintained exact base, reconcile
complete original/vendor/build differences and regenerate/qualify the derivative.
No newer release or arbitrary same-version runtime is presumed supported.

## Distributable server bundle and responsibilities

A bundle is one qualification and maintenance unit. Proposed release metadata
must bind all rows below; missing data cannot be filled with a version string or
this experiment's hashes. Content hashes identify bytes; independently verified
release provenance/signatures and a maintained trust/revocation policy establish
distribution trust. The actual signing identity and distribution channel must be
selected and verified before any deliverable is adopted.

| Bound bundle content | Proposed requirement |
| --- | --- |
| Exact Java base | Vendor/version/build, OS/architecture, verified release origin, actual runtime/release/module image and complete source/vendor/build reconciliation and required loading closure. |
| Two module overlays | Exact original source/mode/license inventory, derivative patch, build recipes/tools and every output class/JAR. Deliver both overlays with fixed module/path assignments; no wildcard, ambient module path or individually replaceable overlay. |
| Hadoop server | Exact Hadoop3.5.0 source and complete new/modified DataNode participant/receiver classes, JAR/dependency closure and effective configuration schema. NN, ordinary client and Rust/MIT cohorts are recorded separately. |
| Effective policy | Distinct ordinary/GSS endpoint roles, captured explicit SPN/UGI, admitted endpoint mapping,20-only GSS/privacy, READ_BLOCK/original block-token checks, coherent finite shared limits/timeouts and lifecycle. No keytab/ticket/key or raw credential log in the bundle/manifest. |
| Evidence and maintenance | Exact test source/input/result identities, qualified platform/topology and scope, ordinary coexistence, remaining gates, source/notices delivery, update/revocation status and any still-valid previous complete bundle. |

Project maintainers would own the derivative source, recipes, precise release
manifest, support scope, verification results and update/revocation publication.
Operators would install and run the entire qualified bundle and supply the
already approved explicit service configuration/credentials locally. No bundler,
installer, signing system or update service is implemented by this proposal.
Original notices are retained; source-offer and distribution obligations for the
actual selected artifact composition must be reviewed before delivery. This is
not legal clearance or a new repository license.

The proposed launcher uses the bundle's exact Java and exactly the two explicit
`--patch-module` assignments. It verifies bundle trust/content, runtime/module/
provider/class origins and effective configuration before either enabled role
becomes ready. It must preserve the transactional stock/GSS startup contract:
missing/mismatched origin, API or enabled policy fails the enabled group, rather
than silently continuing stock-only. Explicitly disabled GSS is a separate
configuration with its own qualification; it is not enabled-GSS failure recovery.
Existing stock SASL classes/provider order stay unchanged, but their compatibility
inside the changed JVM still requires actual ordinary traffic evidence.

These are operator-local checks, not remote build attestation. A client cannot
prove a server binary from a self-reported manifest/hash/version or successful
GSS authentication. Prisena must independently enforce its exact service/source/
endpoint authority and actual20-only dual-link privacy/message policy. No remote
version-string trust bypass is proposed.

## Upgrade, security update and rollback model

1. Each JDK/vendor/build, overlay, Hadoop patch, OS/architecture or effective
   configuration change creates a new complete bundle identity. Reconcile and
   inventory original source, notices, vendor build and loaded closure, review
   the non-exporting/no-extra-acquisition seam, and rebuild exact artifacts.
   This experiment's138-warning baseline cannot admit new diagnostics elsewhere.
2. Requalify original controls, metadata and normal RFC4752 evidence, actual
   NN/DN token-protected reads, simultaneous ordinary-client coexistence and all
   resource/lifecycle/compatibility gates affected by the change. Publish exact
   evidence and unresolved gates; successful compilation is insufficient for a
   distributable or application-qualified bundle. Stopped validation remains
   stopped and cannot be counted as covered by a normal test.
3. Operator switching stops admission and drains the actual owners under the
   accepted lifecycle, then restarts and verifies the entire new bundle. Mixed
   Java/overlay/Hadoop versions and independent hot replacement are unsupported.
   Credentials/SPNs are not implicitly replaced or downgraded. Any endpoint or
   service-authority change preserves Connection Revision/Generation and retained
   Session rules; retained Sessions are not redirected to a new authority.
4. On failure, report an unavailable/failed enabled group. Rollback is an explicit
   operator action to an entire still-valid, unrevoked qualified prior bundle,
   with the same drain/restart/verification obligations. Revoked or policy-
   incompatible versions cannot be rollback targets. If none is valid, remain
   unavailable; ordinary ports, old algorithms and unqualified runtimes are not
   Prisena recovery routes. No guaranteed rollback or zero-downtime claim is made.

A security update does not inherit qualification merely because it is from the
same vendor. The maintained support record must identify the last qualified
bundle and whether it remains acceptable; a revoked old bundle does not become
acceptable while waiting for its replacement. Multi-DN mixed/rolling upgrades,
other versions and architectures need their own qualified matrix. No production
upgrade, rollback, automatic cluster patch or administration is authorized here.

## Conditions after a direction choice

All existing policy survives: native `hdfs://`, actual20-only NN/DN privacy and
no fallback; legacy permission belongs only to the separate ordinary-client
endpoint. Original READ token checks, source/operation authority and the
Host/service-only Reader/Format Worker split remain required.

| Still-open gate | Required work/evidence |
| --- | --- |
| Exact maintained runtime and delivery | Fill and verify the full proposed bundle against a maintained base; qualify startup/origins, complete source/vendor/build/license/loading closure, trust, source delivery, update and rollback behavior. No experimental runtime is adopted by choosing the direction. |
| Actual DataNode and ordinary coexistence | Implement real separate receiver/participant and stock/GSS startup/resources; real NN/DN context/message/token reads and ordinary-client read/write/readback on the same owned disposable dual-port fixture. The normal RFC fixture does not supply Hadoop success-PDU or listener evidence. |
| Full identity/resource qualification | Credential/default/provider/native closure, all required role/enctype/expiry checks, allocation/shared funding, cancellation and actual drain/reap gates. Preserved stopped abnormal validation stays stopped and unqualified; this proof neither retries nor replaces it. |
| Host/Reader/source/native product | Vault/Host acquisition, confined service-only Reader supply, revision/range/retry/final fences and actual accounting; actual macOS directory browse and single-Parquet Open/Preview/detail/bytes/read-only SQL, then delivery gates. The current remote app path remains S3. |

Acceptance selects this next conditional implementation route and its maintenance
responsibility. It waives no gate, selects no particular distribution/version,
activates no application HDFS and grants no production deployment/data changes.
The original normal protocol and proposal requirements are now concrete for
this choice; actual integration and the listed gates follow only an accepted
direction.

If the owner declines, retain the finite prototype and defer controlled-JDK
DataNode wiring. An unchanged-JDK MIT server bridge remains a separate unresolved
captured-service-identity/key-handoff and native-lifetime boundary, with no
automatic fallback or implicit key export/second login approval.
