# HDFS and Kerberos integration environment research — 2026-10-26

> **Published research snapshot.** Observations and non-execution statements
> below refer to the named investigation and exact source cohort, not every
> later HDFS task. See the [publication ledger](hdfs-foundation-publication-20261026.md)
> for canonical policy identities, subsequent evidence and remaining gates.

Research ticket: [Research a reproducible local HDFS and KDC integration environment](https://github.com/prisena/prisena/issues/755).
Map: [Plan native HDFS browsing, Parquet inspection and SQL with Kerberos](https://github.com/prisena/prisena/issues/752).

## Status and provenance

This is a proposed test environment, not implemented or accepted HDFS support.
The required destination is native `hdfs://`, Kerberos in the first phase,
and a single Parquet file through inspection, bounded Preview and read-only SQL.
Simple-mode HDFS and WebHDFS cannot establish that destination.

Research branch: `research/hdfs-integration-environment-20261026`.
Baseline: `43f15d703096a0794935326396cc54f4aad6bde5`.
Worktree: `/Users/xunixhuang/.codex/worktrees/hdfs-environment-research/prisena`.
At the original research checkpoint this note was uncommitted. No installation, image pull, container/service
start, host configuration change, real credential access, application edit,
commit or push was performed.

## Observed locally

| Check | Result and limit |
| --- | --- |
| Host | `Darwin 27.0.0 arm64`. |
| Docker | CLI `29.3.1`; Compose `v5.1.1`. Parent researcher reported a successful escalated read of Engine `29.3.1 linux/aarch64`; this author did not repeat it. |
| Image inspection | `docker buildx imagetools inspect apache/hadoop:3.4.2 --raw` failed because configured `docker-credential-osxkeychain` was absent from PATH. This says nothing about that tag's architecture or availability. No credentials were read and no Docker configuration was changed. |
| Local Hadoop | No `hadoop` or `hdfs` in PATH. |
| Java | `java -version` reports Java SE `17.0.12`; `/usr/libexec/java_home -V` cannot locate a Runtime. Explicit Java-home validation remains necessary. |
| Kerberos tools | `/usr/bin/kinit`, `/usr/bin/klist`, `/usr/bin/kdestroy` exist. Their implementation/version and compatibility with a selected client were not established; their existence does not prove an MIT client or working auth. |
| Independent oracle | DuckDB `v1.4.4 (Andium) 6ddac802ff` read the local canonical fixture successfully in memory. |

The independent local fixture query was:

```sh
duckdb :memory: -csv -c "SELECT count(*) AS rows, min(trip_id) AS min_id, max(trip_id) AS max_id, sum(trip_id) AS sum_ids FROM read_parquet('test-data/prisena-demo.parquet');"
shasum -a 256 test-data/prisena-demo.parquet
```

Observed values: rows `6000`, min ID `10000000`, max ID `10005999`,
sum IDs `60017997000`; SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
These are local file/oracle evidence only. An initial DuckDB invocation using
`-readonly` with its in-memory database was rejected; the successful command
above reads the fixture without creating a database file.

## Version and architecture candidates

Apache currently lists Hadoop **3.5.0**, released 2026-04-02, with both ordinary
and aarch64 binary distributions and signature/checksum links. Its release notes
require Java 17 on servers and support Java 17/21 clients.
[Apache downloads](https://hadoop.apache.org/releases.html),
[3.5.0 release notes](https://hadoop.apache.org/docs/r3.5.0/index.html).

Apache's own GHCR package page publishes these immutable candidates:

| Platform | Hadoop 3.5.0 image |
| --- | --- |
| linux/arm64 | `ghcr.io/apache/hadoop@sha256:41b5460a5206e469b9e77331500ca574abc4490d3785b42652473a919484c224` |
| linux/amd64 | `ghcr.io/apache/hadoop@sha256:512715832527f84fc9ff3aef6266f2a29102e5bdba271195aad3d666b2aeb695` |
| Published index | `sha256:389d4c48dcfdc34815d5ad1c4d2aa6ca85714c9c40e34d01ba5acb55b62f2d72` |

This is **first-party published metadata**, not a locally inspected, pulled,
verified or executed image. The `unknown/unknown` entry on that page is not an
application target. Do not infer Docker Hub tags have the same bytes.
[Apache GHCR package](https://github.com/apache/hadoop/pkgs/container/hadoop/804834597?tag=3.5.0).

For a KDC built from source, MIT **krb5 1.22.2** is an exact candidate with an
official detached signature. A reproducible container still needs a reviewed,
digest-pinned build/runtime base, fixed compiler/dependency inputs, verified
source signature/hash, a recorded build recipe and final image digest. No
particular third-party KDC image was qualified.
[MIT release and signature](https://web.mit.edu/kerberos/krb5-1.22/).

## Environment options

| Option | What it offers | Remaining work |
| --- | --- | --- |
| Linux containers on this Mac, official Hadoop image plus owned KDC image | Published native ARM64 Hadoop image, disposable state, explicit ports and distinct service processes. This is a concrete feasibility candidate. | Qualify the image, build/pin KDC and Java/TLS tools, solve host naming, then exercise actual authentication and data reads. |
| Native Java/Hadoop/KDC on macOS | Avoids container port translation and can use per-run directories. | Hadoop's current setup guide documents GNU/Linux, not macOS; Java-home is inconsistent here. JNI/native-library and KDC packaging must be proven separately. It is not a verified shortcut. |
| Dedicated Linux VM | Linux server environment and stable DNS/address control while the application stays on macOS. | Provisioning, routing, pinned VM image, ownership and cleanup are extra work. |

The official single-node example explicitly omits Kerberos integration and
documents Linux as its supported platform. Its basic successful `hdfs dfs`
commands are insufficient secure-lane evidence.
[Hadoop single-node guide](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/SingleCluster.html).

ARM64 server success would not establish x86_64 application execution. Run the
same lane with the published amd64 image and an actual x86_64 Mac if that
application target is claimed; emulation only proves the tested emulated server.

## Proposed minimum topology and naming contract

Use one isolated Compose project with a KDC, one NameNode, one DataNode, and a
short-lived admin/oracle client. Replication is one. Omit YARN, Hive, HA and
federation for this standalone-file lane; those need separate scope decisions.

| Service | Test identity | Proposed host publication |
| --- | --- | --- |
| NameNode | `nn.prisena.test`, principal `nn/nn.prisena.test@PRISENA.TEST` | Native RPC `127.0.0.1:19000 -> 19000`. |
| DataNode | `dn.prisena.test`, principal `dn/dn.prisena.test@PRISENA.TEST` | Native transfer `127.0.0.1:19866 -> 19866`; no port translation in the advertised endpoint. |
| KDC | `kdc.prisena.test`, realm `PRISENA.TEST` | `127.0.0.1:61088 -> 88`, both TCP/UDP; explicit per-run client realm entry. |
| Reader | `prisena-reader@PRISENA.TEST` | Test-only keytab and private FILE cache. |
| Setup administrator | Separate synthetic principal | No keytab or administrative authority passed to the application. |

Port values above are proposed choices, not Hadoop defaults. Bind published
ports to loopback: Docker otherwise publishes to all interfaces.
[Docker Desktop networking](https://docs.docker.com/desktop/features/networking/).

Inside the Compose network, use explicit service hostnames/network aliases.
The host needs an approved, reversible resolver arrangement for the same FQDNs,
typically split-horizon resolution to loopback on macOS and container addresses
inside the network. Compose hostnames/aliases alone do not configure macOS DNS.
No host resolver or hosts-file change was made.
[Compose services](https://docs.docker.com/reference/compose-file/services/).

Hadoop clients normally use the NameNode-provided DataNode IP. For this NAT
topology, configure the Java reference client to use DataNode hostnames and set
the DataNode's advertised hostname explicitly. Verify the selected native
client implements the corresponding behavior; a successful NameNode listing
does not prove host-to-DataNode connectivity.
[HDFS multihoming](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/HdfsMultihoming.html),
[3.5.0 HDFS defaults/source](https://raw.githubusercontent.com/apache/hadoop/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/resources/hdfs-default.xml).

Avoid alias/loopback reverse lookup silently changing a service principal to
`localhost`. Record forward and reverse answers in host, Worker and server
contexts. MIT supports per-run `dns_canonicalize_hostname`, `rdns` and
`qualify_shortname` controls; an explicit-name test configuration may use
`false`, `false`, and an empty string respectively, while still validating
the expected service principal. This is a proposed controlled test mode,
not proof that Java or the selected native library obeys those MIT settings.
[MIT principal names and DNS](https://web.mit.edu/kerberos/krb5-1.19/doc/admin/princ_dns.html).

All participants must have synchronized clocks. Record offsets rather than
changing the host clock; MIT documents a default five-minute tolerance.
[MIT application-server guidance](https://www.mit.edu/~kerberos/krb5-1.20/doc/admin/appl_servers.html),
[MIT krb5.conf](https://web.mit.edu/kerberos/krb5-latest/doc/admin/conf_files/krb5_conf.html).

## Secure bootstrap requirements

Configure `hadoop.security.authentication=kerberos`, authorization, explicit
service principals/keytabs, and block access tokens. Hadoop substitutes
`_HOST` with a service FQDN; verify the expanded principal exists. Use the
non-root DataNode path: nonprivileged transfer port, SASL data transfer,
`dfs.http.policy=HTTPS_ONLY`, and no `HDFS_DATANODE_SECURE_USER`.
Generate test-only HTTPS keystores/trust material and HTTP service principals
needed for enabled web listeners. Bind administration/web ports internally.
Proposed strict cohort sets both RPC and data-transfer protection to
`privacy`; record negotiated QOP and reject downgrade. These protection
choices remain a map decision rather than an adopted application contract.
[Hadoop Secure Mode](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/SecureMode.html).

Bootstrap only disposable state, in this order:

1. Create a per-run realm/database/stash and random principals using
   `kdb5_util create` and `kadmin.local`. Export separate service and reader
   keytabs. Running local administrative commands inside the KDC avoids
   publishing a remote administration service.
   [MIT KDC installation](https://web.mit.edu/kerberos/www/krb5-latest/doc/admin/install_kdc.html),
   [MIT kadmin commands](https://web.mit.edu/kerberos/krb5-latest/doc/admin/admin_commands/kadmin_local.html).
2. Start KDC, then initialize a fresh NameNode namespace once, start NameNode
   and DataNode, and wait for a usable block report/safe-mode exit. Setup must
   refuse an existing unrelated namespace.
3. Obtain a short-lived test TGT with an explicit principal/keytab/cache:
   `kinit -k -t <reader.keytab> -c FILE:<run-root>/reader.ccache prisena-reader@PRISENA.TEST`.
   Preserve only sanitized principal, KVNO, expiry and negotiated mechanism
   evidence; never keytab/cache bytes.
   [MIT kinit](https://web.mit.edu/kerberos/krb5-latest/doc/user/user_commands/kinit.html).
4. Java CLI reference checks must list and read the fixture through native
   HDFS from the Mac, followed separately by the actual application client.

Do not globally export credentials or alter system `krb5.conf`. Pass explicit
per-run configuration only to the test process. How those inputs cross native
Host/Worker confinement and the application's credential boundary is a separate
design decision; environment inheritance is not automatically authorized.

## Proposed executable verification lane

A later owned provisioning task should turn these steps into a single explicit
opt-in command, preserving the repository's ignored unit/Worker convention.

1. Create a uniquely named temporary root and Compose project. Record baseline
   plus dirty diff, app/build selection and artifact hashes, server/client
   versions, image digests/platform, configuration hashes and resource limits.
2. Copy canonical Parquet into the temporary root without rewriting the source.
   Capture SHA-256 and DuckDB schema, ordered sample and aggregate oracle.
   Use admin credentials to upload only into `/prisena-tests/<run-id>/`, apply
   reader-only permissions, download once with the independent CLI, and compare
   byte hash. The root has `6000` rows and the aggregate values observed above.
   [Repository fixture policy](../../test-data/README.md).
3. Prove secure Java protocol access from the host, including an actual
   DataNode range/read. Then prove the selected application's native HDFS
   client and Kerberos mechanism against the same services. A container-only
   client pass is a lower-level service check.
4. Add opt-in ignored Worker tests using real Host source admission, delegated
   credentials, actual confinement and real network reads: Open, required
   capture, bounded Preview, SQL `SELECT count(*), min(trip_id), max(trip_id),
   sum(trip_id) FROM data`, paging, Bytes/metadata, cancellation, timeout,
   shutdown/reaping and resource release. Do not loosen confinement merely to
   make the lane pass.
5. Run the native macOS UI through connection/source choice, secure acquisition,
   file Open, Inspection, Preview and SQL/results/evidence; include close/reopen,
   error recovery, console and representative light/dark/minimum-window checks.
6. Preserve a case table with passed/failed/blocked/not-run status and source/
   artifact binding. Distribution/signing/packaged-runtime, x86_64, HA and real
   enterprise realms remain separate gates.
   [Native acceptance and evidence rules](../LOCAL_ACCEPTANCE.md).

The existing document describes ignored `spawned_worker` tests and removes
integration targets/CI; this proposal adds no new integration target or CI
workflow. Browser Mock cannot establish the HDFS/Kerberos/native cases.

Negative/failure cohort proposed for the eventual contract:

- Missing cache/keytab, wrong principal/realm, invalid KVNO and expired tickets
  using a fresh client context; no fallback to SIMPLE, WebHDFS or ambient user
  credentials.
- Service-principal mismatch and bad name resolution; reachable NameNode but
  unreachable advertised DataNode; incompatible QOP.
- Authenticated reader denied by HDFS permissions, path outside authorized root,
  missing file and malformed/truncated Parquet.
- Test administrator replaces/appends/renames/deletes the disposable file during
  reads; verify the eventual documented revision/publication semantics.
- KDC/NameNode/DataNode interruption, bounded timeout, cancellation, Worker loss,
  Run/Session/window close and cleanup.
- Short-lived tickets and re-acquisition boundaries without assuming existing
  authenticated channels or issued block tokens are instantly revoked.
- Multi-block reads with a separately generated larger fixture once the small
  fixture lane passes; single DataNode cannot establish replica failover.

## Cleanup and remaining decisions

Use dedicated run state/keytabs/cache, restrictive permissions and no real
realm. Stop/remove only the named Compose project and its owned volumes/network;
do not use global Docker prune. Destroy only the explicit test cache with
`kdestroy -c FILE:<run-root>/reader.ccache`; the default command would target
the user's default cache. Remove owned keytabs/database/stash/TLS material and
restore any expressly approved resolver changes. Check no owned service
processes or sockets remain. Logs must exclude credential material.
[MIT kdestroy](https://web.mit.edu/kerberos/krb5-latest/doc/user/user_commands/kdestroy.html).

Research establishes documented feasibility and a test design, not a working
environment. Follow-up provisioning must qualify/pin the KDC image and all build
inputs, inspect the Hadoop image/entrypoint/security behavior, verify FQDN
canonicalization for the actual native client, prove advertised DataNode
reachability, bootstrap secure services and run the protocol cohort. The map
must still decide client/library and credential model, QOP/transport policy,
source revision guarantees, the reversible host naming method and native
acceptance scope before implementation. No policy is selected by this note.
