# HDFS application-acceptance fixture (HD-8)

**Fixture for native acceptance, not acceptance itself.** This directory gives
the macOS Prisena application one reachable, observable and removable Hadoop
3.5.0 + MIT KDC cohort on `127.0.0.1` (decision D-H15). Its own evidence
category is protocol-library proof of the fixture; running it grants no
application, network or credential capability. The application still has no
HDFS network path until WP-H2/WP-H3 land; the owner's checklist draft is in
[LOCAL_ACCEPTANCE_HDFS_DRAFT.md](LOCAL_ACCEPTANCE_HDFS_DRAFT.md), and the
actual runs of this fixture are recorded in [VERIFICATION.md](VERIFICATION.md).

The fixture proves "macOS App ↔ one owned NameNode and one DataNode" only. It
is not production, multi-DataNode, HA, restart or rolling-upgrade
qualification (D-H14, #826). The image's apt inputs float (#771), so the image
is pinned by digest and is evidence infrastructure, never a release artifact.

## Profiles

| Profile | Services in the container | Published on the Mac (127.0.0.1 only) |
| --- | --- | --- |
| `browse` (WP-H2) | MIT KDC, NameNode, stock DataNode | `18088/tcp` KDC, `18020` NameNode RPC |
| `read` (WP-H3, Stage F) | MIT KDC, NameNode, controlled dual-listener DataNode | the two above plus `19868` DataNode GSS listener |

Both use only the cached image `prisena-hdfs-proof:20261026-k761`
(`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`,
Ubuntu 24.04, Hadoop 3.5.0, Temurin 17.0.18+8, MIT krb5kdc 1.20.1); `--pull
never` is always passed. No Cargo build is involved.

`up --profile read --publish-stock-dn` also publishes the stock DataNode
transfer port `127.0.0.1:19866`. Use it only for the Reader isolation probe
(B-HD33): with the advertised endpoint actually reachable from the Mac, a
refused connection shows the Reader's confinement rather than an unpublished
port.

The `read` profile rebuilds the controlled DataNode inside the container with
the image's own `javac`/`jar`, from the reviewed sources of
[`spikes/hdfs-jdk-metadata`](../hdfs-jdk-metadata/README.md) and
[`spikes/hdfs-dn-coexistence`](../hdfs-dn-coexistence/integration/dual-listener/README.md),
each checked against its compile cohort. [controlled_dn.py](container/controlled_dn.py)
then requires every class of the two JDK module overlays, `receiver-only.jar`
and `dual-listener.jar` to equal, byte for byte, the class recorded for the
qualified normal H cohort (`moduleBuild.jars` / `serverBuild.jars` in
[its cohort](../hdfs-dn-coexistence/integration/dual-listener/normal/cohort.json)).
That is the derivative D-H14 lets Stage F use. The rebuild omits the
producers' A/B double compiles and warning-baseline comparisons; it is a
fixture build gated on class identity, not a producer run.

## Identities and Connection settings

Realm `PRISENA.TEST` is fictional; every key is generated inside the container
for this run. All principals hold one `aes256-cts-hmac-sha384-192` (enctype 20)
key, kvno 1, and require pre-authentication.

| Principal | Role | Leaves the container |
| --- | --- | --- |
| `alice@PRISENA.TEST` | client, owns `/acceptance/alice` | keytab, for native import |
| `bob@PRISENA.TEST` | client, owns `/acceptance/bob` | keytab, for native import |
| `nn/fixture.test@PRISENA.TEST` | NameNode service; maps to the HDFS superuser `hdfs` | never |
| `dn/fixture.test@PRISENA.TEST` | DataNode service (stock and GSS listeners) | never |
| `HTTP/fixture.test@PRISENA.TEST` | SPNEGO for the unpublished secure HTTPS endpoints Hadoop requires | never |

The HTTP principal is the one addition to the card's four. A Kerberos
NameNode refuses to start its HTTPS server without a SPNEGO principal and
keytab (the dual-listener normal cohort's case C), and the DataNode's HTTPS
server uses the same pair; both servers stay on container loopback.

The application Connection uses exactly these non-secret values, which `up`
and `status` also print:

| Field | Value |
| --- | --- |
| Realm | `PRISENA.TEST` |
| Client principal | `alice@PRISENA.TEST` or `bob@PRISENA.TEST` (one Connection each) |
| KDC endpoints | `127.0.0.1:18088` (TCP) |
| NameNode | `127.0.0.1:18020`, service principal `nn/fixture.test@PRISENA.TEST` |
| DataNode mapping | advertised `127.0.0.1:19866` → connect `127.0.0.1:19868`, `dn/fixture.test@PRISENA.TEST` |
| Protection | `aes256Sha2GssapiPrivacyV1` |
| Keytab | `<state>/keytabs/alice.keytab` or `bob.keytab` (default state `/private/tmp/prisena-hdfs-acceptance`) |

The NameNode advertises the stock transfer endpoint `127.0.0.1:19866`
(container loopback, never published), exactly what ADR-0230's mapping keys on.
The Connection form needs one mapping even for `browse`; that profile publishes
no DataNode port, so B-HD13 can also check that nothing reaches a DataNode.

## Seeded namespace

| Path | Purpose |
| --- | --- |
| `/acceptance/alice` (alice, 0700) | alice's Root (B-HD6 directory, B-HD16) |
| `…/alice/oracle.parquet` | `test-data/prisena-demo.parquet`, 346,300 B, SHA-256 `78c20112…`, six 64 KiB blocks (B-HD37) |
| `…/alice/oracle-copy` | the same bytes without an extension (B-HD38) |
| `…/alice/not-parquet.txt` | UTF-8 text, not Parquet (B-HD38) |
| `…/alice/mixed/` | 21 Chinese/English names; at `dfs.ls.limit=7` the NameNode returns batches 7/7/7 whose boundaries are `订单`→`Alpha` and `data_数据`→`data_x` (B-HD7) |
| `…/alice/large/` | 5,005 empty files `entry-00001`… (B-HD14) |
| `…/alice/transition-file/`, `transition-recreate/`, `transition-remove/` | targets of `mutate` (B-HD8, B-HD10) |
| `…/alice/locked/` (mode 0000) | permission refusal (B-HD6, B-HD10) |
| `…/alice/link-to-mixed` | symlink to `mixed` (B-HD6, B-HD8) |
| `/acceptance/bob` (bob, 0700) | bob's Root with `oracle.parquet`, `notes.txt`, `reports/` (B-HD16) |
| `/acceptance-observer/atime-sentinel.bin` | superuser-only file for the observation self-tests |

The NameNode orders children by signed UTF-8 bytes (`DFSUtilClient.compareBytes`),
so every CJK-initial name precedes every ASCII name and `data_数据` precedes
`data_x`; unsigned order differs at both batch boundaries. `up` verifies the
returned order and batch sizes on the real NameNode.

## Commands

Run from the repository root with the system Python 3 and Docker Desktop. All
commands act only on the container named `prisena-hdfs-acceptance` carrying the
label `prisena.hdfs.acceptance=hd8`, and refuse a same-named container without
it.

```sh
A=spikes/hdfs-app-acceptance/acceptance.py
python3 -I -B $A up --profile browse        # or: --profile read [--publish-stock-dn]; optional --ls-limit N
python3 -I -B $A verify                     # reachability, clock skew, seed, services
python3 -I -B $A status                     # services, listeners, switches, settings
python3 -I -B $A kdc-offer alice            # enctypes the KDC offers alice (credential-free)
python3 -I -B $A observe mark before        # before an app action
python3 -I -B $A observe diff before        # what happened since (or: diff before after)
python3 -I -B $A ctl ls-limit 1000          # server-side switches, below
python3 -I -B $A mutate dir-to-file         # namespace transitions, below
python3 -I -B $A selftest                   # every switch once, inside the container
python3 -I -B $A down                       # remove container and private state
```

`up` refuses an existing container or state directory and busy ports. It
copies the fixture sources, the oracle and the pinned classpath into
`<state>/input`, starts the container, waits for the seed to verify, exports
the two client keytabs and runs `verify`. A setup failure keeps the container
for inspection (`docker exec prisena-hdfs-acceptance ls /state/logs`); run
`down` afterwards.

Container constraints: `--read-only`, `--cap-drop ALL`,
`--security-opt no-new-privileges`, user `0:0` inside the container only,
`--init`, 3 GiB memory (no swap), 2 CPUs, 512 PIDs, a 384 MiB `/state` tmpfs
(`noexec`) and a 128 MiB `/tmp` tmpfs, the input snapshot mounted read-only,
no volumes, and `fixture.test` resolving to container loopback.

## Observation

`observe mark LABEL` records the byte offsets of four container logs around one
superuser walk of the whole namespace; `observe diff FROM [TO]` reports what
happened between two marks (the default `TO` is a fresh mark). The observer's
own walks fall outside every window. Each report is also saved under
`<state>/observations/`; it contains principal names, paths, counts and
timestamps only.

| Section | Source | Answers |
| --- | --- | --- |
| `audit` | NameNode audit log (synchronous) | commands per principal and origin, e.g. `cmd=open` by alice (B-HD13, B-HD16) |
| `rpc` | `org.apache.hadoop.ipc.Server` DEBUG | RPC methods per origin, accepted connections, negotiated QoP (B-HD13) |
| `dataNode` | DataNode clienttrace and DataXceiver events | reads/writes per listener port, connection ends, refused GSS connections (B-HD13, B-HD31) |
| `kdc` | MIT KDC log | AS/TGS requests per client, service, status, origin and issued enctypes (B-HD1, B-HD2, B-HD20) |
| `namespace` | getListing replies of the walk | files whose atime (`hdfs dfs -stat %X`), fileId or type changed (B-HD8, B-HD13) |

Origin: container loopback is `internal` (the DataNode, the fixture's own
tools); everything that enters through a published port arrives from the
Docker bridge gateway (172.17.0.1 in the recorded runs) and is `external`,
which while the fixture is in use is the application.

Self-tests prove the detectors respond: `observe atime-selftest` (metadata
reads leave the sentinel's atime alone, exactly one open moves it and is
audited once as `cmd=open`), `observe dn-selftest` (one in-container read moves
the DataXceiver count) and `observe probe` (one each of getFileInfo,
getListing, getLocatedFileInfo and open, attributed to audit and RPC lines).

Calibration facts from the recorded runs on Hadoop 3.5.0:

- audit `cmd`: getFileInfo → `getfileinfo`; getListing → `listStatus`;
  **getLocatedFileInfo → `getfileinfo`** (indistinguishable in the audit log);
  getBlockLocations (open) → `open`. With `dfs.namenode.accesstime.precision=1`
  only open moves atime.
- RPC method names come from the `org.apache.hadoop.ipc.Server` DEBUG handler
  line `Call#N Retry#M <protocol>.<method> from <ip>:<port>`, which does tell
  getLocatedFileInfo apart. The card's candidate
  `org.apache.hadoop.ipc.ProtobufRpcEngine2` DEBUG printed no per-call line.
  SASL exchange dumps (`Sending sasl message …`) are filtered out of the file.
- DataNode READ clienttrace is logged at DEBUG, WRITE at INFO; DataXceiver
  logs through the DataNode logger.

## Server-side switches (T-N4)

Only server configuration changes; no interception proxy, no traffic
generation. Each switch prints its new state; `selftest` runs every one once
inside the container and restores it.

| `ctl` switch | Effect | In-container observation (MIT `kinit` / Java client) |
| --- | --- | --- |
| `nn-protection integrity` / `privacy` | restarts the NameNode with `hadoop.rpc.protection` integrity (or authentication) only; DataNode and tools keep privacy | privacy client refused: `No common protection layer between client and server` |
| `kdc-no-enctype20 [alice\|bob]` | re-keys the principal with `aes256-cts-hmac-sha1-96` only | The recorded MIT KDC answers PREAUTH_REQUIRED without ETYPE-INFO/INFO2 for a 20-only request; `kinit` fails without a further request |
| `kvno-rotate [alice\|bob]` | new enctype-20 key, kvno 2; exports `alice-kvno2.keytab` to `<state>/keytabs` for the replacement step | old keytab: NEEDED_PREAUTH then PREAUTH_FAILED; new keytab works |
| `ticket-lifetime alice SECONDS` | principal max life (30–36000 s) | TGT lifetime 60 s at `60` |
| `kdc stop` / `start` / `restart` | stops or starts the KDC process | published port closed / open |
| `kdc-restore` | reloads the KDC database dumped after seeding, so every principal returns to kvno 1 with its exported key | original keytabs work again |
| `ls-limit N` | restarts the NameNode with `dfs.ls.limit=N` | `mixed` returns 21 at 1000, 7/7/7 at 7 |

`kdc-offer alice|bob` sends one credential-free AS-REQ from the Mac and prints
the PA types and enctype offers: `[20]` in ETYPE-INFO2 normally; `null` with
`etypeInfo2Present: false` when that field is absent. An explicitly empty
ETYPE-INFO2 is instead `[]` with presence true. The recorded no-enctype20
response has PA types `[136, 133]`, with neither ETYPE-INFO nor ETYPE-INFO2.
The previous probe conflated missing and empty fields; the
[Master native record](../../docs/research/hdfs-connection-check-master-native-verification-20261102.md)
records the correction. Each probe is one KDC log line for that principal;
keep it outside application observation windows. Probe unit checks use
`python3 -I -B spikes/hdfs-app-acceptance/test_kdc_offer.py` and no network.

`dfs.ls.limit=7` serves B-HD7. B-HD14 needs `ctl ls-limit 1000` first: at 7
entries per batch the browser's 64-batch operation limit stops at 448 entries,
before the 5,000-entry cap.

## Namespace transitions (B-HD8, B-HD10)

`mutate dir-to-file` turns `transition-file/` into a file, `file-to-dir`
restores it, `recreate` deletes and recreates `transition-recreate/` (new
fileId), `remove` deletes `transition-remove/` and `restore-remove` brings it
back, `chmod-000 [path]` / `chmod-restore [path]` change a path under alice's
Root (default `locked/`), and `reset` restores every transition target and
`locked/`. Each prints the type, fileId and mode before and after.

## Credentials and cleanup

- Only `alice` and `bob` keytabs leave the container, base64 over `docker
  exec` into `<state>/keytabs/*.keytab` (files 0600, directory 0700, state
  directory 0700 owned by the user). They are for the native import sheet and
  never belong in evidence.
- `down` stops and removes the container, deletes the whole state directory
  (keytabs, input snapshot, observations), and confirms the container, any
  labelled volume and the state directory are absent and the ports free.
  `--keep-observations DIR` first copies the non-secret observation JSON.
  Removal is not secure erasure.
- Container logs, the KDC database and service keytabs exist only in the
  container's tmpfs and disappear with it.

## Design notes

- Hadoop IPC binds a Kerberos service principal's client socket to the local
  address of the principal's host part. With `fixture.test` resolving to the
  container's bridge address, the DataNode registered from it and the
  NameNode advertised an unreachable `172.17.0.2:19866`; the fixture therefore
  maps `fixture.test` to container loopback.
- Services the Mac must reach bind the container wildcard (KDC TCP, NameNode
  RPC, the GSS listener); all other listeners bind container loopback.
- Docker Desktop's forwarder leaves TIME_WAIT sockets on published ports after
  probe connections; the port checks therefore use `SO_REUSEADDR` and `down`
  waits up to 20 s for the ports to read free.
- `verify` probes without credentials: one AS-REQ for the non-existent
  `prisena-fixture-probe` (KRB-ERROR C_PRINCIPAL_UNKNOWN carries the KDC clock
  for the skew check) and the Hadoop RPC header plus SASL NEGOTIATE (the reply
  names `nn/fixture.test`). A plain TCP connect to 19868 makes the controlled
  DataNode log `GSS DataTransfer negotiation refused`, as expected for a peer
  that sends no GSS token.

## Reuse of the earlier spikes

The process and configuration approach follows the network-none cohorts in
[`spikes/hdfs-pure-rust-client/integration-client/docker/`](../hdfs-pure-rust-client/integration-client/docker/fixture.py)
and [the dual-listener normal cohort](../hdfs-dn-coexistence/integration/dual-listener/normal/configuration.py):
the same image, ordered 328-JAR classpath and JAR hashes (verified at start),
Kerberos/HTTPS/SASL settings, 64 KiB blocks and DataNode limits. What changed
for native acceptance: a long-running container with published loopback
ports and wildcard binds for the three Mac-facing services, the realm and
principals of D-H15, the acceptance namespace, audit/RPC/DataNode/KDC
observation, server-side switches and the class-identity-gated rebuild of the
controlled DataNode.

## Not covered

- No application behaviour: Check, browsing and Open are WP-H2/WP-H3 work.
- No GSS READ_BLOCK through 19868 has been run against this fixture; the first
  client is the Rust DataNode transport (HD-11/HD-12). The `read` profile so
  far proves the listener role, its publication and the class identity.
- The separate [Stage F tools](STAGE_F.md) implement owned disposable-file
  append, truncate+regrow, overwrite, recreate ABA and concat with restoration.
  Java compile/install and all five mutation/restore/next-case transitions ran
  successfully on 2026-11-06; this is tooling evidence, nativeAccepted:false.
  application barriers, B-HD33 Reader isolation, B-HD39 native drift handling
  and B-HD44 measurements remain pending. Existing `mutate` remains the browse
  transition interface.
