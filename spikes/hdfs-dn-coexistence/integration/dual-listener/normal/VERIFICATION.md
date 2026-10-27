# Normal NN/DN fixture verification

**H on 2026-10-28 is the first successful finite normal NN/DN shared-storage
cohort.** It completed the ordinary public Java/API writer-reader path and the
controlled GSS DN range reader against the same346300B oracle, then consumed the
normal service stop markers and retired its owned live fixture processes and
private credential state. A–G
remain preserved failures.

This pass covers the exact 105-input V9 owned local Docker/Hadoop3.5 fixture.
Actual native NN20, ordinary TCP reuse, full authentication/source closure,
funding and application acceptance remain false. Public Java stream reuse is a
distinct observed behavior. The wider HDFS delivery task and application gates
remain open; this record does not enable application HDFS.

[verification.json](verification.json) records exact immutable proof, executed
source, input-manifest and sanitized output identities, actual child waits,
cleanup facts and explicit false qualification fields. This ledger and this
page are outside all eight executed 105-input cohorts. Historical source
documents, retained input snapshots and A/B/C/D/E/F/G/H receipts remain unchanged.

## Actual runs

| Case | Executed controller source | Failed observation | Actual retirement |
| --- | --- | --- | --- |
| A | v2 with public javac diagnostics | `normal-service-marker-deadline`; no service exception symbols retained | NN143 after cleanup termination; KDC0 with forced cleanup recorded |
| B | v3 adds bounded public service symbols | Same marker deadline; NN live, fixed NN ports19100/19971 not PID-owned, both known markers0 | NN143 after cleanup termination; KDC0 with forced cleanup recorded |
| C | v4 binds the explicit HTTP Kerberos type | `normal-service-exited-before-marker`; NN naturally exited1 during HTTP Kerberos filter initialization | NN1 without forced termination; KDC0 with forced cleanup recorded |
| D | v5 binds the same finite HTTP credential pair under the core prefix | Same early-exit refusal; retained `InconsistentFSStateException` and FSImage storage frames | NN1 without forced termination; KDC0 with forced cleanup recorded |
| E | v6 explicit NN edits-directory binding | `normal-dual-dn-start`: `actual-loopback-service-listeners-not-observed` after NN/DN CREATE | NN/DN cleanup STOP pipes and wait0; stop markers not consumed; KDC0 with forced cleanup |
| F | v7 moves the existing socket observation before the same checks | Same refusal; actual DN loopback ports19965/19966/19967/19968/36987 | 15 wait0; cleanup STOP pipes but no stop-marker consumption; KDC forced cleanup |
| G | v8 fixes the internal Jetty endpoint and checks the exact five-port set | Both port sets matched; `normal-public-client-refused` with client exit1 | 16 actual waits; client1, all others0; cleanup STOP markers unconsumed; KDC forced cleanup |
| H | v9 adds positive64MiB finite-fixture volume headroom | PASS: ordinary and controlled GSS paths completed on the same real storage/oracle | 16 wait0; no timeout/kill/forced cleanup; NN/DN stop markers consumed; planned KDC SIGTERM0 |

Every case actually compiled the four public fixture sources with
`normal-javac` exit0 and empty diagnostics. A–D each waited14 owned children,
E/F waited15, and G/H waited16. A–G remain failed; compiler and cleanup facts do
not alter those outcomes. H actually observed the full normal consumer and
normal NN/DN stop-marker sequence, with every child exit0 and no forced cleanup.
The planned KDC normal SIGTERM also returned0. Host Docker wait/remove/absence,
private configuration/state removal and source/input/runtime/classes equality
remain separate recorded observations.

`forcedChildTerminationObserved` is true for A–G and false for H.
`allOwnedChildrenExitedZero` is false for A–D/G and true for E/F/H. E/F zero
exits without stop-marker consumption never become normal-stop passes. H's
positive finite scope grants no native/full-auth/source/funding/application
acceptance.

The immutable compact proof identities are:

| Case | Local proof file | SHA256 |
| --- | --- | --- |
| A | `/private/tmp/prisena-dn-dual-normal-a-refusal-verification-20261028.json` | `3fd9a221796a559c073139c1a49b564b8267cd0e3d9df298f9605a3d445ea9b4` |
| B | `/private/tmp/prisena-dn-dual-normal-b-diagnostic-verification-20261028.json` | `415e1ec6e7e786e2589c5be5133342a742930e6e9e387e02cc6ef6ec7bb3bb94` |
| C | `/private/tmp/prisena-dn-dual-normal-c-diagnostic-verification-20261028.json` | `176cc0f1cba778b2ad61280d3a86ad57b1f318b6479171b1c746e0b4ef62336f` |
| D | `/private/tmp/prisena-dn-dual-normal-d-diagnostic-verification-20261028.json` | `ae1d777fd188b80c01b9ed37bafe38cdd790f1a06f2c601ba4b832aea77f1df8` |
| E | `/private/tmp/prisena-dn-dual-normal-e-diagnostic-verification-20261028.json` | `cbcc79808055153289cc72ac4ca63da30c51d16cbfd726007997780c8904eef7` |
| F | `/private/tmp/prisena-dn-dual-normal-f-port-verification-20261028.json` | `dfbff971df6f48402c276622a3692b9ed98ac88751be59625bde192009e7c73a` |
| G | `/private/tmp/prisena-dn-dual-normal-g-write-verification-20261028.json` | `b27a0a5aa13877e2b78b55e0b766c576862a4c145bc7ce3bc7be4027cf648bfb` |
| H | `/private/tmp/prisena-dn-dual-normal-h-root-verification-20261028.json` | `ebf77adc7b1558ba4d652dcf52e59464e8c321fc62ac0f90dc0216bffd356b05` |

## Corrected interpretation of B

B retains a bounded, flattened list of public exception names and frames. It
does not retain exception-to-frame or cause-chain boundaries. The preliminary
hostname interpretation in the original compact B proof is preserved as
history and is superseded by the [exact pinned-source investigation](debug-upstream/README.md):
`MetricsSystemImpl.getHostname` catches the `getLocalHost` exception and falls
back to localhost. The separate `HttpServer2.Builder` expression at509–511
reads the authentication type without a null check. `DFSUtil` leaves the
builder's default `hadoop.http.authentication.` prefix unchanged, while the
explicit default-free configuration omitted its `type` property. The
unexecuted hostname candidate was held and was never adopted.

C changed only `hadoop.http.authentication.type=kerberos`, matching the
existing HTTPS/SPNEGO intent; the controller/cohort changes only bound that
configuration and its hash chain. C no longer recorded the previous null
dereference, but still failed: the NN naturally exited1, and the retained public symbols include
`HttpServer2.start` and `KerberosAuthenticationHandler.init`.
That original C observation was limited to flattened symbols. A later frozen
source investigation (`69d3fdf1c8fb1336d93184b95b481495a3b44640f860121edb5b22f8df8bd510`)
separately established the selected HDFS initializer's core HTTP property map.
`KerberosAuthenticationHandler:148` rejects a missing/empty principal before
its keytab checks. The fixture had not supplied that registered filter's core
HTTP credential pair; separate NN/`dfs.web.*` SPNEGO fields do not fill it.
This later source interpretation supplements C's immutable observation and does
not reconstruct cause boundaries from adjacent exported frames.

C's executed configuration SHA256 is
`874a6d4698af9cccca61ff20bf9607c008df4579476faf3262efa9e3b069ad14`.
Its sanitized result SHA256 is
`d39fb36efee639e4c50559c8c1f7d404db7a8431ad2d9a999fcd998a79ae39a7`,
and its host controller result SHA256 is
`dfbd61d85a2d902504ac57ace9e6b6a95da1ba66f6004f10751c4c3241b9ca6b`.
The ledger records their lengths/modes and the full executed source identities.

## D: actual HTTP credential-pair follow-up

D executed controller v5 (`c40c35607e3f822b65f6d1cccb35fe3e8e4f9a00ca670b45a191ec7ee6450f6d`)
with configuration SHA256
`625ee08d5856c4b74cfcbbdfbf9ae7391af109d2ff22ac9c4cc22fa9fa6bb688`.
Only the existing HTTP principal/keytab references under
`hadoop.http.authentication.kerberos.*` and the corresponding hash bindings
changed from C; the other101 input identities were unchanged. No hostname,
identity, network, deadline or privacy change was introduced.

D's NN naturally exited1 before its create marker. Its bounded public symbols
retain `InconsistentFSStateException`, `FSImage.recoverStorageDirs:394` /
`recoverTransitionRead:245`, `FSNamesystem.loadFSImage:1296` /
`loadFromDisk:838` and `NameNode.loadNamesystem:822` / `initialize:909`.
No HTTP filter frames were retained in D's bounded list. This does not prove
that every possible HTTP cause is absent. The next exact storage cause is under
source investigation; the symbols do not establish a path, permission or
configuration explanation. DN and client remained unstarted.

D's sanitized fixture result SHA256 is
`5f2d06bca6c1a55c9117d3d7925b0acddae43f6f8ed926e0f20bd32c3d999ee2`
and its host controller result SHA256 is
`1e6ed778325e74656d55f2087b633e8d9150a04d8913977949f474f1a35f4c63`.
All14 children were actually waited. KDC0 was the only forced-termination
cleanup record; NN1 was a natural failure. Compiler/cleanup observations remain
separate from the failed bootstrap. Exact lengths, modes and source identities
are in the ledger.

The original A/B/C ledger v1 remains preserved at
`/private/tmp/prisena-normal-verification-ledger-20261028-v1-files`, including its
original source-freeze packet SHA256
`0cff5d05665b61a509ff0b75f1e523ca3a203f72aedeb6cac9c6ff7d5407d086`.

## E: actual listener-set refusal with a missing observation

E executed controller v6 (`4382184bd6f792fd4113dfa98d64780938e60d0a1d9a9dfaa0805675b116163f`)
with its exact configuration identity recorded in the ledger. Both NN/DN CREATE
markers were observed, then the unchanged immediate DN port-set check refused
at `normal-dual-dn-start`. Only the NN socket snapshot survived: V6 assigned the
DN snapshot after the check, so the failed check prevented its retention. No
actual extra or missing DN port can be recovered from that receipt. A source
showing an internal Jetty listener does not replace the absent E observation.

All 15 children actually waited and exited0. NN/DN received cleanup STOP pipes
and returned0, but cleanup did not consume the expected stop markers. KDC forced
cleanup remains true. Therefore this is a failed normal run with successful
resource retirement; normal service stop, storage coexistence and client/native
acceptance remain unqualified. The client never started.

E's sanitized result SHA256 is
`00e7df0e6a319b5e51d2ba9f8633677769edfe964bda6ebaea6f1323cf40c248`
and its host controller result SHA256 is
`f19217b42c872da66eaf865a62bd2f185e2fd7b2d1f5a094f9847f9370efc041`.
A separately reviewed observation-only follow-up can record the exact same
socket snapshot before the exact same checks. This ledger changes no expected
port set, configuration, timeout or success predicate and executes no follow-up.

The A–D ledger v2 and its source-freeze packet remain preserved at
`/private/tmp/prisena-normal-verification-ledger-20261028-v2-files`; the packet's
SHA256 is `263a233625a5db9581b609b9dca57d29e4121ef82a7e332150f970ae642131ad`.

## F: actual five-port DN observation

F executed observation-only controller v7
(`c2e6c63e49d60365c9ec913ec943496d747a34cb1485af2eaa03f62127427ffc`).
Only the existing socket snapshot assignment moved before the unchanged checks;
configuration/cohort and the expected DN set19965/19966/19967/19968 were unchanged.
NN owned the expected loopback TCP listeners19100/19971. DN actually owned five
loopback TCP listeners:19965,19966,19967,19968,36987. The four-port predicate
therefore refused, and the client never started.

The exact endpoint source packet
`cbed310d02aeb5c23ca60ee9963e4ca3c0af201584ac1c42ad8bce1e6ccc186c`
inventories the separate internal Jetty listener. F's actual extra listener is
consistent with that source; this does not manufacture E's missing snapshot or
qualify storage coexistence/read behavior. F's sanitized result SHA256 is
`c70bd8677a41310f3e99abef620c19202bbce7b72e29335a4709c8376e383cc2`,
and its host controller result SHA256 is
`c6b46ac69365166af05d988402d8ff60c60476f11e2f56e9f0d4a779c74b1c9d`.

All 15 children actually waited/exited0. NN/DN cleanup STOP pipes and wait0
remain separate from consumption of the expected stop markers: only CREATE
markers were observed. KDC forced cleanup remains recorded. No normal-stop,
storage/client/native/application acceptance follows. Any later V8 endpoint
configuration or expected-set adjustment belongs to a different reviewed input
cohort; this ledger does not execute or accept it.

The A–E ledger v3 remains preserved at
`/private/tmp/prisena-normal-verification-ledger-20261028-v3-files`, with original
source-freeze packet SHA256
`e76aa90a8ded2247506d97f1b3a0d2a8af68c7f2842ac6483e3f126bbd6067de`.

## G: exact endpoints matched; public client failed

G executed controller v8
(`b5034dcad3d110cdc266254899d67d31ea07e8dc27dc8aef8936e6b045fed484`)
with configuration SHA256
`a019eb416c80fe716d026b3ba13195a17fa91f2e92c946edf229c98d2b149bbc`
(7203B). Its actual listening socket sets matched exactly: NN19100/19971,
DN19965/19966/19967/19968/19969, all IPv4 loopback TCP. Established connections
in the PID-owned snapshot are distinct from state0A listeners and are not
counted as additional listening ports.

The client then started and exited1 at `normal-public-client`; the controller
recorded `normal-public-client-refused` and published no accepted public consumer
result. DN retained public `DiskChecker$DiskOutOfSpaceException` and
`RoundRobinVolumeChoosingPolicy.chooseVolume:124/:93` symbols; the client
retained `EOFException`/`RemoteException`. Actual available bytes were not
observed. A source investigation is comparing the Java storage fallback/reserve
policy with the existing 384MiB state bound; neither an exact final cause nor an
available-byte measurement follows from these flattened public symbols.

All 16 children actually waited: client1 was the only nonzero exit. NN/DN cleanup
STOP pipes and wait0 still did not consume expected stop markers. KDC forced
cleanup returned0. These facts leave normal shutdown/coexistence/read/native
and application qualification false. No complete stock write/close/readback or
GSS range-read result was accepted. Any later V9 source candidate is a separate
reviewed input cohort and is not executed or accepted by this ledger.

G's sanitized result SHA256 is
`042183c9578c065f6ae26354b7858323500678a61ada7ba877ca216cc9129e48`,
and its host controller result SHA256 is
`8e62d6f4375a4659c4989c2411cd8387b932d1fee87ba3e725144462f506a316`.
The A–F ledger v4 remains preserved at
`/private/tmp/prisena-normal-verification-ledger-20261028-v4-files`, including
source-freeze packet SHA256
`d8995f36290b1eccc0d9439960f9e7245a3a6149ba9f496b957dfb0e0698c7e6`.

## Later G source interpretation and H's finite pass

The separate frozen volume-source packet
`e57815c7872e00c160ef38528c5e3f35289fe32e49026740d4d2feb2bd90bc4a`
now supports G's finite-fixture configuration interpretation. The selected Java
fallback for
`dfs.datanode.round-robin-volume-choosing-policy.additional-available-space`
is1073741824B, or1GiB (`DFSConfigKeys:1220–1225`).
`RoundRobinVolumeChoosingPolicy.setConf:62–65` uses this fallback even with
`Configuration(false)`; `chooseVolume:110–114` requires available bytes to
exceed the requested block plus that additional headroom. The fixture's total
state ceiling is402653184B (384MiB), already below that additional-space default.
This source/cap mismatch supports a correction. It does not supply an observed
G free-space value or reconstruct its exception cause boundaries; G's original
`measuredAvailableBytes=null` remains unchanged.

H's single setting is positive67108864B (64MiB) additional headroom, retaining
the real strict space predicate. It is private-fixture configuration, not a
production-cluster storage policy. All state/memory caps, endpoint/resource
bounds, deadlines, roles, credential and privacy settings remained unchanged.
H executed controller V9 SHA256
`b34fa7a09b303aaec9037511e1290cc5366160412c896a2fd5043f1d8c0d461f`,
configuration SHA256
`4968fff74411d5445f4caededef4b72e7ce83ff8b2d205b05e93a87e803f7616`
(7301B), and105 inputs totaling5060179B before the manifest.

The public ordinary path wrote and closed the file, performed sequential,
positioned and readback checks plus public stream reuse, and observed6 real
blocks for the346300B oracle. The controlled GSS path used one connection for5
range groups:7 real block READs,7 ACK writes,14 packets and9 CRC chunks, followed
by clean EOF and close. Its max received token was503B. The ordinary writer,
filesystem close and login logout returned; no uncertain ordinary close was
reported. These are actual positive consumer observations, not source-only
claims or ordinary TCP-reuse qualification.

All16 actual child waits returned0 with no timeout/kill/forced cleanup. NN's
`STOP_JOIN_RETURNED` and DN's `SHUTDOWN_RETURNED` markers were consumed before
wait. KDC followed the planned normal SIGTERM path and returned0. Docker exited0
without OOM; actual wait/remove/absence and private state/configuration cleanup
succeeded. Source/input, compiled consumer classes and runtime identities were
unchanged before/after. The exact public class origins are in the ledger: NN
and ordinary client use stock Hadoop/JDK classes; the DN loads the controlled
server/receiver JARs and paired module overlays from their bound inputs.

H's sanitized result SHA256 is
`aa82d6aa71fa6c75bfe1d666314afcd2d7e9c68079582736edfd375e7aee6644`,
and its host controller result SHA256 is
`775d3a26ebfc1d773792b451490a40f4098651395fb3d296d0db5417213d37d8`.
All six broader flags remain false: actual native NN20, ordinary TCP reuse,
full authentication, full source/native closure, funding, and application
acceptance. This is the first successful normal fixture slice and leaves the
wider HDFS delivery task open.

The A–G ledger v5 remains preserved at
`/private/tmp/prisena-normal-verification-ledger-20261028-v5-files`, including
source-freeze packet SHA256
`b0319c5fcf8845eb96a44272e9e39754e064186bc49213baee05606daae8e6e5`.

## Why bounded diagnostics remain

The source-only fixture intentionally keeps limited, sanitized bootstrap
observations after every owned child has actually been waited and before its
private state is deleted. This lets a failed normal startup be investigated
without recovering raw service/authentication logs or changing pass criteria.
Per NN/DN/client role it retains at most64 public exception names,128 public
frames and64 logger class/level observations, scanning at most4MiB. Raw log
identities contain only byte counts and SHA256 under the existing16MiB/file
bound. Public frames contain only allowlisted class/method names and source
basenames/line numbers; no messages, arguments, paths, configuration values,
credentials or tokens are exported. A bounded64KiB live NN marker prefix
shares the NN scan budget. It reports only fixed marker counts, fixed PID-owned
ports and whether the process exited.

Only the annotation-disabled public-source javac phase may separately export
its two bounded diagnostic streams (at most1MiB each). A/B/C/D/E/F/G/H produced empty
streams. A predates service-symbol retention; its removed private service logs
cannot now be recovered. Diagnostics do not repair startup, prove an absent
error, reconstruct cause boundaries, or grant production source/credential
handling authority.

## Add the next actual case

Append one case to `verification.json` from its immutable compact proof and
sanitized fixture/controller receipts, with the exact executed sources,
manifest, output identities, waits, signals and cleanup outcome. Preserve prior
case facts and proof hashes. Add later source interpretation separately, with
its exact source packet identity. Update the latest-case prose and explicit
qualification fields only to match real observations. A new source, compiler
success or clean resource removal alone cannot close the normal coexistence
or application acceptance gates.
