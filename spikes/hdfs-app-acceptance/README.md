# Stock HDFS application-acceptance fixture

The `simple` profile runs a stock Hadoop 3.5.0 NameNode and DataNode on
Docker Desktop for Apple Silicon. It exercises SIMPLE authentication and
unprotected `OP_READ_BLOCK`. The fixture starts no KDC and creates no keytabs.
Its only host publications are `127.0.0.1:18020` for NameNode RPC and
`127.0.0.1:19866` for stock DataNode transfer. The filesystem lives in the
container's disposable state.

The fixture restores the image, seed and ownership conventions of
[`71f2d41a1`](https://github.com/prisena/prisena/tree/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/hdfs-app-acceptance).
The earlier `browse` and controlled `read` profiles remain recorded there.

## Pinned runtime

The controller uses the cached ARM64 image `prisena-hdfs-proof:20261026-k761`
by its exact image digest. Its stock distribution reports Hadoop 3.5.0 at
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`.

```text
sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775
```

Load that exact cached image before running the fixture. The controller uses
`--pull never` and checks the image ID and platform. The provenance record
identifies the official base and the image's reconstruction limit.
[Pinned image record](../../docs/research/hdfs-modern-protection-viability-source-20261026.md)

## Run the checks

From the repository root, with Docker running and the repository's locked
Rust toolchain available:

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py run --profile simple
```

This starts the services, seeds and verifies the oracle, runs the ignored
Rust tests and removes the owned container on success or failure. The
Storage Access test checks both Parquet magic values, a range crossing a
64 KiB block boundary and the final witness. The Browser test exercises
Checks, paging through mixed UTF-8 names, nested directories and a permission
refusal. It checks the same NameNode TCP connection with `lsof` after each of
20 sequential directory expansions. Test-only loopback forwarders hold stock
replies to check that Browse cancellation, DataNode cancellation and the range
deadline close the corresponding sockets. Hadoop runs with its stock protocol
handlers. The paired Host/Parquet test compares Open, Preview, Page detail,
Page bytes and SQL with local results. It checks append, same-length rewrite
and deletion against previously opened Sessions, retained Page evidence and
reopening the latest file. Run the fixture controller unit tests separately:

```sh
python3 -B -m unittest discover -s spikes/hdfs-app-acceptance -p 'test_*.py'
```

## Native smoke and fixture control

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py up --profile simple
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py mutate append
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py mutate rewrite
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py down
```

The fixture uses the configured NameNode and DataNode ports on both sides of
the Docker publication. To choose different ports, provide `--nn-port` and
`--dn-port` before `up` or `run`. Verify prints the active endpoints and paths.
The controller checks the container's ownership label and image. The automated
run binds verification, test mutations and cleanup to its container ID and run
label.

Configure SIMPLE user `reader`, NameNode `127.0.0.1:18020` and **Follow cluster**.
Mount `/browse`. The Parquet oracle is `/browse/dir-01/nested/events.parquet`
and uses the checked-in `test-data/prisena-demo.parquet`. Its alias
`/browse/dir-01/nested/extensionless` exercises Open As. The `mutable.parquet`
copy supports append, rewrite and delete while the oracle stays intact.
`/browse/denied` exercises a permission refusal and `/browse/mixed` exercises
signed-byte name order over three server pages. Use the source-bound native
procedure for paired App acceptance.
[Stock SIMPLE native run-sheet](../../docs/LOCAL_ACCEPTANCE.md#stock-simple-hdfs-native-acceptance)

## Stock Kerberos metadata fixture

The `kerberos` profile runs a stock NameNode and an isolated MIT KDC in the
same pinned image. It publishes only NameNode RPC and KDC TCP on loopback.
The KDC enables AES ticket enctypes 18 and 20. Each cohort gives the fixture
client and its explicit NameNode service the selected key type. The stock
NameNode applies the selected authentication, integrity or privacy policy.
The fixture seeds 20 child directories under `/browse` with the stock client.

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py \
  run --profile kerberos --protection privacy --enctype 20
```

The default endpoints are NameNode `127.0.0.1:18020` and KDC
`127.0.0.1:18088`. Supply `--nn-port` and `--kdc-port` before the subcommand
to select another pair. `up`, `verify`, `status` and `down` accept
`--profile kerberos`. `verify` checks the stock service and the seeded path.
`run` passes the fixture keytab to locked Core and Storage Access tests
through a private temporary directory. Core runs Connection and Path Check,
expands 20 distinct Explorer directories and exercises lock and unlock while
an admitted operation retains its loan. The controller checks KDC and NameNode
counters before the separate Storage Access test. Each Core run expects one
ticket group for the Check and expansions, then a fresh group after unlock.
The controller checks the captured test output for fixture key bytes and
asserts that the runtime cache directory contains only the original input.
Each `run` starts a fresh realm and removes its copied input and container.
[Native metadata acceptance](../../docs/LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-metadata-acceptance)

## Stock secure DataNode fixture

The `kerberos-data` profile runs the pinned stock NameNode, DataNode and MIT
KDC. It creates a disposable realm and a private TLS keystore for Hadoop's
`HTTPS_ONLY` service startup. It publishes NameNode RPC, KDC TCP and DataNode
transfer on host loopback. Hadoop's official client seeds
`/browse/oracle.parquet` using 64 KiB blocks, then reads it as the fixture
client and reports the verified SHA-256. Each `run` creates and removes one
owned container and its temporary state.
[Hadoop 3.5.0 secure DataNodes](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/SecureMode.html#Secure_DataNode)

| `--data-protection` | Configured DataNode protection | Transfer encryption key | Configured payload cipher suite |
| --- | --- | --- | --- |
| `token-auth` | authentication | Off | SASL |
| `token-integrity` | integrity | Off | SASL |
| `token-privacy` | privacy | Off | SASL |
| `token-aes` | privacy | Off | AES/CTR/NoPadding |
| `key-3des` | privacy | On, 3DES | SASL |
| `key-aes` | privacy | On, 3DES SASL handshake | AES/CTR/NoPadding |

```sh
for mode in token-auth token-integrity token-privacy token-aes key-3des key-aes; do
  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py \
    run --profile kerberos-data --data-protection "$mode" || exit
done
```

The default is NameNode privacy, ticket enctype 20, and `token-privacy` if
the DataNode mode is omitted. The controller accepts `--nn-port`, `--kdc-port`
and `--dn-port` before the subcommand. `up`, `verify`, `status` and `down`
can also select `--profile kerberos-data`. Use `run` for one reproducible
stock-client proof with automatic cleanup. Its proof records the configured
mode and the Parquet digest. Add `--prisena-transfer` to exercise the
opt-in Rust DataNode client on all six modes. The harness passes
the private fixture keytab to the locked test and checks its captured output
for key bytes. The native application gate is tracked in the DataNode stage.
[#1093](https://github.com/prisena/prisena/issues/1093)

`--prisena-storage-range` runs the Host Storage Access check for the
selected mode. It covers the original file witness, per-link observations,
Vault Lock, cancellation and deadline. `--prisena-host-range` also spawns
the matching confined Parquet Worker. The latter compares Open, Preview,
Page detail, Page bytes and SQL against the local oracle and replaces
`/browse/mutable.parquet` to check the same-length witness change.

```sh
export PRISENA_BUILD_CONFIG="$PWD/build-configs/loopback-development.json"
worker_features=plugin-parquet,query,generate,query-test-controls,remote-sources
cargo build --locked -p prisena-default-worker --bin prisena-default-worker \
  --no-default-features --features "$worker_features"
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py \
  run --profile kerberos-data --data-protection key-aes --prisena-host-range
```

Set `PRISENA_SMOKE_WORKER` when using a Worker binary outside the test
target's profile directory.

## Stock HA and replica fixture

The `ha` profile runs one SIMPLE nameservice, `prisena-ha`, on the same
pinned Hadoop 3.5.0 image. The fixture runs two stock NameNode JVMs, three
JournalNodes with Quorum Journal Manager, and three DataNodes with independent
storage. Its NameNode RPC endpoints are `127.0.0.1:18020` and `127.0.0.1:18021`.
The DataNodes advertise `localhost` with transfer ports 19866 through 19868.
Only those five ports are published on host loopback. The ports starting at
`--nn-port` and `--dn-port` select different consecutive pairs and triples.
[Hadoop 3.5.0 HA with Quorum Journal Manager](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/HDFSHighAvailabilityWithQJM.html)

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py run --profile ha
```

The managed run uses Hadoop's official client before and after moving Active
from `nn1` to `nn2`, then again after stopping `dn1`. It verifies the `/browse`
listing, `/browse/oracle.parquet`'s SHA-256, and the live replica count of every
block. It hashes the temporary file written by the stock client so retry
diagnostics stay separate. The run removes its own fixture on success or failure.

To keep the fixture alive for a client test, start it and drive the same
operations explicitly. The `failover` command demotes the current Active
before promoting its peer. `stop-datanode` returns when the selected JVM exits.
`verify` then waits for the NameNode's live replica report.

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py up --profile ha
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify --profile ha
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py failover
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py stop-datanode dn1
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify --profile ha
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py down --profile ha
```

The HA fixture's stock-client result is tracked in [#1215](https://github.com/prisena/prisena/issues/1215).

### Prisena read across a replica loss

Build the paired confined Parquet Worker, then run the owned HA scenario.

```sh
export PRISENA_BUILD_CONFIG="$PWD/build-configs/loopback-development.json"
worker_features=plugin-parquet,query,generate,query-test-controls,remote-sources
cargo build --locked -p prisena-default-worker --bin prisena-default-worker \
  --no-default-features --features "$worker_features"
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py run --profile ha --prisena-ha-replicas
```

The Host test admits an actual file witness and stops the first replica in
its retained block plan. It reads the original range under the same operation
and verifies the exact bytes, attempt count and final witness. The configured
allowlist admits the advertised `localhost` endpoints. The fixture reads the
stock DataNode client-read counters on container loopback to record which live
peer served the range. The managed run verifies Explorer, Open, Preview,
Page detail and bytes, and SQL against the same oracle on both sides of the loss.
[Stock Hadoop counters](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/metrics/DataNodeMetrics.java) · [#1218](https://github.com/prisena/prisena/issues/1218)

### Refuse erasure-coded and encryption-zone files

Build the same confined Parquet Worker, then run
`python3 -I -B spikes/hdfs-app-acceptance/acceptance.py run --profile ha --prisena-ha-layouts`.
The owned Hadoop 3.5.0 fixture uses the stock XOR-2-1-1024k policy and a local
Java keystore to create one file of each layout. Hadoop reads each copy and
checks it against the tracked Parquet digest. Core verifies both Explorer
labels and the corresponding Open selection refusals.

In the paired Host and Worker test, the Host refuses both initial Open
attempts during file admission. The test opens two ordinary copies of
the oracle. The controller then replaces
those copies at the same paths with a striped file and a file in a newly
created encryption zone. Each original Session refuses live Preview with its
specific reason and preserves its retained Row Group projection. Final
stock verification checks the layout and digest of two known files of each
kind and reports how many samples it verified.
[Hadoop erasure coding](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/HDFSErasureCoding.html) ·
[Hadoop transparent encryption](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/TransparentEncryption.html)
