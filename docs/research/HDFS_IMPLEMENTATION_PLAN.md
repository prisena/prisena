# Native HDFS implementation and verification plan

> **Superseded plan, 2026-11-19.** The [restart plan](remote-storage-restart-plan-20261119.md) replaces Stages A to I under [ADR-0297](../decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md), [ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md) and [ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md). This document is history.

> Historical record of `remote-storage-development`. [ADR-0293](../decisions/0293-maintain-local-filesystem-on-main.md) sets the current source scope.


> Owner direction,2026-10-28: explore a pure-Rust Prisena client and authentication
> backend; Docker may retain Hadoop and the existing server patches. Work proceeds
> in a separate worktree. The [pure-Rust feasibility report](hdfs-pure-rust-client-feasibility-20261028.md)
> and [research ticket](https://github.com/prisena/prisena/issues/850) own this
> experiment. Its [normal Docker integration](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md)
> now passes pure Rust keytab AS/TGS, native NN/DN privacy and whole/range reads.
> This finite Linux cohort supplies no root dependency or application adoption. Earlier accepted decisions
> and finite evidence below remain historical facts; new client qualification
> does not inherit them automatically.

This is a working execution plan for [Plan native HDFS browsing, Parquet inspection and SQL with Kerberos](https://github.com/prisena/prisena/issues/752). It distinguishes accepted scope, finite observations, open decisions and future implementation. It is not an adopted source, credential, cipher or wire contract. Every implementation stage below is unfinished until its own evidence is recorded. Commit, push, PR creation and merge after relevant checks are owner-authorized; individual source/security decisions remain with their named tickets.

On 2026-10-29 the owner explicitly requested formal integration of all completed
source increments. The [formal integration record](hdfs-foundation-formal-integration-20261029.md)
records all ten source PRs merged into main at `ce4297de`, their inspected heads,
checks and the source-bound native local Parquet/SQL regression.
This authorization supersedes earlier instructions to retain these completed
increments as Draft PRs. Native credential acceptance and application HDFS
activation remain separate, unfinished gates; their historical records stay
unchanged.

The later [checked Host/provider cohort](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-pure-rust-client/checked-host/VERIFICATION.md)
passes actual externally owned pure Rust AS/TGS and native NN/DN reads using the
complete controlled source. The retained first failures identified an inner
KDC-reply tag compatibility issue; the final normal run and all owned cleanup
pass. Root selection of that unchanged provider and the strict-keytab auth leaf
is implemented; it does not inherit that earlier runtime evidence. Native
acquisition/Reader and Parquet app operations remain subsequent increments.

The [settings increment](hdfs-settings-migration-verification-20261028.md)
now implements and verifies local V6 / portable V5 protocol-qualified settings,
legacy S3 migration and native persisted display/restart. HDFS access remains
disabled. The following input increment implements inline HDFS configuration
and literal-path editors, stale-draft refusal, owner-window principal/keytab
selection and a distinct bounded vault envelope. Native credential interaction
acceptance is still required. The [partial native input record](hdfs-native-keytab-editor-verification-20261028.md)
binds passing automated checks and actual setup cancellation; the owner deferred
test-vault setup, so positive native credential acceptance remains pending.
The later formal integration authorization above covers the implemented input
source. Host authentication/discovery and Reader/Parquet stages remain unfinished.

The [owning observation/storage increment](hdfs-file-observation-storage-verification-20261029.md)
is installed as internal leaves. The separately derived
[Kerberos owner correction](hdfs-kerberos-owner-budget-verification-20261029.md)
keeps the total at 16 MiB and gives the workspace/output/caller owners separate
payments. The [new source-bound normal cohort](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-pure-rust-client/app-auth-file-normal/README.md)
now verifies the installed leaves, complete single-RPC content witnesses,
protected native file/range reads and selected-payment retirement within that
16 MiB cap. These internal implementations do not enable HDFS app actions;
actual Host/Reader, source/native and credential acceptance remain required.

The [NN transport installation](hdfs-nn-install-verification-20261029.md)
adds an internal engine-free pure Rust Check/directory leaf with actual socket
owners, mandatory original funding/spending and bounded one-use listing cursors.
Its production sources compile and lint against the current provider/root lock.
No application caller or HDFS action is enabled. Host admission of the precise
basic getFileInfo/getListing pair, real registry/Root/controller, bounded DNS and
normal async/native protocol qualification remain subsequent increments.

The [single-process account foundation](hdfs-account-install-verification-20261029.md)
installs the final reviewed v2 ledger as a public Core module. It has no business
caller or PSHK dependency, changes no resource ceiling, and does not enable IO.
Real Host registry/acquisition or Reader startup must use this same original
Host singleton and retain each owning payment through actual resource retirement;
creating one ledger per process or treating a wire budget as payment is not
cross-role accounting. Its current operation deadline is at most 15 seconds;
full reading-Job lifecycle remains subsequent source/implementation work.

The [original directory normal cohort](hdfs-nn-directory-normal-verification-20261029.md)
remains passed history with its subsequently discovered selected caller counter
gap. The separately frozen
[caller-classification-b normal cohort](hdfs-nn-directory-caller-b-normal-verification-20261029.md)
now passes genuine Rust authentication, zero-RPC Check, two directory RPCs and
selected-payment retirement using the corrected Core account/caller. Its new
source, binary, full public receipts and independent pre-build review are
preserved separately. Original caps remain unchanged. This exercises selected
caller admissions; complete NN/native classification, new macOS codegen/cohort,
registry/vault/Root/Reader and application activation remain unfinished.

The [Reader startup/range foundation](hdfs-reader-foundation-verification-20261029.md)
adds concrete same-binary startup, native Host process ownership, fixed range
transport and SDK quarantine/fences. It remains uncalled by the application.
Actual startup/source funding, typed FD grants, private credential supply, HDFS
producer/final receipts, alias ownership and native Parquet/Preview/SQL remain
subsequent implementation and qualification gates.

The [per-Job Reader range grant](hdfs-job-range-grant-verification-20261029.md)
adds concrete private wire/control and move-only descriptor ownership. It binds
independent actual Job/Worker/source identities and consumes one attempt for a
known Job, including refusal. Runtime installation remains refused until native
source/readiness/witness and original shared funding exist; this is not an
application feature or completed Reader handoff.

The [service-only Reader capsule](hdfs-service-capsule-verification-20261029.md)
adds complete private binary preflight, original-account Host encoding and pure
Rust checked import behind an unimplemented authenticated Host-controlled Reader
partition. Its exact controlled-provider borrowed-view/preflight addition is
refrozen separately. Complete codegen/caller qualification, actual private FD
supply, original source/witness/access authority and native activation remain
subsequent gates; this is no full source envelope or complete application path.

The internal Host acquisition composition now retains original
Connection/Binding/Revision and native vault-read holds through the actual
blocking read, with a fixed-capacity supervisor and aggregate-paid controller.
HD-1 supplies the finite build-pin/Layout qualification constructor under
ADR-0245 D-H2. HD-3 connects the process driver to explicit opt-in Connection
Check on a dedicated continuously driven runtime thread and joins it at process
exit. It returns non-secret NN authentication/protection facts after original
work drains and the current Revision is checked. Native Check/credential
acceptance, bounded DNS and Root composition remain pending; runtime/allocator
residuals retain their ADR-0245 limits.
See [the source verification record](hdfs-host-owned-acquisition-verification-20261029.md).

The [original reading-account increment](hdfs-reading-original-escrow-verification-20261029.md) adds the selected
class deadline and five-domain live prepayment to the same original Host ledger.
Remote commitment retains actual debits without a refund entry. That live-escrow entry assigns no
transport shares and constructs no imported partition/source authority; runtime
source installation remains refused.

The internal SDK `range_storage` now supplies exact Vec-backed storage and a
private Bytes-anchor registry using the actual original Task W/P. Its named
channel keeps body-read/validation/seal/post-fence together; concrete mutable
quarantines do not escape. It requires an opaque authenticated Host Format
partition whose constructor remains absent, so no cross-process Host loan or
application source is installed. Source drain, value/Arrow lifetime and actual
Job zero stay separate; [the source record](hdfs-funded-range-storage-verification-20261029.md) owns limits and checks.

The [matching transport increment](hdfs-reading-matching-transport-verification-20261029.md) now burns disjoint
NN-RPC/DN-segment/final-control assignments inside the same original operation.
Host preparation competes under the existing class cap. Actual KDC legacy units
stay separate; no unified remaining allowance, native export or import is
constructed. Current per-attempt Reader enforcement and source authority remain
subsequent work.

## Destination and standing choices

The destination remains native HDFS directory browsing and a single remote Parquet file's Inspection Document, bounded Preview/detail/bytes and read-only SQL. A directory is discovery scope, not a SQL table. WebHDFS/HttpFS, proxy/object-store gateways and whole-file staging are not substitutes. Keytab input is native-only, vault-owned and bound to an explicit principal. First compatibility targets macOS Apple Silicon, exact Hadoop 3.5.0, one NameNode and ordinary replicated files; HA, EC, encryption zones/KMS and other platforms/versions need separate scope and evidence. One-DN prototype evidence does not certify a multi-DN deployment.

[ADR-0220](../decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md) records the controlled Rust/MIT route and actual privacy on both native legs. Through the live 2026-10-27 reply “接受提案，继续实施（推荐）”, the owner accepted [ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)'s service-only GSSAPI and operator-installed controlled-DataNode route. It partially supersedes [ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md)'s TOKEN-only delivery/cleanup/proof route while preserving keytab/vault clauses 1–2, original Binding, fixed non-refreshing Generations, lock/revocation and retained evidence. Legacy 3DES/HMAC-MD5 and unauthenticated raw AES/CTR remain rejected; [ADR-0225](../decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) now selects the recommended 20-only GSSAPI/auth-conf and HmacSHA256 block-token policy under standing owner configuration delegation; exact coherent qualification remains required. An accepted policy, dependency selection, implementation and native acceptance are separate facts.

## Evidence already published

| Published work | What it establishes | What remains unproved |
| --- | --- | --- |
| [Publish HDFS policies and negative modern-protection evidence](https://github.com/prisena/prisena/pull/778) | Accepted route/credential policies, exact source research and bounded negative stock/provider experiments | A qualified modern token-only route, application dependencies or HDFS capability |
| [Prove finite native HDFS service-ticket GSSAPI privacy](https://github.com/prisena/prisena/pull/785) | Exact service-only credentials in a confined native child; modern protected NN/DN ranges with controlled DN patch; negative controls, source reconstruction and cleanup | Stock-server interoperability, immutable configuration, multi-Job authority, complete resource/drain proof or application Open/Preview/SQL |

The [GSS verification record](hdfs-service-ticket-gss-verification-20261027.md) is the precise executed/source-only/unrun matrix. It retains the rejected first retry result and late cleanup. The [production seam audit](hdfs-service-ticket-production-seams-20261027.md) identifies file-backed reload, ambient mechanism lookup, per-Job isolation and blocking acquisition gaps. The [Hadoop 3.5 source-admission audit](hdfs-snapshot-source-admission-20261027.md) evaluates both ordinary closed-file/vector and snapshot candidates; it selects neither. These observations do not authorize a silent route or consistency downgrade.

## Decisions that precede application activation

The [published service-ticket/controlled-DN proposal](hdfs-service-ticket-adoption-proposal-20261027.md)
is retained verbatim behind a later acceptance preface. The owner accepted the
boundary after explicit disclosure of operator-maintained DataNode changes,
current GSS-only behavior and unqualified ordinary-client coexistence. ADR-0224
records that human choice, not application/dependency/native acceptance or
real-production deployment authority. Prisena gains no automatic patch-install,
cluster-administration or data-file mutation role.

| Named ticket | Required output |
| --- | --- |
| [Choose service-ticket credentials and patched DataNode compatibility](https://github.com/prisena/prisena/issues/786) | Human policy choice accepted on 2026-10-27 in ADR-0224: exact service credentials and operator-installed controlled DN cohort. Shared-client/upgrade validation and production cohort qualification remain required. |
| [Define HDFS cipher admission and negotiated protection](https://github.com/prisena/prisena/issues/763) | ADR-0225 selects 20-only standard Kerberos GSSAPI/auth-conf and HmacSHA256/256-bit block-token keys, with actual-result/fatal-error policy. A new coherent 20-only qualification remains required; the old matrix allowed 20/19. |
| [Define HDFS source authority, revision checks and bounded reads](https://github.com/prisena/prisena/issues/758) | ADR-0226 and the HDFS source guide select ordinary closed-file observed witnesses, path/endpoint authority, finite bounds and range/final publication fences. Source qualification remains required; no atomic/lease/all-intermediate-change claim. |
| [Define HDFS Connections, mounted paths and Parquet recognition](https://github.com/prisena/prisena/issues/759) | ADR-0227 and HDFS Connections select protocol-qualified settings/native keytab/checks, bounded discovery, generic explicit Open As and fresh witness before reuse. Actual implementation/native configuration/UI gates remain open. |
| [Choose credential confinement for HDFS reading Jobs](https://github.com/prisena/prisena/issues/812) | ADR-0228 and HDFS Reader select one Host-supervised Reader per reading Job in the same binary, private post-confinement supply, shared aggregate funding and actual exit/reap receipt. Role and Host acquisition implementation/native qualification remain open. |
| [Choose ordinary-client coexistence for controlled DataNodes](https://github.com/prisena/prisena/issues/824) | ADR-0230 records the owner-approved independent stock/GSS listeners and ordinary-only server legacy permission; the inventoried derivative and first finite shared-storage normal cohort now pass their recorded checks, while broader compatibility remains open. |
| [Choose a runtime boundary for strict DataNode GSS metadata](https://github.com/prisena/prisena/issues/830) | Owner permitted a limited controlled-JDK/provider metadata prototype, tracked separately; production/runtime adoption and full qualification remain open. |
| [Choose controlled JDK runtime direction for DataNode integration](https://github.com/prisena/prisena/issues/839) | Owner accepted conditional long-term Java-base/two-module/controlled-DataNode maintenance under ADR-0231; exact shipping baseline, startup/update implementation, full runtime and actual coexistence qualification remain open. |
| [Choose the HDFS integration gates and implementation handoff](https://github.com/prisena/prisena/issues/760) | Frozen coherent source/artifact/server/native matrix and explicit dependency, implementation, application and distribution gates |

[Research bounded HDFS block-vector readers and current source integration](https://github.com/prisena/prisena/issues/787) supplies the current code/client facts for the source decision. The earlier [token-only confined Worker task](https://github.com/prisena/prisena/issues/769) is outside the selected route under ADR-0224; its map disposition is not a passed proof. Accepted ADR bodies remain verbatim behind later status prefacing.

[Qualify scoped service-only GSS owners and cleanup](https://github.com/prisena/prisena/issues/804) is the explicit credential/protection implementation prerequisite. Its offline construction/first-token slice cannot prove authentic peers, established privacy or the whole task; later exact 20-only two-identity/service/negative/drain checks remain required. The [primary-source cipher analysis](hdfs-cipher-admission-20261027.md) separates standard integrity-only SASL negotiation from confidential application records and records the historical evidence limits.

[HDFS remote reading](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md) owns ADR-0226's selected source contract and numerical ceilings. [The ordinary-file analysis](hdfs-ordinary-file-validation-20261027.md) explains the observable guarantee, symlink behavior and DataNode stream/GS limits. [ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) now select the same-binary per-Job Reader boundary, post-confinement secret delivery and Host-correlated exit/reap completion. The ordinary remote Format Worker remains broader and receives no HDFS credentials. Actual Reader no-KDC/default-file/DNS denial, shared cross-role funding and native loading remain unimplemented gates. No additional server data-plane protocol or Host payload broker is selected.

The historical replacement-class DN proof is GSS-only, without per-connection DIGEST/GSS negotiation. Its stock control ran Rust-client-to-stock-DN, not ordinary-client-to-patched-DN. The later separate-listener cohort below supplies finite ordinary-client/shared-storage evidence on one actual DN. The later finite ordinary TCP-reuse case below passes its own correlation and normal-cleanup gates; broader ordinary/shared-resource behavior, upgrade, rollback and rolling-change compatibility remain unqualified. One-DN evidence cannot certify multiple DNs or replicas. GSS authenticates service identity, not the remote binary.

## Accepted separate-listener server boundary

The owner directly answered “允许独立双端口，旧算法仅限普通客户端（推荐）” on2026-10-27. [ADR-0230](../decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) and [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md) select independent stock and GSS native transfer listeners on the same DataNode/storage. Ordinary Hadoop legacy permission is confined to the stock route; Prisena remains20-only dual auth-conf with no fallback. Existing explicit endpoint mapping targets the GSS port without changing NameNode advertisement. Fixed listener roles, READ_BLOCK-only GSS dispatch, one combined admission/throttler/peer owner and transactional both-listener startup/drain precede a new inventoried implementation.

The [coexistence analysis](hdfs-datanode-coexistence-analysis-20261027.md) preserves the pre-choice source findings verbatim behind its acceptance preface. The historical replacement-class GSS-only proof is unchanged and does not qualify the selected dual listener. The policy itself supplied no implementation or runtime evidence. The separately inventoried framing/lifecycle/receiver prerequisites now lead to an actual dual-listener derivative, compiler controls and the first finite normal shared-storage cohort below. Full identity/protection, resource lifecycle and broader compatibility remain open. No native app support follows from these components. The interrupted abnormal SASL validation stays stopped and independently unqualified.

[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826) owns the exact derivative/configuration/limit freeze and finite implementation/positive evidence. It remains distinct from the blocked scoped GSS and application qualification gates.

## Open server runtime metadata boundary

The [exact JDK source audit](hdfs-jdk-gss-metadata-20261027.md)
finds that the stock SaslServer interface cannot expose all actual identities,
flags and protection-key type/size/role facts required by the selected policy.
Existing key inquiries return secret-bearing objects, and a delegation getter
can acquire extra credentials. A wrapper or configured auth-conf alone does not
supply the missing non-exporting, non-acquiring observation.

The [runtime options](hdfs-gss-provider-options-20261027.md) compare a
separately named standard participant with a controlled JDK/provider metadata
seam against a new server MIT acceptor bridge. The former changes the runtime
artifact/update cohort; the latter adds JNI/native lifetime/loading and an
unresolved captured-service-key handoff. Both extend the existing DataNode-only
patch scope. [The runtime boundary choice](https://github.com/prisena/prisena/issues/830)
now records the owner's explicit limited-prototype permission. The
[selected finite plan](hdfs-controlled-jdk-metadata-prototype-plan-20261027.md)
and [prototype task](https://github.com/prisena/prisena/issues/832) own the finite
source/API/build and metadata proof. That task and the separately recorded
[normal RFC4752 follow-up](https://github.com/prisena/prisena/issues/840) are now
closed within their stated scopes. The owner subsequently accepted the conditional
[maintained-runtime direction](https://github.com/prisena/prisena/issues/839),
recorded in ADR-0231; actual GSS integration may now proceed under its gates. No production runtime, native key handoff, policy
relaxation or application adoption follows from limited-prototype permission.
The pure framing/local-thread prerequisites remain valid independently; no new
positive prototype can replace or retry the interrupted validation.

The [healthy-context fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-jdk-metadata/positive/FIXTURE.md)
now records the next genuine feature RED: both public Kerberos contexts establish
with exact identities/mechanism and required effective services, then the new
acceptor inquiry refuses with UNAVAILABLE while its provider case remains absent.
The source-bound122-input cohort, actual loopback KDC sockets, eight child waits
and owned Docker removal are verified. This is a missing-feature observation,
not successful metadata, SASL/HDFS or application qualification. The provider
case is now implemented and passes its [source-bound compile checks](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-jdk-metadata/metadata-build-verification.json).
The separate [healthy GREEN fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-jdk-metadata/green/README.md)
now observes actual20/32 protection-key metadata, one known key role, required
effective services/no held delegation, independent caller arrays and one normal
32-byte confidential message on the same retained contexts. Its actual source/
artifact/child/container receipts qualify this finite metadata question only;
full authentication, actual dual-listener and application gates remain open.

The original finite proposal additionally required normal RFC4752 layer
negotiation. The [separate protocol fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-jdk-metadata/rfc4752-positive/README.md)
now passes that already-authorized item: empty final adapter response,
integrity-protected auth-conf-only selection, opposite wrapped-token maxima and
one correctly prefixed confidential32-byte record with coherent metadata on the
same actual contexts. The earlier GSS-only result retains its narrower scope.
That protocol fixture does not qualify actual DataNode/ordinary coexistence; the later normal server cohort below supplies only its own finite observations. Full authentication/resource closure and
application adoption remain open. The subsequent direct human maintenance choice
is accepted under [ADR-0231](../decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md);
it selects the conditional route beyond this limited prototype, not its binary
or application adoption.

The [concrete runtime and update proposal](hdfs-controlled-jdk-runtime-direction-proposal-20261027.md)
now links the exact API/two-module manifest and actual normal protocol proof to a
proposed immutable Java-base-plus-two-overlay bundle, trust/source delivery,
startup refusal, requalification and whole-bundle upgrade/rollback model.
The owner directly accepted these maintenance requirements. Distribution,
startup/update gates, a maintained exact baseline and full NN/DN/ordinary
compatibility remain unimplemented or unqualified. No experimental JDK is selected
as a shipping baseline. [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826)
continues the actual receiver/listener/shared-resource implementation; all source,
credential, resource and native gates remain independent.

## Actual receiver/source prerequisite

[The GSS receiver and Hadoop dispatch derivative](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/README.md)
now pass source-bound paired compiler checks and one healthy real Java receiver
exchange. The [ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/TESTING.md) retains
the original strict warning failure, the later original-diagnostic refusal and
the exact reviewed refinement. Owned new code remains warnings-denied. The
normal proof covers actual final Hadoop SUCCESS, protected stream chunking/reuse,
bounded READ/ack and normal actual cleanup with exact class/source/artifact
bindings. It does not execute a DataNode/storage/token path or ordinary-client
coexistence. The separate actual two-TCP listener/bootstrap/shared-server source
now passes its [own compiler controls](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/VERIFICATION.md).
The separate [normal server cohort](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/normal/README.md) now passes actual NN/DN startup, ordinary write/close/readback and sequential/positioned public-stream reads, plus seven real GSS READ_BLOCK/ACK operations on the same connection against the six-block346300-byte independent oracle. All16 child waits return0 without timeout/kill/forced cleanup; actual NN stop/join and DN shutdown markers, planned KDC stop, owned-container exit0/absence and private-state removal are recorded. Selected runtime class origins and source/artifact identities match before/after.

[The normal verification ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/normal/VERIFICATION.md) preserves failed-first A–G and successful H. The only final fixture changes are explicit HTTP filter credentials/type, aligned image/edits paths, a fixed internal Jetty port and positive64MiB extra-volume headroom inside the unchanged384MiB state cap. Original default-free source contracts remain immutable inputs. This historical Java17.0.18+8 cohort selects no shipping baseline. That H cohort alone does not qualify ordinary TCP reuse. Actual NN20 metadata, full authentication/Subject/native/source/funding and application acceptance remain unqualified; no stopped validation is repeated or replaced. [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826) remains open.


The separate [ordinary TCP-reuse fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse/README.md)
now passes normal case D. Two complete65536-byte positioned reads match the
independent oracle and retain one actual worker Thread object and both PID-owned
socket inodes with a reversed loopback tuple. The observations take12ms and11ms,
38ms in total, within unchanged1s/2s windows and3000ms cache/5000ms keepalive.
All17 children actually wait0 without timeout/kill/forced cleanup, normal NN/DN
stop markers and the planned KDC stop return, and owned-container exit/wait0,
removal/explicit absence, private-state removal and source/runtime/class stability
are recorded. This is one actual stock peer, not general ordinary-load acceptance.

Its [ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse/VERIFICATION.md)
preserves failed-first A–C and their exact source/receipt identities. The new
observer's initial256-entry FD census could not cover the normal JVM; the final
separately frozen1024-entry observation cap sees340 client/383 DN entries. It
changes no service capacity, container bound or actual transport predicate.
H's105 inputs remain immutable, separately snapshotted from67 new inputs;
both snapshots and manifests total6193171 bytes. Only the first client-status
consumption before the second READ is source-inferred; final client-status write
and final server consumption remain unqualified. Native NN20, full authentication,
source/funding/Reader, shared concurrency/restart/rollout and application gates
remain open, with no shipping Java release selected.

## Finite mixed-peer observation

The separate [four-peer fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/overlap/README.md)
now passes normal case A: two ordinary readers each return a complete65536-byte
first block, and two GSS readers each return offset17/length1025, all matching
the same independent closed-file oracle. Two passive censuses find all four
ESTABLISHED client/DN pairs together in one actual DN TCP table. Eight distinct
PID-owned endpoint inodes and reversed tuples remain stable across observations.
The censuses take102ms/21ms; first GO through all FINISH/EOF writes takes409ms,
within the unchanged2s total/1s census budgets and cache/keepalive settings.

Its [ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/overlap/VERIFICATION.md)
binds exact sources, strict compilation,16 measured classes,328 ordered JARs,
all20 actual normal zero waits, NN/DN stop markers, planned KDC stop and complete
owned Docker/private-state cleanup. H105 and passed TCP67 remain unchanged; the
separate64-input snapshot and both manifests total6113590 bytes. This qualifies
four established mixed peers after valid reads, not simultaneous active READs,
shared funding/throttler capacity or general ordinary-load compatibility.
Normal restart/rollout, actual NN20, full authentication/source/native closure,
Host/Reader and application gates remain open. No shipping Java release or
application activation is selected; stopped validation remains untouched.

## Current pure Rust application increments — 2026-10-28

The [authentication leaf and exact controlled root provider selection](hdfs-auth-adapter-verification-20261028.md)
now pass installed production/interface checks and a new actual normal Linux
authentication/read cohort. Existing dependency identities are retained.
Core/Tauri/Worker callers remain unconnected; native credential/Host/Reader
stages retain separate implementation and acceptance requirements.

The owner directly requested application HDFS directory browsing, one-Parquet
inspection/Preview/read-only SQL, pure Rust client/authentication, the same
independent worktree, and incremental verified PR creation/merge. [ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)
records that current client direction while retaining credential, protection,
source/Reader and native gates. It replaces the earlier client/MIT selection.

| Increment | State and concrete exit |
| --- | --- |
| Rust normal protocol proof | [Merged PR](https://github.com/prisena/prisena/pull/856), `fbc9bf7f`: exact normal Linux keytab AS/TGS, NN/DN privacy, complete/range oracle reads, CRC/EOF and actual cleanup. [Evidence](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md). Not application/macOS acceptance. |
| Shared identity/configuration/path contracts | [Merged contracts PR](https://github.com/prisena/prisena/pull/859): dependency-free `prisena-hdfs-contract`, strict public constructors and contained literal paths; no network or activation. Root locked/strict checks and independent review passed. |
| Controlled Rust provider and Host authentication | [Implemented auth leaf and checked normal cohort](hdfs-auth-adapter-verification-20261028.md): exact root provider, original source/license inventory, current-key/subset and checked service-only output. HD-1 implements the finite Host qualification and HD-3 connects opt-in Connection Check; actual native acceptance remains pending. |
| Native keytab/vault and protocol-qualified Connections | [Merged settings PR](https://github.com/prisena/prisena/pull/871): local/portable S3-preserving migration and native saved display. [Input PR](https://github.com/prisena/prisena/pull/877) implements bounded native keytab copy and original Binding/OCC/cleanup; its source integration follows the [formal integration record](hdfs-foundation-formal-integration-20261029.md). HD-3 implements opt-in Connection Check; positive native credential/Check acceptance and application Root checks remain pending. |
| Host directory discovery and activation | Bounded getListing with owned cursors/coverage, explicit mount/Entry/Open As and fresh complete observation before Session reuse. |
| Same-binary Reader and range transport | Post-confinement Hello/private exact-service supply, numeric endpoint policy, shared ledger, actual stop/join/reap and Host publication receipt. |
| Existing Parquet reader integration | Source-neutral Reader backing, getLocatedFileInfo witness, per-range/final fences; actual native Open then Preview/detail then read-only SQL, retaining existing capture and result evidence. |
| Application activation | Coherent selected macOS Host/Worker/server native workflow and all required source/security/lifecycle gates; separate distribution limits remain explicit. |

These increments refine the review granularity of stages A–I below; they do not
waive any stage exit or convert a passing component into source authority.
Previously stopped validation remains stopped and unqualified.

## Staged implementation

Each stage ends with a focused, reviewable PR. A checked library API or fixture pass does not by itself qualify its application caller. Implement only a selected route, preserve unrelated user changes, and run the smallest complete affected verification matrix before merge.

| Stage | Work and public boundary | Exit evidence |
| --- | --- | --- |
| A: Freeze design and proof seams | Resolve the named policies; record the relevant ADRs and exact native public interfaces to test. Freeze scope, all finite numerical limits and lifecycle/error semantics in their owning contracts. | Human decisions linked from map, source-backed scope, approved seams and a requirement-to-evidence matrix. No application feature is claimed. |
| B: Prepare checked dependency cohort | Complete original source/mode/license inventories and exact patches for chosen pure Rust client/provider and any required server changes in excluded harnesses. Freeze harness locks and define exact Rust feature/platform runtime closure and loading. The selected root auth library and its source/build checks remain distinct from activating native Host/Reader callers, which still requires credential/protection/source qualification. | Archive/inventory/patch gates, isolated locked checks, explicit feature/artifact cohort and a native library-loading proof. This is not application adoption; distribution/signing remains separate. |
| C: Own credentials and protection | Native keytab import/vault typed payload; exact principal and immutable per-owner configuration. Host explicit KDC/MEMORY-keytab/TGT acquisition freezes a finite exact NN/DN service-credential set per Generation. Private supply to the confined Reader correlates original Binding/Revision/source/Job/both Worker and Reader epochs/readiness nonce/Generation/client/service/validity. Close all ambient acquire/name/use/display/release paths and isolate failures across Jobs. | Positive and wrong/missing/stale/expired principal/service/endpoint, time anomalies, downgrade, tamper/replay/order, concurrent identities, lock/revocation/late supply and actual cancellation/stop/join/release proofs. No keytab/TGT/KDC/default identity grant to Reader, and no HDFS service credential/block token to Format Worker; new sets require new Generations. Qualify Reader bootstrap, confinement, private socket grant, final receipt, actual reap/orphan exit and application-wide shared funding. Local retirement/expiry promises no per-ticket server cancel or byte erasure. |
| D: Build bounded native source kernel | Implement selected identity/revision protocol, copied block metadata and authorized endpoint reads beneath a source-neutral random-read boundary. Validate every retry/refill and terminal outcome, not only outer metadata bookends. | Immutable binding, independently observed mutation matrix, complete source/allocation/request accounting and all-outcome drain/expiry evidence before any successful publication. |
| E: Add Connection and Root discovery | Add typed HDFS configuration and credential readiness, saved mounted paths and exact-revision Access Leases. Use bounded native listing and opaque one-consumption cursors; admit NameNode-returned DNs only under explicit endpoint/service authority. Root discovery follows the storage-browser prerequisites below. | Native checks for list paging, cancellation, traversal/symlink refusal, permission failures, source/credential edits, independent Windows and retained-evidence behavior. S3 settings/migration remain compatible. |
| F: Open one Parquet file | Compose the admitted random reader into the existing Parquet capture/Inspection Document path, retaining real revision/provenance, coverage and capture budgets. Ordinary activation observes current revision before focusing a retained Session. | Native directory-to-Parquet Open, exact oracle metadata, footer/Page bounds, changed-file refusal, cancellation/retirement and reopening latest revision. |
| G: Enable bounded live reads | Connect Preview, Introspect and detail/bytes to fresh Job credentials and exact retained source binding; do not reacquire a current Connection in place of that Session's revision. | Native oracle-equal rows/details with real source and allocation limits, expired/locked/revoked/unavailable cases and retained evidence still readable without source I/O. |
| H: Enable single-file read-only SQL | Use the admitted one-file reader and actual executed plan; validate after source work quiesces and before success/row publication. Preserve Query row/result/evidence bounds and read-only restrictions. | Native local-oracle SQL result/schema/plan/metrics comparison, block-boundary/Row-Group scans, mutation/final-fence refusal, cancellation and account/resource terminal observations. |
| I: Accept application and bundle cohort | Exercise one coherent selected build through the real native Host/four-lane Worker/Hello/Session/Job path. Verify debug and signed delivered library/server compatibility separately. | Completed native workflow, system/light/dark/minimum-window checks for changed UI, distribution/signing evidence or explicitly open release gates; product docs match actual support. |

Stage E's Root discovery must not land on the current Explorer path, which
performs listing I/O while holding the Root lock and drops a directory's cached
subtree on every fresh first page (`crates/prisena-core/src/workspace_root.rs`).
It therefore follows, or shares one PR sequence with, three work packages of the
[storage browser execution plan](storage-browser-execution-plan-20261029.md#4-工作包卡片),
tracked in its [map](https://github.com/prisena/prisena/issues/912): WP0 freezes
the observation contract and Driver interface; WP2 implements the observation
core, including OperationSlice and dispatch/completion authorization; WP3 fixes
lock order and completion admission on the existing path. The HDFS Namespace
Driver (WP-H1) builds on the merged `prisena-hdfs-nn` listing (batch preflight,
public pages of at most 500, one-use server cursors) rather than a second
NameNode listing, under the [browser discovery requirements](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md#storage-browser-discovery--pending).
WP-H2 enables browsing at the Stage E merge point and also needs WP7, WP-H1 and
Stage C; its browser acceptance adds to Stage E's exit evidence and does not
replace it. These prerequisites change no stage's completion status.

### Stage C split by role — decided 2026-10-31, not implemented

[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
(D-H1, accepted under the owner's 2026-10-31 delegation) splits Stage C by
role. The stage table above keeps its original wording; this split refines how
its gates apply. Nothing in this subsection is implemented or natively
accepted, and no stage's completion status changes.

- **C1, Host credentials and protection:** native keytab and vault; Host KDC
  acquisition; NameNode GSS with auth-conf; Connection and Mounted Root
  Checks; the per-Binding KDC budget (ADR-0245 D-H5).
- **C2, Reader delivery and confinement:** private supply after Hello, the
  ReaderFunding partition, Seatbelt confinement with denial probes, late
  supply, the final receipt and reap. C2 is completed within Stages D and F.

The Host role (Connection Check and browsing) may activate once C1 holds. The
Reader role activates only once C2 and the relevant Stage D parts hold.
Credential residence and isolation are unchanged. The statement above that
WP-H2 needs Stage C is refined to C1: WP-H2 needs C1 and the rest of Stage E,
and WP-H3 is Stage F, C2 included.

ADR-0224's activation prerequisites apply per role, and none is removed. The
list matches ADR-0245 D-H1: the NameNode leg precedes the Host role, and the
DataNode leg and the Reader's own supply precede the Reader role.

| Prerequisite (ADR-0224) | Precedes | Part | Planned evidence |
| --- | --- | --- | --- |
| Completed source, cipher, Connection and handoff decisions; exact checked client, provider and server source and artifact cohort | Both roles | A, B | ADR-0225 to ADR-0228, ADR-0232, ADR-0245 (handoff #760 answered under D-H10); provider checks in HD-1 |
| Immutable configuration and every GSS cleanup path | Each role, for its own legs | C1; C2 | HD-1, HD-2 (NameNode leg); HD-11, HD-12, HD-13 (DataNode leg and Reader) |
| Missing, wrong, stale or expired credentials; service and endpoint refusals | Each role, for its own legs | C1; C2 | T-N2, B-HD2, B-HD4 (HD-2, HD-3); T-N5, B-HD32, B-HD34 (HD-11 to HD-13) |
| Time anomalies | Each role, for its own legs | C1; C2 | T-N1, T-N2, B-HD3, B-HD4 (HD-2); T-N5, B-HD32 (HD-11) |
| Downgrade; modified, replayed or reordered messages | Each role, for its own legs | C1; C2, Stage F | T-N1, T-N4, B-HD2, B-HD3 (HD-2, HD-8 fixture); T-N5, B-HD32 (HD-11, HD-16) |
| Cancellation and actual stop/join | Each role, for its own legs | C1; C2 | T-N3, B-HD5 (HD-1); B-HD35, B-HD41 (HD-12, HD-13) |
| Lock and revocation | Host role only | C1 | T-N3, B-HD5, B-HD15 (HD-1, HD-6) |
| Two-identity isolation | Host role only | C1 | T-N3, B-HD16 (HD-1, HD-6) |
| Private bounded transport | Reader role only | C2 | B-HD33, B-HD36 (HD-13) |
| Late supply | Reader role only | C2 | B-HD34 (HD-12, HD-13) |

Source quiescence, last-value release and actual Job account zero remain
separate observations of the reading path (Stages D and F). ADR-0245 also
replaces the open-ended qualification wording of gates without constructors
with finite criteria (D-H2), and keeps the 2026-10-27 stopped validation
stopped while new in-process defensive tests and fixture configuration cases
provide the assurance (D-H9). The work is scheduled as HD-0 to HD-16 in the
[storage browser execution plan](storage-browser-execution-plan-20261029.md)
(WP-H2 = HD-1 to HD-6; WP-H3 = HD-10 to HD-16). The
[HDFS browse and Open path research](hdfs-browse-and-open-path-20261031.md)
holds the audit, the T-N test design and the B-HD acceptance IDs.

Root application dependency selection may proceed only after the selected
policies and the required B–D source/credential/protection qualification gates
pass. Keep manifests, locks, inventories, exact patches and owning build/source
contracts in that reviewed adoption change. An excluded constructor or library
build alone does not authorize adding it to the application graph.

A thin vertical slice is preferable once the foundations are qualified: native Connection/listing, then Open, then live reads, then SQL. It does not permit skipping credential/protection/source gates to make the first UI demonstration pass. The browser mock is presentation evidence only.

## Source kernel obligations

[Qualify native HDFS source bounds, revision fences and terminal drain](https://github.com/prisena/prisena/issues/788)
is the explicit execution prerequisite for this kernel. Its route, source and
cipher policy blockers are resolved; actual bounded observation/range/revision/
drain work remains open. It supplies evidence to the handoff rather than
selecting a different policy. The
[current integration audit](hdfs-current-source-integration-20261027.md)
and [checked-client audit](hdfs-bounded-block-vector-client-20261027.md)
locate the actual missing interfaces and lifecycle paths.

The Parquet `ParquetRandomAccess` boundary already accepts length and asynchronous ranges without URLs, credentials or Connection types. The composing native kernel must establish source authority before bytes cross it. Existing S3 `RemoteSourceAuthority`, object-store builders, ETags and HTTP budget names cannot silently become an HDFS contract.

For the selected ordinary-file contract, the admission observation must include a nonzero File ID, visible length, actual closed/live flags and an independently owned complete ordered block vector. Freeze all content-relevant fields. Only a fresh Job may obtain new authorized locations/tokens after comparing content to the original witness; there is no within-Job refresh or baseline replacement. Every actual DN read must stay bound to the captured descriptors. Hadoop's newer-replica GS upgrade is not strict equality-conditioned reading. Successful bookends must not hide path ABA or a library's internal path reopen.

Snapshots remain outside the selected first cohort. The retained snapshot analysis is alternative research, not an implementation path or stronger guarantee. ADR-0226 explicitly selects observed-witness validation and its limitation; source tests must not upgrade that claim to atomic reading or all-intermediate-mutation detection.

Before materialization, bound and fund NN response/frame bytes, protobuf object counts and string lengths, complete block/replica/endpoint collections, retained witnesses, listings and cursors. Bound every DN frame, socket, read-ahead, retry, returned/wire-source byte, allocation and retained buffer, and every source-capable task. Numerical values belong to the chosen budget contract; fixture sizes and finite failure-test allowances are not production constructor bounds. Close registration and await actual producers before final validation; source quiescence, last value Drop and Job account-zero are distinct gates.

The original block token remains a separately checked bearer authorization, not automatically bound to the authenticated GSS peer. Service credentials have issuer-controlled validity and no cryptographic Job/path restriction. The source kernel must enforce the exact local association independently. Preserve every credential, source, task and resource owner until actual stop/join; source quiescence, last value release and Job account-zero remain distinct gates.

No silent credential refresh, legacy/proxy/staging fallback, broad network grant, implicit DNS/service canonicalization or current-revision substitution is an acceptable error recovery path. Discovery, retained evidence and live source availability remain separate capabilities.

## Native evidence and delivery rules

Use an owned disposable exact Hadoop/KDC fixture and independent local Parquet oracle. Preserve actual source/build/library/server identities, requested versus negotiated values, expected versus observed outcomes and precise executed/unrun labels. Synthetic credentials, profile/cache files and KDC state remain private and are removed after bounded jobs finish; lease timeout alone does not delete Docker objects or secrets. Keep compile-only/source-only checks separate from service replay and native app acceptance.

Rust owns every WebView type; regenerate schemas/wire rather than hand-writing TypeScript mirrors. Native private credential/source transport also needs an explicit versioned contract and rejection tests. Add no per-format HDFS discovery switch or new Format Plugin. Maintain existing Session/Run/Window semantics, all read-only SQL restrictions and the no-unbounded-dataset WebView boundary.

Run the repository's change-specific checks from AGENTS.md, including root locked dependency checks when adopting dependencies, wire generation/checks for boundary changes, and native smoke when backend/bridge behavior changes. Complete light/dark/system/minimum-window and keyboard checks for UI changes. Report remote CI absence as absence. Keep raw credentials/logs/build products out of commits. Review each PR against both standards and its originating scope; merge only the inspected head.

## Isolated implementation slices

The [native credential kernel's immutable profile adapter](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/profile/README.md)
implements bounded non-secret configuration snapshots through official MIT
profile/context interfaces. Its eleven public-consumer cases and two fresh
source/artifact-bound normal/sanitizer runs cover this slice. It selects no
product policy keys and qualifies neither GSS ownership nor full credentials,
source funding/drain, application integration or distribution. The
[scoped GSS source design](hdfs-scoped-gss-interface-20261027.md) remains
unqualified as a complete contract. The [offline owned first-step slice](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/scoped-gss/README.md)
now implements construction, exact service channels, initial AP-REQ and partial
cleanup, with nine normal/full-library sanitizer checks. It proves no real peer,
SASL privacy, closed loading/default/KDC paths, native funding or application
behavior; the actual macOS build includes unqualified system-Kerberos framework
linkage. Task804, Stage C and all application stages remain unfinished. A later authentic-SASL draft is uncommitted and unqualified: historical normal records lack final artifact binding and no sanitizer fixture run is recorded. The sub-agent's abnormal-sequence validation was stopped by platform safety review and has not been retried. Owned fixture runtime/temporary credentials are absent; incomplete historical cleanup timing remains a gap. This interruption is not a passed check or an application result.

The [loading-only derivative](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/loading/README.md)
now reconstructs the exact predecessor and a two-file configure policy removing
macOS CCAPI/API default selection and its Apple Kerberos framework dependency.
Complete 4,869-entry source/mode/exact-patch checks and three public immutable-
profile/context/image groups pass in a fresh normal-only cohort; parent replay
checks all five actual loaded MIT library hashes and 190 installed entries.
The public adapter is compiled separately, and the built GSS private adapter,
authentication, GSS/SASL and HDFS are not exercised. Older GSS/sanitizer results
do not qualify these new artifacts. KCM/Mach/cache/plugin/export/network/default
closure, native allocation/drain, relocatable signed bundle and coherent
Reader/Host/source/application qualification remain open. This removes one
observed dependency in an isolated component, not Stage B/C completion or a
retry of the interrupted validation.

The [borrowed keytab v2 kernel](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/keytab/README.md)
now validates a complete bounded byte inventory with private borrowed principal/
key views and strict version/record/field/kvno/padding rules.18 public unit tests,
5 compile-fail contracts, format/Clippy and10 allowlisted fictional zero-key
fixtures through the pinned public MIT FILE reader pass, including parent
replay with47 installed headers,5 libraries and12 symbol origins. Current test
copies are removed after actual helper reap;20 earlier retained public copies
were cleaned later, without claiming timely historical cleanup. This is format
agreement only: the parser may retain unused other-enctype metadata but selects
no identity or used key. Complete64KiB vault-envelope admission, native sheet/
OCC and principal/key-role confirmation, actual MEMORY/TGT/AS/TGS ownership,
funding/transport/drain and Reader/application gates remain unimplemented.
The selected raw45KiB cap is not an encoded-envelope capacity proof.

The [atomic empty MEMORY factory](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/memory-factory/README.md)
now adds fresh-only same-lock native creation with fixed32-byte IDs, bounded
internal names, observed-collision EEXIST/null and64-node inspection/admission
E2BIG/null. Eight public consumers pass in normal and full-library ASan/UBSan
cohorts, including true native aliases/last close and two real threads; parent
replay checks the complete4870-entry source/mode trees, exact three-file
incremental patch and both installed/runtime artifact sets. Generic named
resolve/dup/backend allocation is not bounded or confined by this factory.
Only public fictional MEMORY keytab data is used; no real credentials, AS/TGS,
GSS/SASL, services or network operations run. Full opaque Host owner/principal/
key-version policy, real acquisition/funding/error-cleanup/closure, Reader and
application qualification remain open. No earlier functional result transfers
to these new artifacts. The interrupted validation stays stopped.

The [non-acquiring native keytab owner](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-credential-kernel/keytab-owner/README.md)
adds an opaque create/retire interface over trusted bounded parser descriptors.
For this excluded constructor, the primary agent selected ordinary client type1,
exact realm/component identity and exactly one matching20/32-byte/nonzero-kvno
entry under the owner's standing configuration delegation. Eligible duplicates
and malformed used-role keys are refused; unused other entries are not imported.
These are component restrictions, not separate literal human answers or an
application credential flow. Safe confirmation comes from the actual official
MEMORY cursor; no key, native handle or locator is exposed. The owner retains
its actual table/context/principal until retirement and preserves a terminal
caller cleanup obligation on uncertain native cleanup. The strict-parser native
adapter, vault/native-sheet/OCC/Binding, real AS/TGS acquisition, complete native
allocation payment/fault cleanup/erasure, Reader and application qualification
remain unimplemented or unqualified. This finite owner does not complete Host
acquisition or transfer any older authentication result.

Nine public owner-consumer groups pass in normal and full-library ASan/UBSan
cohorts, including independent parent replay. Private compiled snapshots and
before/after identities stay stable; actual runtime observations bind five MIT
libraries and21 symbols with47 installed headers and the190-entry package.
Real factory capacity composition observes the private table's lifetime and
ordinary refusal unwind. No real credential, authentication, service or network
operation runs. Allocation/release faults, timeout cleanup, cryptographic key
usability and complete account-zero remain unqualified.

The [NN wire preflight](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-source-kernel/README.md) now implements
allocation-free borrowed framing/schema/count checks before any downstream
materializer. Fifteen public tests, one borrow-lifetime compile-fail case,
strict Clippy/format and independent official-protobuf fixture checks pass.
This creates no owning observation, source authority, allocation payment,
network read, revision/drain or native application acceptance; task788 stays
open. The complete source kernel and stages A–I remain unfinished.

The same excluded kernel now adds a borrowed exact-cohort closed-file shape
over caller-provided scratch: strict raw presence/flags, complete ordered block
coverage and tail consistency, private access views and non-secret content-only
comparison.32 combined public tests and4 compile-fail contracts, format/strict
Clippy and pinned official-protobuf checks of four synthetic fixtures pass.
The unchanged4096 wire-block cap includes the separate tail (at most4095 main
blocks). No owning decoded allocation, prepaid source/account controller, exact
Connection/path/Job authority, real NN/DN exchange, mutation/drain or application
acceptance is implemented by this parser. The source qualification task stays
open. Its verification record retains the historical wire-only evidence and
binds the current semantic inputs/artifacts separately.

The same kernel now copies complete non-secret content into exclusive caller
byte and typed-slot storage. A consumed immutable copy plan quotes exact used
extents plus the actual wrapper, enforcing a16MiB component bound before any
write. The detached view borrows only destination storage, so token-bearing RPC
bytes and shape scratch can be released while the original content survives.
Fresh access metadata does not change content equality, and comparison never
replaces the retained baseline. Caller allocation payment, joint decoded limits,
Connection/path/Binding authority, transport, revision fences and actual drain
remain separate unimplemented gates; no source-controller or application
capability follows from this finite copy interface.

The [controlled-DN framing prerequisite](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/framing/README.md)
now adds separately named control/protected-record and logical READ_BLOCK/ACK
readers over exact Hadoop 3.5 generated protobuf classes. A schema-aware scan
precedes materialization and counts cumulative tags, nested known messages and
matched unknown groups. Only READ_BLOCK is admitted on every request header;
clean EOF is allowed before its first version byte, while partial/error reads
make the reader terminal. Control input/output share one finite body allowance.
Selected maxima are 64 KiB per control/logical body and separately per encoded/
decoded record, 256 KiB aggregate control bodies, 4,096 tags, root-inclusive depth 16
and 8 future provider-evaluation admissions. The 10 s deadline is metadata only;
provider interruption, actual allocation funding and whole logical buffer
composition remain unqualified. Lower immutable caps may refuse earlier.

This excluded pure byte/protobuf component neither wraps/unwraps nor establishes
GSS/SASL, authenticates, starts services or performs an HDFS exchange. Its pinned
network-none compiler/tests preserve stock SASL class origins and exclude the
historical replacement JAR. Actual worker/listener/lifecycle integration, both
privacy legs, ordinary-client coexistence and all Host/Reader/source/native
application gates remain pending. Its verification record binds only its own
frozen component sources, artifacts and finite observations.

The [shared transfer lifecycle prerequisite](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/lifecycle/README.md)
now implements actual local admission and real-worker ownership beneath opaque
stock/GSS/domain listener handles. Its selected constructor ceilings are 16
combined and 8 GSS, with no waiting admission queue. Peer close, interrupt and
worker finally cannot refund a live worker; an exclusively owned never-started
worker must be abandoned, or an actually started worker joined, before retirement.
A bounded caller-driven reaper retains uncertain obligations and performs no
automatic close/start retry. Real Pipe/Thread consumers cover ordinary close,
start-close races, shared/subset pressure, interrupted wait and scoped stop.

This is an excluded standard-library controller with fixed-image pure checks,
not actual DataNode listener/Peer/receiver integration, shared throttlers,
domain-watcher ownership, whole-server stop/join, JVM/native byte payment or
fault/hard-death qualification. Constructor/thread-name/wait limits are component
restrictions selected under standing delegation, not literal human numeric
answers or installed operator defaults. Its precise source/artifact/cohort record
and remaining limits stay in the leaf guide. All actual server, credential,
source, Host/Reader and native application gates remain open.

The [Reader role task](https://github.com/prisena/prisena/issues/813) and [Host acquisition task](https://github.com/prisena/prisena/issues/814) qualify the two new explicit seams separately. Both now have internal source foundations; their complete application callers and native qualification remain unfinished. The [Reader design snapshot](hdfs-reader-handoff-design-20261027.md) explains the existing bootstrap/supervision limits; selected role policy belongs only to HDFS Reader/ADR-0228. They add no per-plugin packages, broadened Tauri permissions, root dependencies or native capability.

## Current completion status

The 2026-10-29 [formal integration record](hdfs-foundation-formal-integration-20261029.md)
separates owner-authorized source merge from actual credential, Reader and
application acceptance. All ten completed source increments are now integrated into
main. The native HDFS form was displayed, and the existing local Parquet/SQL
workflow passed its recorded regression. Positive native keytab/vault acceptance
remains unrun; HDFS Check/browse/Open/Preview/SQL remain unavailable.

The service-credential/controlled-DN policy is accepted through the owner's live reply and recorded in ADR-0224. The published research and finite experiments listed above are complete within their recorded scope. The recommended algorithm policy is selected in ADR-0225; exact coherent 20-only/GSS qualification remains open. The source contract is selected in ADR-0226, with exact source/mutation/bounds/drain qualification open. Connection policy is selected in ADR-0227 with implementation/native gates open. ADR-0228 selects the Reader role and final-receipt boundary under standing recommendation delegation, with role/acquisition/private transport/shared funding/native implementation still open. Handoff/native #760 remains open; stages A–I are not complete. Current resolvers/private credential material remain AWS static/anonymous and the application remote path remains S3. Protocol-qualified HDFS settings, inline editors, native keytab/vault input and the controlled authentication dependency are implemented, with native credential acceptance still pending. No HDFS browse/Open/Preview/SQL path or distribution support has been adopted. Update this status with exact merged commits and native evidence as actual stages finish; component tests or a plausible interface do not complete the plan.

The separately authorized [ADR-0230](../decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) server boundary now has excluded framing/lifecycle/receiver prerequisites and an actual two-TCP source derivative with passing compiler controls. Its first source-bound normal NN/DN/shared-storage/ordinary-client/GSS cohort passes, with the exact limits recorded above. Its separate finite ordinary TCP-reuse case also passes; broader ordinary load, native NN20, full shared-resource lifecycle and rollout remain unqualified in [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826). Prisena's20-only no-fallback contract and all earlier credential/source/Reader/native gates survive.

**2026-10-31: decided, not implemented.** [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
records the HDFS track decisions D-H1 to D-H16 under the owner's 2026-10-31
delegation: the C1/C2 split and role activation (see "Stage C split by role"
above), finite gate criteria, Host-only `getFileInfo`, one directory per
Slice, one Host-level KDC budget per Binding with `AuthPaused`, bounded
host-name resolution, ordered KDC failover, protection evidence from the pure
Rust state machine, new defensive tests in place of the stopped validation,
legacy HDFS rows kept saved but unavailable, Host observations without block
tokens, `readerRange` in plugin declaration schema v12 (HD-14), #826 kept off
the application acceptance path on the owned fixture, the acceptance fixture
and no layout hints. The owner-accepted ADR-0224, ADR-0230, ADR-0231, ADR-0232
and the #752 scope are unchanged. These are decisions only: no C1 or C2 item,
no Stage C, E or F exit and no application HDFS path is complete, and HDFS
Check, browse, Open, Preview and SQL remain unavailable. The
[research note](hdfs-browse-and-open-path-20261031.md) and the HD
cards of the [storage browser execution plan](storage-browser-execution-plan-20261029.md)
hold the path and evidence plan. The D-H10 issue updates were posted on
2026-11-01: #760, #804, #813, #814 and #788 were retargeted and #850 was closed.

### ADR-0245 work packages — merged commits

| Card | State |
| --- | --- |
| HD-0 decisions and documents | ADR-0245, the ADR-0224 to ADR-0228 prefaces, the research note and the C1/C2 split above merged with the storage browser wave 4 designs in [#939](https://github.com/prisena/prisena/pull/939) (`3c24650c`). The alignment of the remote reading, Connections, Reader and controlled DataNode guides is the change that adds this table. |
| HD-8 acceptance fixture | Merged in [#941](https://github.com/prisena/prisena/pull/941) (`980368ca`): `spikes/hdfs-app-acceptance/`, a loopback-only Hadoop 3.5.0 and MIT KDC fixture with `browse` and `read` profiles, a seeded namespace, audit/atime/RPC/DataNode observation, configuration-only negative switches, guarded teardown and the owner checklist draft. Its [verification record](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-app-acceptance/VERIFICATION.md) is protocol-library proof of the fixture only. |
| HD-2 NN/KDC defensive conformance tests | Merged in [#946](https://github.com/prisena/prisena/pull/946) (`4e55d91d`): deterministic in-process tests with fictitious keys and test-double peers for the RFC 4752 mechanism (T-N1) and KDC acquisition (T-N2). One production refusal came with them: `AcquisitionIo` refuses a matching first PREAUTH_FAILED before the provider's compatibility retry. The tests also confirm the existing protection-key rule: the key in use (the acceptor subkey when present, otherwise the initiator subkey) must be enctype 20 and 32 bytes, with a consistent AcceptorSubkey flag. Evidence: design correctness; earlier normal cohorts do not cover the new code. |
| HD-1 Host acquisition (C1) | Merged in [#955](https://github.com/prisena/prisena/pull/955): finite D-H2 qualification, per-Binding KDC budget and `AuthPaused` (D-H5), ordered KDC failover (D-H7). HD-3 subsequently connected Connection Check; this does not by itself close C1. |
| HD-4 NN metadata and failure distinctions | Merged in [#956](https://github.com/prisena/prisena/pull/956): bounded location-free metadata and exact leaf refusal distinctions used by discovery. |
| HD-11 DataNode transport | Merged in [#957](https://github.com/prisena/prisena/pull/957): the bounded transport component; no application Reader role or file opening follows from it. |
| HD-5 Host discovery Runtime | Merged in [#963](https://github.com/prisena/prisena/pull/963), following [CR-4 #966](https://github.com/prisena/prisena/pull/966): actual owned actors, original funding and joined/retained retirement; HD-6 owns the application composition. |
| HD-3 Connection Check | Merged in [#964](https://github.com/prisena/prisena/pull/964). The [Default key record](hdfs-connection-check-native-verification-20261102.md) and [Master password record](hdfs-connection-check-master-native-verification-20261102.md) retain their exact source/artifact cohorts and limited observed workflows. They do not substitute for Root/browsing, full C1 or Reader acceptance. |
| HD-10 Host file observations | Merged in [#970](https://github.com/prisena/prisena/pull/970): token-free Host observations and original reading-account handoff. Application file activation and Reader wiring remain later cards. |

HD-6 adds opt-in typed Root Check and manual browsing, with original native
activation continuation and synchronous Mount edit fences. The
[owner continuation](hdfs-browser-owner-native-verification-20261104.md)
now records its remaining finite reload/ABA/first-observe, key-version/budget,
minimum-presentation and legacy cases alongside the earlier source-bound
kind/mutation/identity/large-directory workflow. The
[reference checklist](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/LOCAL_ACCEPTANCE.md#hd-6-hdfs-browsing--scoped-owner-records)
retains the separate unrun-cohort and qualification gates; first-window
performance is separately recorded in PR #981. These scoped results do not
close whole C1/WP-H2, enable HD-7 calibration, or implement Reader/Open,
Preview or SQL. Earlier checkpoint paragraphs retain their historical scope;
this ledger and the source-bound records above describe the later increments.
