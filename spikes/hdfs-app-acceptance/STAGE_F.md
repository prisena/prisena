# HD16 owned-fixture tools

> Current source entry (2026-11-08): the default-off
> `hdfs-reader-test-barriers` App/Worker feature and explicit
> `PRISENA_HDFS_READER_ACCEPTANCE=1` frontend are implemented. The historical
> tooling execution and pending plan/validator statements below keep their
> original 2026-11-06 scope; they are not current Runtime or native authority.
> Use [the current Reader boundary](../../docs/HDFS_READER.md#current-implementation-boundary)
> and [the paired-native checklist](../../docs/LOCAL_ACCEPTANCE.md#hdfs-finite-stage-f-current-paired-native-gates)
> for the implementation and outstanding acceptance. Native acceptance is pending.
>
> The actual fixed Reader probe has seven syscall results: NN/GSS DN TCP
> positives, KDC TCP, KDC UDP-connect-only (no datagram), stock DN TCP, DNS TCP
> and a read-only/no-follow canary open without reading. Require real outside
> reachability and valid DNS query/reply controls before/after; only EPERM or
> EACCES is a denial. The old six-target validator cannot independently qualify
> this seven-result native observation. Actual descriptors sequentially reuse
> the original paid capacity; no extra allowance, lane or endpoint grant exists.

The coordinator executed the tooling against the existing owned read fixture on
2026-11-06: Java compilation/install and all five mutation → immediate restore →
next-case transitions passed. This is **tooling live execution only**;
`nativeAccepted: false`. No Source or Some profile is qualified. The 15 barrier
cases, actual Reader publication/isolation, B-HD33/B-HD39 and native performance
remain PENDING; no Runtime barrier or application transport was added.

The host entry is `stage_f.py`. It reuses the existing private state ownership,
0700 mode and marker checks from `acceptance.py`, then matches the recorded
`read` profile and run ID to the labelled container and its original input
profile. `install` copies only two new acceptance sources to a content-addressed
container `/tmp/prisena-hd16-<digest>` and compiles the separate
`prisena.acceptance.AcceptanceStageF` class against the already pinned classpath.
It does not load code into, restart or reconfigure NameNode, DataNode or KDC.
The original input snapshot, helpers, controlled DataNode classes and client
keytabs remain in place.

## Exact fixture scope

`prepare oracle.parquet` or `prepare oracle-copy` creates one fresh disposable
root, `/acceptance/alice/hd16-owned-<first 24 hex SHA256(runId)>`. It refuses an
existing root or existing recorded state. Only the selected fixed target,
`.hd16-owner` and temporary `concat-tail` are allowed in that root. The marker
must match the original run ID; the root must be alice-owned mode 0700, and
unexpected entries or symlinks refuse. No arbitrary HDFS path is accepted.
The Java helper repeats the run/root binding and path/marker checks, and never
uses recursive deletion.

The baseline bytes are the fixture's immutable original `/input/oracle.parquet`,
346,300 bytes, SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The existing `/acceptance/alice/oracle.parquet`, `oracle-copy`, Bob's files
and repository `test-data/prisena-demo.parquet` are not mutation targets.
The native application must open the printed disposable target for these cases.

| Operation | Deterministic mutation |
| --- | --- |
| `append` | append the oracle's first 4,096 bytes |
| `truncate-regrow` | truncate to 262,144 bytes, await recovery at most 30 seconds, append the original suffix; final bytes/length match the oracle |
| `overwrite` | overwrite with equal-length oracle bytes with the first byte toggled |
| `recreate-aba` | delete the selected file, recreate original bytes, restore its previous mtime/atime before observing; fileId/block vector must expose ABA |
| `concat` | create one 65,536-byte source from the oracle prefix, then Hadoop `concat` into the target |

Every Java operation has a 180-second process deadline (truncation recovery
has a separate 30-second bound). No retry loop, token replacement, WebHDFS,
gateway or application whole-file-open workaround is introduced. The Java
helper's bounded full-file read is solely an internal fixture hash oracle.
The executor shares the existing fixture control lock with a nonblocking
acquisition; busy control work refuses instead of waiting indefinitely.

Before/after reports retain the complete content witness: fileId, length,
mtime and ordered pool ID / block ID / generation stamp / offset / length
vector, plus SHA-256. They also retain atime, owner, group, permission,
replication, block size and closed/corrupt flags. Tokens and ticket bytes are
never emitted. Hash reads are internal DataNode activity and normally leave
their atime changes visible. They must not be counted as application reads.

The private `/state/obs/hd16-owned.json` journal saves intent before mutation,
including partial failures. One mutation requires restoration before the next.
`restore` removes only the known concat tail, restores exact oracle bytes and
recorded file facts, then hashes and resets atime at the end of restoration
after the native observation window has closed. It preserves an existing
matching prefix by truncating appended/concatenated tails where possible.
A changed fileId or block vector cannot be restored: the report gives explicit
`identityDifferences` and still requires exact content and all other baseline
facts. Failed restoration reports `restored: false`; it never becomes PASS.
A failed prepare with no captured baseline refuses automated restoration and
requires coordinator recovery of that disposable root. State is never silently
adopted or deleted.

## Coordinator commands

Run from the repository root, on the already-running owned read fixture:

```sh
S=spikes/hdfs-app-acceptance/stage_f.py
A=spikes/hdfs-app-acceptance/acceptance.py
python3 -I -B "$S" install
python3 -I -B "$S" prepare oracle.parquet
python3 -I -B "$S" state
```

Stop if installation/prepare fails. Retain the live executor reports; a passing
mocked unit suite does not replace the coordinator run.
Keep the exact sources and `packetSha256` with the report. Optional
`--state-dir` and `--docker` go before the subcommand.

Once real Runtime hooks and the source/profile gates exist:

```sh
python3 -I -B "$A" observe mark hd16-case-start
# Human/coordinator starts the native Open on the printed disposable path.
# Await a real, identity-bound Runtime reached hook (NOT IMPLEMENTED).
python3 -I -B "$S" append
# Release that same real hook exactly once (NOT IMPLEMENTED).
# Await actual terminal refusal/drain/reap and verify no publication.
python3 -I -B "$A" observe mark hd16-case-end
python3 -I -B "$S" activity hd16-case-start hd16-case-end
python3 -I -B "$S" restore
python3 -I -B "$S" next-case
```

Repeat once for each operation/hook pair. The activity report pairs existing
audit/RPC/KDC/namespace-atime/DN observations with DN clienttrace byte totals,
maximum call bytes and counts by origin and port. Internal helper login/hash/
write traffic is distinct from external application activity. Atime alone is
not origin-qualified; retain internal activity and do not attribute all atime
movement to the Reader. Obtain the actual Reader's 25 named counters and
Host completion/reap evidence separately. Missing clienttrace bytes cannot
prove zero bytes; missing logging/rotation must remain a limitation.

Mutations can be tested/restored independently before native hooks exist,
but that is fixture-tool evidence only. No barrier is implemented by this
packet. The Runtime lead confirmed none exists in the current packet; no
filesystem JSON polling, new application FD/lane/task or hidden RPC is added.

## Machine-readable pending matrix and barrier contract

Create a coordinator-owned non-secret binding JSON with exactly these fields:
`sourceCommit` (actual 40 hex commit), `buildId` (actual 16 hex BUILD_ID),
`workerSha256` and `cohortSha256` (actual 64 hex digests), and
`feature: "hdfs-reader-test-barriers"`. The feature name is a pending contract,
not an implemented build option. The cohort digest must identify the actual
selected source/target/artifact/fixture cohort; fixture profile alone is not
complete qualification.

```sh
python3 -I -B "$S" plan --binding /tmp/hd16-actual-binding.json
```

The plan always emits `status: pending_runtime_barriers`,
`hookContract.implemented: false` and `nativeAccepted: false`. Its finite
matrix contains five mutations at each of `after_initial_observation`,
`between_ranges`, and `before_final_fence`. Hook identity includes case,
operation, full source-witness digest, source/build/Worker/cohort/feature,
hook and completed range ordinal (zero for initial observation). Reached
means relevant work has joined and the stated boundary is held. Release must
match that identity once within 60 seconds. Cancel, EOF, timeout or identity
mismatch must drain/refuse. Selection and funding of a real bounded hook
transport remain a separate Runtime/coordinator gate.

## B-HD33 record validation

`validate-probe --binding /tmp/hd16-actual-binding.json /tmp/hd16-real-probe.json`
checks a real coordinator-captured `hd16-reader-probe-v1` record. Required
fields are `binding`, `role: "hdfs-reader"`, `seatbeltApplied: true`,
`defaultBuild: false`, `outsideReaderStockDnReachable: true`,
`outsideReaderCanaryReadable: true`, `outsideReaderDnsSocketAllowed: true`,
and `results` with exactly:

- `namenode` target `127.0.0.1:18020` and `gssDataNode` target
  `127.0.0.1:19868`: `outcome: "allowed", osResult: "connected"`.
- `kdc` target `127.0.0.1:18088`, `stockDataNode` target
  `127.0.0.1:19866`, `dns` target the actually tested numeric resolver
  address with port 53, and `canary` target the actual absolute owned canary
  path: `outcome: "denied", osResult: "EACCES"` or `"EPERM"`.

An unreachable port (`ECONNREFUSED`) is not a Seatbelt denial. Do not enable
stock publication by restarting/rekeying the current fixture. If it is absent,
this case remains pending. The coordinator must run the actual Reader role
under its actual Seatbelt profile outside the command sandbox after the full
test-feature build, confirm all prerequisites, capture genuine syscall results,
and review them. This script only checks record consistency and always emits
`nativeAccepted: false`; it cannot authenticate a record or turn an ordinary
child into Reader isolation evidence.

## Checks and remaining gates

```sh
python3 -I -B spikes/hdfs-app-acceptance/test_stage_f.py
git diff --check
```

The tests use in-memory adapters and one private unittest temporary directory.
They run no subprocess, Docker, Java, network, credentials or fixture service.
They cover path/run/ownership/profile refusal, whole-witness changes with
equal-byte ABA/regrow, partial mutation, restoration failure, explicit case
reset, pending plans, probe binding and origin-qualified DN byte parsing.

Still unrun: full feature/default-build isolation checks; actual source/transport/caller/
original-payment/cohort qualification; B-HD31/B-HD33/B-HD39 native workflow;
T-N5 ERROR_ACCESS_TOKEN no-token-refresh/no-retry evidence; B-HD44 performance
and original owner retirement/counters. Real sleep/wake is owner-skipped and
vault lock is owner-declined; neither is passed or requested by these tools.


## Coordinator tooling evidence — 2026-11-06

Run ID `20261102-151831-812161`; only disposable target
`/acceptance/alice/hd16-owned-e7b151b11d56b851f93c88e1/oracle.parquet` was mutated.
Host reports are in `/private/tmp/prisena-storage-completion/hd16-live-tooling-20261106`:
for each of `append`, `truncate-regrow`, `overwrite`, `recreate-aba`, `concat`,
`<operation>.json`, `<operation>-restore.json` and `<operation>-next.json` record
mutation, verified restoration and next-case readiness. FileId/block-vector
identity differences remain recorded; content restoration does not erase them.
Original seeded oracles, keytabs and saved vault were untouched.

Docker cp returned not-found for the existing tmpfs destination. The coordinator
verified both source SHA-256 values, streamed the exact bytes with argv-only
`docker exec -i`, and compiled/installed the separate Java class successfully
with `serviceRestarted: false`. The installer now includes a bounded (256 KiB per
source), SHA-verified stdin fallback, exact destination allowlist and temporary
file cleanup; every copied file is verified before executor invocation.

The first prepare failed before mkdir (Java stat confirmed the target absent).
Its journal was retained as
`/state/obs/hd16-owned-prepare-failed-1793916115295141763.json`; later prepare
succeeded. NameNode had entered safeMode with only 43 MiB free in the 384 MiB
`/state`; `nn-rpc.log` occupied 207,477,355 bytes. The coordinator preserved a
losslessly verified SHA/gzip archive, then bounded STOP/CONT of the same open
O_APPEND inode around truncation. No restart, rekey or safety-threshold edit
occurred; safeMode cleared naturally and free space reached 241 MiB.

Rotation receipt:
`/private/tmp/prisena-storage-completion/fixture-log-archives-20261106/rotation-receipt.json`.
Original log SHA-256:
`638e2f98be3b25f99c4ee3547accd999e74b08451515f84173dfc859df3a16d0`.
Host gzip `nn-rpc-1793915931139086219.log.gz` SHA-256:
`67ca0bbfe497ae15d70360c4d2a4e31257eaf47c8c0d9dd92cb2ea59accec7ed`.
Observation windows spanning this rotation must record the archive/truncation
boundary; old offsets cannot be interpreted as continuous live-log offsets.
Real sleep/wake was skipped by the owner; vault Lock was declined and is not
waived or passed. Neither action is repeated by this tooling record.


## Explicit T-N5 variant source route — 2026-11-08 checkpoint

The ordinary read fixture’s original five Java files, old inventories, default acceptance.py/stage_controlled source path and normal class-equality gate remain byte-identical. T-N5 is assembled only through the explicit [variant source/reproducer guide](tn5/README.md), with six separate source-overrides and exact mappings to logical compiler inputs; no ordinary source is overwritten to select it. The persistent assembler reads pinned repository source/legal/JDK-metadata inputs and copies the exact literal compiler policy, then checks76 assembled source pins plus336 fixed image pins against all412 actual1401 inputs. The persistent compile/pack/freeze tools, fixed sandbox recipe, class contract and effective-policy-contract file are included, rather than depending on an old TMP packet.

Actual1401 A/B compiler/puremetadata and actual1403 JAR packaging already passed; their source/class/JAR bytes are reused, not rerun or learned into old normal expectations. Receiver03209fd534bcab938de8276fac200a59dddeb16583847c58606b6e261dfbeace, duale6e5cedcb22b60715d7ef63d1978c3bb5c4d47b31835dc15099f304833088c55 and actual1403code-policy identity34dbd9afb2908265afd491a1ebd66332be2b24873f79d7077ad14023e4d49ec5 remain scoped artifact facts. Fresh compiler receipts require external Root-frozen rawSHA plus the same immutable source/class contract; no self-approved bool or automatic expectation update is allowed.

Default-off startup-frozen denial occurs only after actual GSS privacy and original token checkAccess, for one exact reviewed HD16 Alice block/range. Finite input/object policy is2048ASCII,14 valid/malformed at most15 fragments,one slot,original combined16/GSS8 with ref+int per Xceiver,one bounded log,TTL<=60s,no new thread/FD/queue/port; no JVM/native/RSS hard bound or old-payment claim. Reader wire/network/grant/money and NN/KDC/keys/keytabs/TGTs/Bob/seeded namespace are unchanged. Server has no JobId/path wire attestation: exact reviewed witness mapping and exclusive actual Job/connection counters are the stated correlation. Both real Root-approved request-plan/source-review rawSHA values enter final armed identity; external review receipt remains with coordinator.

Complete new Java+both overlays+receiver/dual/lifecycle+effective policy is a distinct exact unit, without old-normal equality or single-JAR hot replacement. FullDeploymentWholeUnitReady and loaded-runtime qualification remain false; actual configured deployment bytes/origins/runId/epoch and native evidence stay UNRUN. Independent disarmed startup requires THREE separately authorized whole-DN actions: old→newDISARMED→newARMED→old. Stock/GSS/auxiliary listeners share that JVM. Exact reviewed source/compiler/JAR/policy is prerequisite, not a circular prior runtime PASS of the experiment itself. Source/doc/tool installation requires an idle boundary after the previous runner has closed and source-before/after closure is verified. The complete required twelve-command matrix is then rerun against the installed source; live DN/App remain post-CODE and specifically authorized. No implicit service action, hidden restart/re-arm or reset/reseed follows.
