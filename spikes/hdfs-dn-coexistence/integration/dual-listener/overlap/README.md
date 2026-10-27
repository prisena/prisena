# Four established mixed peers after valid reads

Normal case **A passed** on 2026-10-28. Two ordinary Java readers and two GSS
readers completed real oracle-matched reads against one actual NameNode,
DataNode and storage. Two passive censuses found all four connections together
in ESTABLISHED state, with stable PID-owned endpoint identities. First GO through
all FINISH commands took 409 ms. All 20 child processes actually returned zero
and normal service/container cleanup completed. The [ledger](VERIFICATION.md)
and [compact result](case-a-root-verification.json) bind this finite observation
to exact sources and private structured receipts.

This excluded fixture extends the immutable [normal cohort](../normal/README.md)
and borrows inventoried source fragments from the separately qualified
[ordinary TCP-reuse fixture](../tcp-reuse/README.md). Neither earlier source
cohort is edited. The application remote path remains S3; this is outside the
Cargo workspace and grants no application, Reader or distribution acceptance.
The historical Java 17.0.18+8 image, two controlled module overlays and DataNode
derivatives remain a diagnostic baseline, not a selected shipping Java release.

## What is observed

The unchanged seed consumer creates, closes and reads the six-block 346300-byte
file against the independent local Parquet oracle. Four fresh processes then
use that same closed file read-only. Each ordinary process performs one complete
positioned `readFully(0, 65536)` and preserves position zero. Each GSS process
retains the inventoried H session and performs one range at offset 17, length
1025, with checksum/status observations. Observing the peers issues no extra
READ and adds no private peer or status getter.

Every reader record exists before the first reader starts, and every returned
process handle is retained before any READY wait. READY follows explicit login
and the public closed-file witness, but precedes the ordinary stream open or GSS
session construction. After GO, successful readers report READ_HELD and retain
their connection until FINISH plus EOF. The two ordinary peers can be cached
between their completed positioned read and stream close; this does not prove
simultaneous active payload reads or a shared funding/throttler bound.

Each census checks the four actual reader owners and unchanged DN owner, their
common numeric network namespace and stable before/after FD maps. One bounded
DN TCP table contains all four client FD-owned endpoints and their four reversed
DN FD-owned endpoints together. The eight inodes are distinct; each PID, FD,
inode and tuple remains stable across both censuses. Ordinary peers use port
19966 and GSS peers use port 19968. Only selected facts and shared-table metadata
are exported; the raw table and raw logs stay private.

The fixed two-second budget starts at the first GO attempt and includes all
four reads, both complete censuses and all FINISH/EOF writes. Each census has a
one-second ceiling. Cache capacity 16 / expiry 3000 ms and DN keepalive 5000 ms
are unchanged. An FD census scans at most 1024 entries, each link at most 4096
characters; the TCP table is at most 64 KiB / 512 rows. These observation limits
are separate from service admission and application resource authority.

The leaf reports never qualify the combined observation themselves. The inner
controller requires all four successful data/close reports, two correlated
censuses, 20 actual zero waits, NN/DN stop-return markers, planned KDC stop,
private-state removal and stable source/runtime/class facts. The Host also
requires normal container exit/wait zero, owned removal, explicit absence,
private Docker-config removal and actual waits for all CLI children. Unknown
command or close outcomes remain failures, with retained ownership until actual
reaping. A normal pre-GO withdrawal can exit zero after clean retirement but
never counts as a successful read or repairs the overall result.

## Invocation and source boundary

Use the explicit cached image and qualified producer outputs required by the
[normal fixture](../normal/README.md), with a fresh absolute output directory:

```sh
python3 -I -B spikes/hdfs-dn-coexistence/integration/dual-listener/overlap/run_fixture.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --module-build-output /absolute/path/to/qualified-module-build \
  --server-build-output /absolute/path/to/qualified-dual-server-build \
  --output /private/tmp/prisena-four-overlap-fresh
```

The original H105 snapshot remains read-only at `/input`; the additional 64
inputs have a separate read-only `/overlap-input` snapshot. Including both
manifests, 171 files total 6113590 bytes, within 8 MiB / 512 files and the new
snapshot's 128-input ceiling. Both source manifests preserve modes. The acyclic
binding runs from non-driver inputs to cohort, inner driver and Host driver.
Strict warnings-denied compilation of six complete Java sources and the exact
16-class set precedes configuration, secret generation, TLS and keytabs. Actual
class hashes are measured after compilation; the source cohort never invents
them or proves equivalence to vendor binary sources.

Resources remain network-none, read-only root, 3 GiB memory, 2 CPUs, 512 PIDs,
384 MiB state tmpfs, 128 MiB temporary tmpfs and a 360-second outer deadline with
10-second kill-after. The fixture never pulls an image or accesses production.
Only bounded structured public facts and source-only compiler diagnostics leave
private container state. No keytabs, passwords, tickets/tokens or raw
service/authentication/reader logs are exported. Authored draft history under
`authored/` is immutable provenance; its creation-time UNBOUND statements and
cohort pre-execution flags are distinct from later results in
[verification.json](verification.json).

## Remaining qualification

This passes one finite four-peer-presence case. It does not qualify simultaneous
active reads, shared memory/funding/throttler capacity, general ordinary load,
restart/upgrade/rollback, other DNs/replicas, actual NN20, full authentication,
source/native closure, production credential confinement or application HDFS.
Final client-status write and final server consumption remain unqualified.
The stopped validation remains stopped and independently unqualified.
[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826)
remains open; the [implementation plan](../../../../../docs/HDFS_IMPLEMENTATION_PLAN.md)
tracks later application stages.
