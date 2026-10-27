# Normal shared-storage HDFS coexistence

On2026-10-28, case **H passed** the exact source-bound normal fixture. One real
Hadoop3.5.0 NameNode and one controlled dual-listener DataNode share actual local
storage. The unmodified ordinary Java client writes/closes/reads back the frozen
346300-byte Parquet oracle and verifies sequential/positioned reads over six
replicated blocks. One GSS connection performs seven real READ_BLOCK/ACKs across
five range groups,14 packets and9 CRC32C chunks, then reaches clean EOF and closes.
Ordinary public-stream reuse is observed; ordinary TCP reuse is not qualified.

The [verification ledger](VERIFICATION.md) preserves failed-first A–G and H's
exact source/input/artifact identities, observed class origins, counters and
cleanup. The [independent H compact record](normal-h-verification.json) binds
105 inputs/5060179 bytes and the successful receipts. All16 children actually
exit0 without timeout/kill/forced cleanup. Actual NN stop/join and DN shutdown
markers are consumed, the KDC has its planned stop/zero wait, and the owned
container exits0, is waited/removed/confirmed absent. Private-state removal
follows waits and is not an erasure claim.

## Exact prerequisite and invocation

Use the explicit cached linux/arm64 image and original ordered328-JAR cohort
in [cohort.json](cohort.json); the controller never pulls. The historical cached
Java17.0.18+8 is a diagnostic base, not a selected shipping runtime. Produce the
matching module pair with the [metadata compiler](../../../../hdfs-jdk-metadata/TESTING.md)
and the matching disjoint server JARs with the [dual-listener compiler](../compile/README.md).
Both producers' successful receipts and exact artifacts are required; a JAR name
or version label is insufficient. Existing proof does not transfer to a new JDK,
module, server or configuration without a new fixed cohort.

Run from the repository root, replacing each absolute path with an explicit local
path and selecting a fresh output directory:

```sh
python3 -I -B spikes/hdfs-dn-coexistence/integration/dual-listener/normal/run_fixture.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --module-build-output /absolute/path/to/qualified-module-build \
  --server-build-output /absolute/path/to/qualified-dual-server-build \
  --output /private/tmp/prisena-dual-normal-fresh
```

The isolated/no-bytecode host flags are required. Source bytes are verified,
compiled into a definition module and executed directly; a source loader or an
unchecked bytecode cache cannot substitute. The read-only input snapshot is at
most8MiB. The network-none/read-only-root container has3GiB memory,2CPUs,512PIDs,
384MiB state tmpfs and128MiB temporary tmpfs. Deadlines, source/output/log ceilings,
actual child waits and independently owned Docker cleanup are enforced.

## Finite local identities and configuration

Fresh fixture-only keytabs, KDC database and TLS store stay in private tmpfs and
private processes. Four explicit identities map to the fixture-only namespace
owner; this proves no production ACL/multi-user/Reader credential isolation.
NN RPC19100 and HTTPS19971, stock transfer19966, GSS transfer19968, DN IPC19967,
DN HTTPS19965 and the existing internal Jetty proxy19969 must all be PID-owned
IPv4 loopback listeners. The NN continues to advertise the stock transfer port.
The client explicitly maps only that endpoint to the GSS port; it uses native
RPC/transfer, never WebHDFS. Stock SASL client/server classes retain original JAR
origins; only the DN loads the controlled module pair and server derivative.

The default-free configuration explicitly supplies Kerberos HTTP type and the
same HTTP principal/keytab for both independent filter paths, aligns image and
edits directories, fixes the existing internal proxy port and sets positive64MiB
RoundRobin additional-volume headroom within384MiB state. The original Java
fallback is1GiB and rejects this small fixture before a normal write. Real space
checks remain active; actual available bytes were not exported. All other caps,
privacy and pass/stop predicates survive. The [exact diagnostic sources](debug-upstream/README.md)
explain these configuration corrections, including the corrected early hostname
hypothesis and the limits of flattened public exception frames.

[CONSUMER.md](CONSUMER.md), [CONFIGURATION.md](CONFIGURATION.md) and
[SERVICE_CONTROL.md](SERVICE_CONTROL.md) retain authored-source wording because
they are immutable executed inputs. New outcomes belong in this page and the
ledger, outside the105-input cohort. Bounded public symbols and source-only
javac diagnostics support nominal bootstrap investigation without exporting raw
service/auth logs, credentials, token bytes or key material.

## Remaining qualification

This finite ordinary/GSS shared-storage result leaves actual NN20 metadata,
ordinary TCP reuse, full authentication/Subject/role/expiry/native/source closure,
shared allocation/funding/concurrency, restart/rollout, maintained runtime delivery,
Host/Reader and native application acceptance open. The application remote path
remains S3. No new positive proof retries or replaces the separately stopped
validation. The [coexistence task](https://github.com/prisena/prisena/issues/826)
remains open, and [the implementation plan](../../../../../docs/HDFS_IMPLEMENTATION_PLAN.md)
tracks the staged application work.
