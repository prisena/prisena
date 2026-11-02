# HD-8 fixture verification

Recorded 2026-11-01 (Asia/Shanghai) on the owner's Apple Silicon Mac (Darwin
27.0.0), Docker Desktop with Docker Engine 29.3.1 (linux/arm64), image
`prisena-hdfs-proof:20261026-k761`
(`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`,
already cached; nothing was pulled). The final runs below executed the sources
of commit `d0c7dcef`; the re-run executed `1da7ebe2`, which only adds two small
guards (an existing `--keep-observations` target is refused; `selftest`
restores the starting `dfs.ls.limit`), with the macOS system Python 3.9.6
instead of Python 3.12. Later commits change documentation only. Evidence category:
protocol-library proof of the fixture itself. No application build, Cargo build
or native application action was involved, so none of this is native
acceptance.

## Runs

| Run | Profile | `up` wall time | Ready inside the container | Outcome |
| --- | --- | --- | --- | --- |
| Final | `browse` | 33.1 s | 29.8 s | every check below passed; `down` clean in 2.1 s |
| Final | `read --publish-stock-dn` | 33.0 s | 30.5 s | passed; `down` clean |
| First `read` | `read` | 39.5 s | 38.3 s | passed; `down` clean |
| Re-run (`1da7ebe2`, Python 3.9.6) | `browse` | 26.1 s | 25.7 s | `verify`, both observation self-tests and `selftest` (29.5 s) passed; `down --keep-observations` clean, the copied JSON held no key material |

Inside-container stage times of the final `browse` run: inputs and the 328
pinned JAR hashes 0.13 s, helper `javac` 1.2 s, KDC listening 2.1 s, NameNode
listening 5.7 s, NameNode out of safe mode with one live DataNode 9.0 s, seed
written 19.4 s, seed verified 29.8 s. The `read` profile adds 4.3–6.0 s for the
controlled-DataNode rebuild.

Development runs before the final ones are not evidence but explain two
design notes in the [README](README.md#design-notes): the first `browse` run
failed at the seed because the DataNode registered from the bridge address
(`172.17.0.2:19866` advertised, unreachable) until `fixture.test` was mapped to
container loopback; an immediate `up` after `down` once saw 18088 "in use"
because of TIME_WAIT sockets left by Docker Desktop's forwarder.

## Card acceptance items (final `browse` run)

1. **The Mac reaches the KDC and the NameNode.** Published bindings were exactly
   `127.0.0.1:18088/tcp` and `127.0.0.1:18020/tcp`. A credential-free AS-REQ for
   the non-existent `prisena-fixture-probe` returned KRB-ERROR 6
   (C_PRINCIPAL_UNKNOWN) in 1.5 ms; the KDC logged it from `172.17.0.1`
   (`external`). The Hadoop RPC header plus SASL NEGOTIATE returned state
   NEGOTIATE with `TOKEN/DIGEST-MD5` and `KERBEROS/GSSAPI` protocol `nn`,
   server id `fixture.test`, i.e. `nn/fixture.test@PRISENA.TEST`.
2. **Clock skew under 5 minutes.** KDC `stime` minus Mac time −0.000 s
   (`kdc-offer` later: 0.003 s); container `date` minus Mac time 0.024 s.
3. **Seed complete.** All 11 seed checks passed: 5,053 entries (5,035 regular
   files); `large/` 5,005 entries; `mixed/` returned in signed-byte order as
   batches 7/7/7 with boundaries `订单`→`Alpha` and `data_数据`→`data_x`
   (unsigned order differs); the three oracle copies 346,300 B with SHA-256
   `78c20112…`, `oracle.parquet` in six blocks all on `127.0.0.1:19866`;
   `not-parquet.txt` hash equal to its seed; symlink, mode-0000 directory and
   transition directories present; Roots `alice:0700` and `bob:0700`; one live
   DataNode advertised as `127.0.0.1:19866`, host name `fixture.test`. The two
   exported keytabs each held one entry, enctype 20, 32-byte key, kvno 1; files
   0600 in a 0700 directory.
4. **Observation scripts work.**
   - `observe atime-selftest`: after getFileLinkInfo and getListing of the
     sentinel, 0 atime changes and no `cmd=open`; after one in-container open,
     exactly the sentinel's atime changed and the audit log had exactly one
     `cmd=open` (`nn/fixture.test`, `internal`).
   - `observe dn-selftest`: one in-container read added one
     `clienttrace-HDFS_READ` on port 19866 and one connection end.
   - `observe probe` (one call each, attributed by timestamp):

     | Call | Audit `cmd` | RPC handler method | `ProtobufRpcEngine2` lines |
     | --- | --- | --- | --- |
     | getFileInfo | `getfileinfo` | `getFileInfo` | none |
     | getListing | `listStatus` | `getListing` | none |
     | getLocatedFileInfo (no token) | `getfileinfo` | `getLocatedFileInfo` | none |
     | open | `open` | `getBlockLocations` | none |

   - `observe mark` / `verify` / `observe diff` (the host probes as the only
     external activity): `kdc` one AS_REQ CLIENT_NOT_FOUND for the probe
     principal from `external`; `rpc` two `external` accepted connections and
     no method call; no audit line, no DataNode event, no atime change.
5. **Cleanup.** `down`: container exit code 0 after the services stopped
   (`{"dn": "stopped", "kdc": "stopped", "nn": "stopped"}`), container removed,
   no container by name or label, no labelled volume, the state directory with
   both keytabs deleted, ports 18088/18020/19868/19866 free. Independently:
   `docker ps -a` by name and by label returned nothing, the volume list and
   `docker system df` were identical before and after, no `*.keytab` remained
   under `/private/tmp`, and all four ports could be bound.

## Disk and resources

- Image: 1.46 GB, already cached; `docker system df` unchanged by the runs.
- Container writable layer 0 B (`--read-only`, no volumes).
- `/state` tmpfs 32 MiB used of 384 MiB after all `browse` self-tests (logs
  about 18–20 MiB, of which the RPC DEBUG log is most); 23 MiB in `read`.
  `/tmp` tmpfs 0.2 MiB (`browse`), 1.7 MiB (`read`, the rebuild).
- Host state directory 572 KiB (`browse`), 1.1 MiB (`read`, 36 input files).
- Memory about 0.5 GiB of the 3 GiB limit; 130–137 of 512 PIDs.

## Server-side switches (`selftest`, 37.4 s, passed)

| Switch | Observation inside the container |
| --- | --- |
| baseline | `kinit` with `alice.keytab` succeeds; TGT lifetime 36,000 s |
| `kdc-no-enctype20 alice` | `kinit` fails: "Generic preauthentication failure"; the historical `kdc-offer alice` output was PREAUTH_REQUIRED / `[]` (normally `[20]`), but that probe did not distinguish absent ETYPE-INFO2 from an explicitly empty list; see the correction below |
| `kdc-restore` | `kinit` with the original keytab succeeds again |
| `kvno-rotate alice` | kvno 2; old keytab "Preauthentication failed" (one NEEDED_PREAUTH, one PREAUTH_FAILED), exported kvno-2 keytab succeeds |
| `ticket-lifetime alice 60` | TGT lifetime 60 s |
| `kdc stop` / `start` | published port closed / open |
| `nn-protection integrity` / `privacy` | privacy client refused (`SaslException: No common protection layer between client and server`), no QoP negotiated; restored client works |
| `ls-limit 1000` / `7` | `mixed` in one batch of 21 / three of 7 |

**2026-11-02 correction:** a bounded credential-free metadata probe on the
same pinned image reported PA types `[136, 133]` after `kdc-no-enctype20`,
with neither ETYPE-INFO nor ETYPE-INFO2 present. Thus the old `[]` output
does not prove an explicitly empty PA-ETYPE-INFO2. The current host probe
reports missing offers as `null`, separately from present-but-empty `[]`.
The source-bound [Master native record](../../docs/research/hdfs-connection-check-master-native-verification-20261102.md)
records the actual application refusal and the newer observation; it does not
rewrite this earlier fixture run as native acceptance.

A Connection with a wrong NameNode SPN was simulated in the container with
MIT `kvno nn/wrong.test@PRISENA.TEST`: the KDC logged TGS_REQ
`LOOKING_UP_SERVER` ("Server not found in Kerberos database").
`mutate dir-to-file` then `reset` changed and restored the transition targets
with new fileIds.

## `read` profile

| Artifact | SHA-256 (prefix) | Bytes | Classes equal the H cohort | JAR bytes equal |
| --- | --- | --- | --- | --- |
| `java.security.jgss-prototype.jar` | `13863b7f…` | 15,649 | yes | yes |
| `jdk.security.jgss-prototype.jar` | `fadf2c1b…` | 1,700 | yes | yes |
| `receiver-only.jar` | `f2233919…` | 31,609 | yes (12 classes) | no (manifest/order) |
| `dual-listener.jar` | `7c9ce1b4…` | 152,956 | yes (43 classes) | yes |

The controlled DataNode started with both module overlays and the derivative
classpath, listened on `0.0.0.0:19868` (GSS) and `127.0.0.1:19866` (stock;
`0.0.0.0:19866` with `--publish-stock-dn`), and the NameNode advertised
`127.0.0.1:19866`. The Mac reached 127.0.0.1:19868 (and 19866 when published);
the plain TCP connect to 19868 made the DataNode log `GSS DataTransfer
negotiation refused` for `src /172.17.0.1`, the expected refusal of a peer
without a GSS token. The seed's oracle reads went through the stock listener
of the controlled DataNode and matched. No GSS READ_BLOCK client was run: the
first one is the Rust DataNode transport (HD-11/HD-12).
