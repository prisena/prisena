# Controlled JDK metadata prototype: selected finite plan

2026-10-27. The owner directly answered “允许受控 JDK 有限原型（推荐）” in
[the runtime-boundary choice](https://github.com/prisena/prisena/issues/830#issuecomment-6438634403).
This permits the isolated prototype below. It does not adopt a production JDK,
change the application dependency graph, authorize deployment, relax the selected
protection policy or qualify full authentication. [The prototype task](https://github.com/prisena/prisena/issues/832)
tracks the finite result. Internal API/build/limit choices below are selected under standing
implementation delegation, not separately invented literal human answers.

## Selected interface and scope

Use exact OpenJDK17u commit20a272cada273ceeec432dc027ddb62a93304143, tag
jdk-17.0.18+8. Preserve the original source notices and retain the unsigned-tag
limitation. The two eventual changed source files are InquireType.java in
jdk.security.jgss and Krb5Context.java in java.security.jgss. Append the prototype
selector PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1 without changing existing
members/order. The existing public ExtendedGSSContext Object bridge passes this
name to the mechanism; no new public carrier, module export/opens, JNI, provider
registration or private-field access by the caller is selected.

The eventual provider case returns a fresh int[9] only for its actual completed
acceptor context. These are non-secret observations associated with the same
retained context, not authentication, readiness, expiry, source or funding grants.

| Index | Meaning |
| ---: | --- |
|0|Schema version1|
|1|Phase1: GSS established only; no SASL readiness assertion|
|2|Side1: acceptor after an actual side check|
|3|Actual selected context protection-key enctype|
|4|Actual selected key byte length|
|5|Actual keySrc:0 session,1 initiator subkey,2 acceptor subkey|
|6|Direct stored context-state flag subset|
|7|Non-acquiring effective context-state flag subset|
|8|Whether a delegated credential already exists,0 or1|

Read actual key type/length/role and the already-created CipherHelper's matching
type inside the owning provider. Do not construct a helper/key, clone/export key
bytes, return a key/context/credential/name handle, or invoke delegation/acquisition
getters. Require a completed acceptor, existing coherent key/helper, positive
actual type/length and known role; absent/incoherent facts refuse with UNAVAILABLE
and fixed non-secret text. Preserve the existing pre-context NO_CONTEXT guard.
A method-local borrowed key-array reference, if needed to read its length safely,
never becomes retained provider state or a returned alias. No secret copy is made.
Concurrent context mutation/disposal is outside this caller-confined prototype.

Report stored DELEG/MUTUAL/REPLAY/SEQUENCE/CONF/INTEG at their selected bit positions.
Effective replay and sequence both use the provider's actual OR coupling;
effective delegation is conservative if stored delegation or an already-held
credential exists. The frozen Kerberos provider does not support anonymity.
Stored bits are observational, not an additional InitialToken request-bit policy.
ADR-0225 requires actual effective services, not invented equality to client
checksum bytes. A later strict consumer requires effective mask0x3e, forbids0x41,
requires no delegated credential, actual20/32/known role, and separately validates
complete source/target names and the standard mechanism on that same context.
No InitialToken or ordinary crypto/selector behavior changes are selected.

The primitive result payload is36bytes. This is not a Java heap-size, repeated-
retention, provider/native allocation or payment proof. Existing JDK wrapping
internally uses reflection; this prototype adds no reflective/private access and
does not claim the entire unchanged JDK implementation is reflection-free.

## Implementation and genuine test sequence

1. Preserve and hash the finite original source/license set, exact derivative
   patch and preparation output. Initially both prepared variants remain
   byte-identical originals. Compile an unmodified source control before claiming
   toolchain compatibility; preserve its exact diagnostics and emitted class set.
2. Run a genuine public enum/selector probe expecting the new member against the
   unmodified control. Only an observed missing-member failure qualifies this
   red. A compiler/controller setup failure is separate evidence.
3. Append only the enum member after that red. Re-run selector membership/order,
   actual module/resource-origin and class/source stability checks. At this stage
   Krb5Context remains unchanged and the successful metadata case is absent.
   No provider/context construction, credential API, authentication or services
   belong to this first build/API slice.
4. Freeze a separate owned healthy20-only context fixture and its exact
   credential/source/resource/cleanup cohort before any authentication execution.
   A real established-context query that returns UNAVAILABLE because the case is
   absent supplies the next feature red. Add the selected case only after that
   observation; never fabricate STATE_DONE, a credential/context, provider result
   or private test hook to force the successful path.
5. Exercise the same real context's positive inquiry and the normal RFC4752
   auth-conf exchange required by the original published proposal: consume the
   final empty client response, protect the layer offer/selection with integrity,
   select only confidentiality, then exchange one confidential application record.
   Observe fresh metadata, identities/mechanism, actual message properties, peer
   limits and ownership. A bare GSS wrap/unwrap is a narrower prerequisite.
   This finite mechanism proof does not qualify stock-client/HDFS coexistence or
   application acceptance. Preserve actual failures and normal cleanup; no old
   result is relabelled as a later protocol pass.

The stopped abnormal SASL validation remains stopped and unqualified. No malformed,
tampered, replayed or reordered authentication sequence, sanitizer retry, or
rephrased version of that validation belongs to this prototype. A healthy
unsupported-metadata query is a public feature check, not a replacement for that
gate. A new positive result cannot complete the stopped qualification task.

## Build and artifact cohort

The cached linux/arm64 compiler image is
sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775,
Temurin17.0.18+8. Revalidate its pinned tools, modules and release before/after;
raw installed classes, recompiled originals and derivative classes are distinct
artifacts. Source resemblance/version labels are not Temurin build equivalence.
No pull, floating rebuild or full JDK rebuild is selected.

Use separate roots containing exactly one source per module; compile against the
same installed system with spaced -source 17 -target 17 --system arguments,
-proc:none and -implicit:none. No module descriptor, external JAR, ambient
classpath/configuration or old replacement class enters the build. The predicted
output is five Krb5Context classes including its existing nested/anonymous
classes plus one enum, subject to actual original-control confirmation. Reject
unexplained output. Preserve original diagnostics; any narrow upstream warning
exception requires source-bound review, never silent blanket suppression.

The owned compiler uses an explicit absolute Docker executable/local Unix socket,
fresh empty config, exact-image inspect, network none/read-only/pull never,
timeout entrypoint, empty child environment and approved-input-only independent
read-only snapshot. No user credentials or whole worktree is mounted. Selected
initial bounds are4MiB input,64MiB owned output,768MiB container memory,2CPUs,
128PIDs,64MiB temporary filesystem and1MiB bounded logs; exact controller/storage
implementation and timeout are recorded with the actual run. Stop/wait/remove
and explicit owned-container absence are required; generic inspect failure is
uncertainty. Preserve ownership/command/cleanup records even on failure.

The current source inventory is finite, not a complete JDK source/mode/build or
native closure. Full original archive inventories, source/vendor equivalence,
distribution/support and ordinary-client compatibility remain separate adoption
gates. No application HDFS capability follows from source or compiler checks.

## Current finite implementation evidence

The [excluded source/build guide](../../spikes/hdfs-jdk-metadata/README.md) now
records phase A: exact source preparation, the appended enum and public
selector/module-resource probes. Original and modified controls each emit six
classes; the five context classes remain byte-identical and the successful
metadata case is still absent. Writer and independent parent replays agree on
all14 current inputs, classes and module JARs, with actual owned compiler cleanup.
No GSS factory/context, credentials, authentication or service is constructed.

Strict compilation first stopped on138 original internal-proprietary warnings;
that prerequisite failure and a separate diagnostic-parser setup failure are
retained, not labelled feature reds. Only the unchanged original context source
has a reviewed diagnostic exception: -Xlint:all remains on, all138 complete
source/line/caret diagnostics are required and identical in both variants. The
enum and owned consumer retain -Werror and no diagnostics. A genuine original
selector-missing red then precedes the enum-only green. These checks establish
source/build/API linkage only; task completion still requires the later genuine
healthy-context metadata branch.

The [healthy-context fixture](../../spikes/hdfs-jdk-metadata/positive/FIXTURE.md)
now supplies step4's actual missing-feature RED. Its exact phase-A module JARs
run with the unchanged context source. Both genuine public contexts establish;
complete names, mechanism, sides and required effective services match, then the
acceptor inquiry returns UNAVAILABLE (major16/minor-1), never a metadata value.
Three processing calls carry976 aggregate token bytes. All eight actual children
exit0 and are waited; private state is removed afterward, and Docker wait/remove/
explicit absence completes. The122 source/artifact inputs, core14, tools and
emitted consumer classes remain stable. Compact hashes and limits are in the
[verification record](../../spikes/hdfs-jdk-metadata/positive/healthy-red-verification.json).
The harness passes only its expected failing-query observation. The handler was
absent at that RED; metadata GREEN, protected exchange, SASL/HDFS and full
authentication remain unqualified by that run.

The selected31-line provider case is now implemented after the real RED and
passes its [separate compile-only cohort](../../spikes/hdfs-jdk-metadata/metadata-build-verification.json).
Removing the exact insertion restores every original context byte. Original and
derivative compiles preserve all138 original diagnostic tuples under the exact
line map; nested classes and the enum are unchanged. Final replay B has stable
source14, classes/JARs and actual owned-container retirement, and matches the
prior run's artifact bytes. It constructs no GSS context or successful metadata
inquiry.

Step5 now passes in the separate [healthy GREEN fixture](../../spikes/hdfs-jdk-metadata/green/README.md):
the actual same acceptor returns [1,1,1,20,32,1,62,62,0], four independent arrays
remain coherent through caller-result mutation and one confidential public
32-byte message, and both actual MessageProp results satisfy the selected checks.
Only key role1 is observed. Three handshake calls carry976 aggregate bytes; the
single wrapped message is104 bytes. All eight child PIDs exit0 and are waited;
source17/core14, tools/classes/modules and actual KDC loopback ownership match.
Private state is removed after waits, and owned Docker wait/remove/explicit
absence completes. Full hashes and the actual root audit are recorded in the
[GREEN verification](../../spikes/hdfs-jdk-metadata/green/verification.json).
This resolves the finite metadata feasibility question after publication/review;
full authentication, all roles/expiry/funding, ordinary coexistence, complete
runtime/native closure and application/runtime adoption remain separate gates.

The [original published prototype question](hdfs-gss-provider-options-20261027.md#reviewable-next-action-and-later-evidence)
also required a standard RFC4752 auth-conf positive exchange. The preceding GSS
GREEN is a narrower result and did not execute layer negotiation. This scope
omission was found before asking the owner for runtime adoption; the existing
authorization covered completing the missing normal protocol item.

The [normal RFC4752 fixture](../../spikes/hdfs-jdk-metadata/rfc4752-positive/README.md)
now supplies that separate result on the same genuine contexts: an actual final
null client GSS result produces the empty SASL adapter response; two integrity-
only4-byte layer messages select0x04; absent authzid maps only to the checked
actual principal. Server/client receive maxima65536/32768 bound opposite wrapped
tokens, excluding the4-byte application prefix. Actual plaintext limits are
65455/32687. Two control tokens are44 bytes each; one32-byte confidential message
is a104-byte token in a108-byte RFC4422 record. Three metadata queries remain
coherent with[1,1,1,20,32,1,62,62,0]. Source22/core14 and actual artifacts/PID-owned
loopback sockets match; all eight child PIDs exit0 and are waited before private
state removal and owned Docker wait/remove/explicit absence. Its
[verification](../../spikes/hdfs-jdk-metadata/rfc4752-positive/verification.json)
binds the distinct source/cohort and actual root audit. This manually driven
normal mechanism proof is not stock SaslClient/Hadoop success-PDU interoperability,
full authentication, adverse validation, funding or runtime/application adoption.
