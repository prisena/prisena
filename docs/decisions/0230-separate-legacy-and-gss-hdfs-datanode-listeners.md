# ADR-0230: Separate ordinary and GSS HDFS DataNode listeners

> **Retired, 2026-11-19:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md) targets unmodified Hadoop clusters, so the separate GSS DataNode listener is no longer part of any planned path. This record is kept as history of the controlled-server route. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-10-27
- **Status:** Accepted policy through the owner's direct answer “允许独立双端口，旧算法仅限普通客户端（推荐）”, recorded in [the owner-answer record](https://github.com/prisena/prisena/issues/824#issuecomment-6435824727). This accepts the separate listener and ordinary-path legacy exception. The READ_BLOCK-only GSS operation boundary, immutable receiver and shared-resource/lifecycle details below are implementation choices under standing owner delegation, not additional literal human answers. No dual-listener implementation or coexistence/native acceptance is supplied by this record.
- **Scope:** The operator-maintained controlled Hadoop3.5.0 DataNode cohort of [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md), with an ordinary stock transfer endpoint and a separate Prisena GSS-only native transfer endpoint on the same DataNode/storage. [Controlled DataNode](../HDFS_CONTROLLED_DATANODE.md) owns the selected server contract and qualification requirements.
- **Refinement:** Resolve ADR-0224's open shared-client policy by allowing legacy algorithms only on the ordinary stock endpoint. Preserve every Prisena algorithm/protection/fatal/no-fallback requirement in [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md). Use [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md)'s explicit advertised-to-connect/SPN mapping and preserve [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md)'s credential/Reader/funding boundary. Earlier bodies and historical evidence remain unchanged.
- **Related:** [Choose ordinary-client coexistence for controlled DataNodes](https://github.com/prisena/prisena/issues/824), [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826), [integration handoff](https://github.com/prisena/prisena/issues/760), [source qualification](https://github.com/prisena/prisena/issues/788), [scoped GSS qualification](https://github.com/prisena/prisena/issues/804), [the preceding source analysis](../research/hdfs-datanode-coexistence-analysis-20261027.md).

## Context and choice

The historical controlled proof replaces the admitted receive path with GSSAPI
and does not implement ordinary-client coexistence. Keeping a stock factory in
its source cannot select it for ordinary traffic. The executed stock control
was Prisena's Rust client against a stock server, not an ordinary Java client
against the patched server. First-message inference or trial-and-fallback would
add an unqualified protocol selector and weaken endpoint policy. The owner
instead accepts another operator-configured listener and an explicitly scoped
legacy path, at the cost of a larger server lifecycle and compatibility cohort.

1. Preserve the DataNode's existing stock transfer listener, advertised endpoint,
   ordinary wire/authentication/operation behavior and storage identity. Add a
   distinct independently bound native TCP listener for Prisena on the same
   DataNode/storage. Do not register another DataNode, change NameNode transfer
   advertisement or reuse the stock privileged secure socket for the new role.
   Ordinary Hadoop participants may use their qualified upstream legacy path;
   this permission belongs to that listener role, never to a principal wherever
   it connects. No arbitrary Hadoop release/provider/configuration is certified.
2. Fix the role and immutable receiver policy from the listener that accepted
   each connection. Preserve stock SASL classes/configuration for the ordinary
   route and use distinct controlled GSS classes for Prisena. No frame-shape,
   peer hint, source address, requested mechanism, global mechanism/provider
   switch, failure or retry may select another role. Prisena still requires
   standard GSSAPI, enctype20, actual NN and DN auth-conf, exact configured
   principals and unchanged block-token verification; no TOKEN/DIGEST/SIMPLE,
   raw cipher, trusted/privileged bypass, proxy or stock fallback is admitted.
3. Prisena's existing explicit mapping associates each exact NN-advertised stock
   endpoint with its permitted GSS connect endpoint and complete SPN. Freeze
   Host-resolved numeric endpoints/services under the existing Generation and
   source authority. No autodiscovery, advertised-port arithmetic, peer-provided
   capability hint, `_HOST` derivation or alternate-service expansion is added.
   A stale/wrong/stock mapping fails. Access edits use the existing new Connection
   Revision/Generation rules and cannot retarget a retained Session.
4. Capture the existing explicit DataNode login UGI at GSS listener initialization,
   verify its actual principal equals the configured complete SPN, and retain
   that immutable identity for GSS handling. Do not introduce a second ambient
   login, per-peer global-login lookup, global UGI/provider/JAAS/configuration
   rewrite or extra credential-renewal worker. Listener separation is dispatch
   and policy isolation: it proves neither a distinct service key, cryptographic
   port binding nor the identity of the patched binary.
5. The GSS role admits READ_BLOCK only. Check every decoded operation, including
   connection reuse, before operation metrics/timing and `processOp` or any body
   handler. Preserve the stock role's existing operations, READ-token checks,
   storage, BlockSender and checksum behavior. GSS authentication never replaces
   the original block-token authorization or the client's local source binding.
6. Use one DataNode-owned combined admission, throttler and peer-lifetime owner
   across stock TCP, GSS TCP and existing domain traffic. Reserve before worker/
   handshake creation, retain each lease until actual worker retirement, and
   release it exactly once. Share reconfiguration/outgoing-transfer references;
   another listener must not double any allowance. Listener-local close/map
   cleanup must never reset DataNode-global counters or fabricate account zero.
   Finite GSS framing/round/aggregate-byte/deadline and subset limits are required
   before allocation/dispatch. Independently preflight a logical READ_BLOCK
   request spanning protected records before materialization/handler allocation;
   a record cap alone is insufficient. Exact settings, coherent values and actual
   provider record compatibility remain a pre-implementation source/artifact-
   cohort freeze requirement, not inherited fixture constants.
7. Bind and initialize enabled roles under one transactional startup owner. Both
   must become ready or startup fails and unwinds every owned partial resource;
   no silent ordinary-only downgrade. Stop admission on every role, close/wake
   peers, retire handshakes/transfers and join both acceptors and actual workers
   before clean shutdown. Include bind/init/start failure, restart/OOB and
   reconfiguration paths. A timeout, interrupted thread, empty map, counter zero
   or swallowed close error is not proof of drain.

## Consequences and required qualification

Listener roles do not attest client software. Prisena's no-legacy guarantee
remains enforced by its strict client and qualified Reader endpoint authority;
the ordinary port does not identify which binary connected.

The old GSS-only proof and its exact source/patch evidence remain historical.
Create a separately inventoried derivative with original notices/licenses,
complete touched/new Java and loaded-class/JAR identities, exact patch and the
pinned Hadoop/JDK/provider/client/config cohort. Merely creating another
DataXceiverServer would duplicate throttlers, inherit non-atomic admission and
make its global counter resets unsafe; the implementation must replace that
resource model while preserving ordinary wire/operation behavior. The owning
guide records these source findings and the exact remaining freeze points.

Require real unmodified ordinary Java client reads against the new server,
ordinary write/close/readback only in an explicitly owned disposable fixture,
and Prisena's separate exact20-only NN/GSS-port privacy/read-token path, all
against independent byte/range oracles. Qualify simultaneous roles, endpoint/
operation isolation, exact combined/subset pressure, construction/start failure,
busy second bind, captured-SPN mismatch, enabled/disabled restart and actual
both-listener/worker retirement without double release or fake counters. Shared
multi-DN pipelines, replication/reconstruction, mixed server states and rollout/
rollback require their own positive cohorts; a one-DN result supplies none.
Prisena remains read-only. This grants no production-cluster administration,
automatic patch installation or production data writes.

All coherent modern-crypto, source/mutation/drain/funding, credential/Host/Reader,
exact ABI/loading/dependency/artifact/license, native Parquet/Preview/SQL and
packaging/rollout gates remain independently required. The platform-stopped
abnormal SASL validation stays stopped and unqualified; this policy is not
permission to retry it or substitute unrelated positives for it. No current
application HDFS capability, root dependency or shared-deployment claim follows.

Revisit through a new decision for a mixed single listener, different role
selector, Prisena legacy/fallback, changed identity/key boundary, wider operation
set or supported server cohort. Routine configuration-key names, port choices,
finite-limit values and source/class placement are frozen and reviewed in the
implementation task rather than invented as deployed settings here.
