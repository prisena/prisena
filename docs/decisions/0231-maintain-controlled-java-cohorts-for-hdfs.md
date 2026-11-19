# ADR-0231: Maintain a controlled Java runtime and paired module overlays for HDFS

> **Retired, 2026-11-19:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md) targets unmodified Hadoop clusters, so the controlled Java runtime and its paired modules are no longer part of any planned path. This record is kept as history of the controlled-server route. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-10-27
- **Status:** Accepted conditional implementation direction through the owner's explicit acceptance of [PR #842](https://github.com/prisena/prisena/pull/842), recorded in [the owner-answer record](https://github.com/prisena/prisena/issues/839#issuecomment-6444335025). This accepts the long-term runtime/module maintenance responsibility. Shipping artifacts, startup/update machinery and complete runtime/application qualification remain unimplemented or unqualified.
- **Scope:** The operator-maintained controlled DataNode cohort of [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md) and [ADR-0230](0230-separate-legacy-and-gss-hdfs-datanode-listeners.md). Select one immutable Java-base, paired-module-overlay and Hadoop server bundle as the initial delivery and maintenance unit; select no shipping Java vendor, version or binary here.
- **Refinement:** Extend the controlled-server maintenance boundary to its Java runtime and the `java.security.jgss` / `jdk.security.jgss` overlays. Preserve [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)'s protection policy, ADR-0230's listener/lifecycle boundary and [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md)'s Host/Reader/funding contract. Earlier accepted bodies and historical evidence remain unchanged.
- **Related:** [The reviewed runtime/update proposal](../research/hdfs-controlled-jdk-runtime-direction-proposal-20261027.md), [Controlled DataNode](../HDFS_CONTROLLED_DATANODE.md), [implementation plan](../HDFS_IMPLEMENTATION_PLAN.md), [runtime-direction choice #839](https://github.com/prisena/prisena/issues/839).

## Context and tradeoff

The stock Java SASL interface does not supply all required non-exporting,
non-acquiring observations of the actual GSS context. The controlled prototype
adds a provider-owned metadata seam without returning a key or credential.
Its [exact source manifest](../../spikes/hdfs-jdk-metadata/source-changes.json),
[derivative patch](../../spikes/hdfs-jdk-metadata/controlled-source.patch) and
[compile record](../../spikes/hdfs-jdk-metadata/metadata-build-verification.json)
identify two changed module sources and their produced classes/JARs. The
[normal RFC4752 record](../../spikes/hdfs-jdk-metadata/rfc4752-positive/verification.json)
observes metadata and one confidential application record on the same genuine
contexts. That finite result establishes feasibility, not a qualified server
runtime, Hadoop integration or complete authentication.

The owner accepts maintaining the additional Java/module boundary instead of
limiting the derivative to a Hadoop classpath JAR. This avoids selecting a new
native acceptor/key-handoff boundary, but makes Java security updates, vendor
reconciliation, source delivery and ordinary-client compatibility part of the
controlled server's continuing maintenance cost.

## Decision

1. Maintain and qualify one versioned immutable bundle containing the exact Java
   base, both explicit `--patch-module` JARs, the controlled Hadoop server
   derivative and effective configuration. Deliver and switch the complete unit;
   no individually replaced overlay, wildcard/ambient module path, mixed-version
   unit or independent hot replacement is supported. A fully rebuilt JDK is a
   different delivery form requiring its own complete inventory and qualification.
2. Keep the metadata seam inside the actual owning provider. It must report
   bounded non-secret observations without exporting key material, returning
   credential/context handles or invoking acquiring delegation getters. The
   linked prototype selector, payload and hashes identify experimental evidence;
   they do not adopt those binaries or establish a permanent production API.
   Select and verify a maintained exact Java base and freeze its source/API/build
   cohort before a deliverable is adopted. Temurin17.0.18+8 is not selected as a
   shipping baseline by this decision.
3. Bind the complete unit to original source/mode/license inventories, exact
   patches, recipes/tools, runtime/module/provider/class origins, effective
   policy and scoped evidence. Maintainers own derivative releases, support,
   security updates and revocation publication; operators install the complete
   qualified unit and supply the existing explicit service configuration locally.
   Verify release provenance/signatures and the selected trust/revocation policy;
   content hashes alone do not establish distribution trust. Source/notices and
   distribution obligations remain delivery requirements, not legal clearance.
4. Before either enabled listener becomes ready, verify the exact Java, both
   overlays, API/origins, bundle trust/content and effective policy. Preserve
   transactional ordinary/GSS startup: a missing or mismatched enabled component
   fails and unwinds the enabled group. Explicitly disabled GSS is a separately
   qualified configuration, never silent recovery from enabled-GSS failure.
   These launcher/startup checks are required behavior, not implemented checks.
5. Each relevant Java/vendor/build, overlay, Hadoop, platform or effective-policy
   change creates a new complete bundle identity. Reconcile/rebuild and
   requalify the affected source, metadata, RFC4752, NN/DN/token, ordinary-client,
   resource and lifecycle gates. Security updates inherit no qualification from
   vendor or version resemblance. Switching stops admission, drains actual
   owners and restarts/verifies the whole unit. Rollback is an explicit operator
   switch to a still-valid, unrevoked, policy-compatible complete prior bundle,
   with the same obligations. If none is valid, remain unavailable; no fallback,
   guaranteed rollback or zero-downtime behavior is implied.

## Consequences and remaining qualification

The unchanged ordinary SASL classes and provider order share the changed JVM;
their actual compatibility must be demonstrated. Preserve separate stock/GSS
ports, legacy permission only on the ordinary route, immutable accepting-listener
roles, captured explicit service UGI/SPN and Prisena's actual20-only NN/DN privacy
with no fallback. Original READ_BLOCK/read-token checks, endpoint/source authority,
Connection Revision/Generation and retained-Session rules, the Host/service-only
Reader boundary and shared allocation/funding/drain obligations remain intact.

Local bundle verification is not remote build attestation. A client cannot infer
the deployed derivative from a self-reported manifest, version or successful GSS
authentication. Its own service, endpoint, source and message checks remain
independent. This grants no key export, JNI/native credential handoff, second
ambient login or production cluster administration.

This decision permits the next reviewed implementation/qualification work under
the existing delegation. It implements no bundler, installer, signing/update
service, startup verifier or rollback mechanism. Complete source/vendor/build/
license/loading closure, all required credential/protection roles and expiry,
actual DataNode/ordinary coexistence, allocation/funding/retirement, Host/Reader/
source and native application/delivery gates remain required. The preserved
stopped abnormal validation stays stopped and unqualified; normal positives do
not replace or retry it. No application HDFS capability, root dependency adoption
or production deployment follows. The application's current remote path remains S3.

## Alternatives and revisit conditions

Keeping stock Java while adding a scoped MIT server acceptor would introduce a
separate Java/native credential, captured-service-key and lifetime boundary; it
is not selected or an automatic fallback. Relaxing protection evidence or using
secret-bearing session-key inquiries is not selected. Retaining the seam only
as a prototype avoids runtime maintenance but does not supply the chosen
DataNode integration path.

Revisit through a new decision if the maintained Java/paired-overlay model cannot
meet update, distribution, compatibility or qualification obligations, or if a
different provider/native key boundary, delivery form or protection policy is
needed. Future records must preserve this body and the earlier accepted records;
routine exact-cohort implementation and verification continue in their owning
guides and reviewed changes.
