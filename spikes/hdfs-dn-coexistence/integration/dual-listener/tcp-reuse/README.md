# Finite ordinary-client TCP reuse

On2026-10-28, normal case **D passed**: two complete first-block reads retain
one actual worker and TCP peer, with observations taking12ms/11ms and38ms in
total. All17 children exit0 normally, with actual service stops and owned Docker
wait/removal/explicit absence. The [ledger](VERIFICATION.md) preserves failed-first
A–C, exact source/receipt identities and the [independent compact result](case-d-root-verification.json).
This qualifies only that finite case; the remaining gates below stay open.

This separate excluded fixture extends the immutable
[normal shared-storage cohort](../normal/README.md). It repeats that genuine
one-NameNode/one-DataNode ordinary/GSS seed, then checks whether one stock Java
client reuses one actual TCP peer for two complete reads of the first block.
The application remote path remains S3. This source is outside the Cargo
workspace and supplies no application, Reader, dependency or distribution
acceptance.

The exact historical Java17.0.18+8 image, two controlled modules and disjoint
DataNode derivatives remain the diagnostic baseline from H. They are not a
selected shipping Java release. The original105 H inputs and original manifest
remain byte-for-byte unchanged in their own read-only `/input` snapshot. The
additional source cohort has its own read-only `/reuse-input` snapshot and
manifest; no new file is added to H's manifest.

## Observation and authority

The new public reader opens one `FSDataInputStream` and performs exactly two
positioned `readFully(0,65536)` calls. Each complete first-block result matches
the frozen independent local Parquet oracle and preserves the stream position.
Private barriers pause the reader after each successful read while the parent
observes its real PID-owned socket. No extra READ is issued by observation.

The server's existing synchronous DEBUG clienttrace path runs through the exact
SLF4J1.7.36/reload4j1.2.22 classes. One fixture-only public `Layout` selects the
dedicated client label and emits bounded metadata for exactly two READ events.
Its weak reference compares the actual first and second `Thread` objects;
numeric thread ID and changing thread names do not prove identity. It uses no
private Peer/status getter and supplies no resource or lifecycle authority.
Source references and original modes/licenses are preserved under `reference/`.

The parent correlates the two real rows, the public first-block name and both
loopback socket endpoints. Each endpoint must belong to its actual client/DN
PID, remain ESTABLISHED and retain its own inode and tuple across phases. The
two endpoints have different inodes and reversed tuples. Row transfer bytes
are66048:65536 data plus512 checksum bytes; they are neither the logical read
count nor the protected wire-byte count.

Each observation has a1s budget, and both finish within2s of the first public
barrier. The unchanged client cache expiry is3000ms, capacity16; server keepalive
is5000ms. The fixture does not increase these values to obtain reuse. Each
PID-owned FD census scans at most1024 entries, each link at most4096 characters;
the TCP table remains bounded to64KiB/512 rows. This observer scan ceiling is
separate from server capacity or application resource authority. Same-peer
second READ supports only the source-derived inference that the first client
status was consumed before the next operation. Final client-status write and
final server consumption remain independently unqualified.

Reader and Layout outputs always retain their own transport qualification as
false. The higher-level controller may qualify this finite case only after the
independent correlation, real child waits, normal service stops, private-state
removal and stable before/after source/runtime/class facts. The Host additionally
requires normal container exit/wait0, owned removal and explicit absence.
No whole-process resource closure follows from these observations.

## Exact invocation and limits

Use the explicitly cached image and the same successful module/server producer
outputs required by the [normal fixture](../normal/README.md). Both strict
source-only Java compilation and the complete expected class set are checked
before fixture TLS/password/Kerberos configuration or credential generation.
The exact default-free Hadoop configuration omits the empty XML domain-socket
path; the reader requires its raw value to be absent and both short-circuit and
domain-socket data traffic to remain explicitly false.
New class bytes are measured from actual compilation, never invented in the
cohort. `cohort.json` binds source facts and expected class origins; it does not
claim that upstream source is equivalent to vendor binaries.

Run from the repository root, substituting explicit local paths and a fresh
output directory:

```sh
python3 -I -B spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse/run_fixture.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --module-build-output /absolute/path/to/qualified-module-build \
  --server-build-output /absolute/path/to/qualified-dual-server-build \
  --output /private/tmp/prisena-tcp-reuse-fresh
```

The two manifests together are bounded by8MiB/512 files; the new snapshot has
at most128 inputs. The container retains network-none, read-only root,3GiB
memory,2CPU,512PIDs,384MiB state tmpfs,128MiB temporary tmpfs and360s outer
deadline with10s kill-after. It never pulls an image or accesses production.
Every actual process is retained and waited. The new reader has its own private
command-pipe owner, distinct from H's STOP-controlled services; unknown writes
or closes are not repeated to manufacture clean completion.

Only fixed structured public facts and bounded source-only compiler diagnostics
leave private container state. Raw service/authentication/reader/trace logs,
passwords, profiles containing secrets, keytabs and tokens are not exported.
Historical authored UNBOUND drafts are preserved under `authored/`; the bound
entry points and their own cohort are the current runnable sources. Authored
draft claims describe their creation time, not a later runtime result. The
[verification index](verification.json) owns the later results; frozen source
cohort pre-execution flags do not replace that ledger.

## Qualification still open

This finite case does not qualify general ordinary load, shared-resource
funding, concurrency, restart/rollout, other DataNodes or replicas, actual NN20,
full authentication/credential isolation, maintained runtime delivery, or native
application behavior. The independently stopped validation remains stopped and
unqualified. [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826)
remains open; the [implementation plan](../../../../../docs/HDFS_IMPLEMENTATION_PLAN.md)
tracks the remaining application stages.
