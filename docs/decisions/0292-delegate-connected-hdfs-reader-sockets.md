# ADR-0292: Delegate connected TCP sockets to the HDFS Reader

- **Date:** 2026-11-11
- **Status:** Accepted by the owner on 2026-11-11. Transport implementation and
  independent source and native qualification remain pending.
- **Scope:** The existing opt-in, single-Parquet Stage F profile on macOS.
  Related: [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md),
  [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md),
  [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md),
  [Reader qualification #813](https://github.com/prisena/prisena/issues/813).

## Context

ADR-0228 requires OS confinement to the frozen numeric NN and mapped GSS DN TCP
tuples. On macOS 27.0.1 (26A434, arm64), an offline launch used a Reader built
from the same sources as its Host, based on `555d1290` with the terminal
delivery fix. The Host wrote the bootstrap and observed exit class 134 at the
confinement stage before Hello and private supply. In isolated C controls under
the same outer sandbox, `sandbox_init` returned 0 for deny-default alone and
−1 both for a literal IP/TCP/port rule and for the tested equivalent
`require-all` rule. This evidence identifies the offline failure on that
platform and with those profiles. The first backend error of the separate
live App Open remains unknown.

The [pinned Bazel networking test](https://bazel.googlesource.com/bazel/%2B/696734cfd3d338d04a885fa65b996ece43fe365c/src/test/shell/bazel/bazel_sandboxing_networking_test.sh#264)
documents and exercises the broader `localhost` filter on macOS, which can
match the machine's non-loopback addresses. A `localhost` rule would widen
the selected endpoint grant. A broad network grant with Rust-only endpoint
checks would lose the OS boundary.

A separate C probe on owned ephemeral IPv4 loopback established that a child
could enter deny-default Seatbelt, receive one already connected TCP FD over
an inherited Unix stream, verify its peer and exchange sentinel bytes in both
directions. A new direct connect from that child returned `EPERM`. The
observation SHA-256 is
`29d734a1e8233a47685809a06c8aea45ea4084eda43a526b9e81ee7448359229`.

An independent Rust component probe reused the formal Worker build's locked
Tokio 1.53.1 library. After entering deny-default Seatbelt on owned loopback,
the child received one connected TCP FD with `SCM_RIGHTS`, checked the exact
peer and verified `FD_CLOEXEC`. It set nonblocking mode, adopted the socket
with `tokio::net::TcpStream::from_std` and exchanged bytes in both directions
within the timeout. A direct connect to the same peer returned `EPERM`. The
observation SHA-256 is
`afc28fbfd7d440b6fe29388fd61caddcf3da89082eb20ce7647d3bf87cb05a72`.
Both probes are component evidence. The signed Reader role and HDFS workflow
still require separate qualification.

## Decision

1. Give the confined, same-binary Reader only connected TCP rights. The Host
   dials on demand from its immutable table for the actual Job, Source,
   Connection Revision, Credential Binding, Credential Generation, Worker and
   Reader epochs, and readiness. The Reader requests a role and ordinal, with
   the bound phase and monotonic attempt. The Host resolves the corresponding
   exact numeric IP/port and service from the frozen table. It checks current
   authority and the original deadline before dialing and again before transfer,
   and checks the actual connected peer. Preserve the existing NN and mapped
   GSS DN endpoint policy.
   Keep the deny-default Reader profile and qualify only its required base
   runtime and already connected rights. New outbound connections, retargeting,
   listeners, DNS, UDP, KDC and authentication-file access remain denied.
2. Version the private dial request and reply and bind them to the actual
   inherited channel and original Grant. After confined Hello and complete
   Grant/source/capsule consumption, reuse FD 205 for both directions. The
   existing Host supervisor drives this exchange and FD 204 without an
   additional lane or task. FD 204 retains startup, barrier, cancellation/EOF
   and reporting. FD 206 remains the Format Worker's bounded range channel.
   A successful reply carries exactly one connected TCP right. The Reader
   checks correlation, order, descriptor count, type, flags and exact peer
   before consuming it once. Refusals and retirement replies carry zero rights.
   Malformed, replayed, foreign, extra or late rights close under the original
   custody rules. The [fixed private codec](../../crates/prisena-format-plugin-contract/src/reader_dial.rs)
   uses an 80-byte frame. A Retire names the original Dial sequence. The Host
   checks the next sequence and actual attempt ownership, and the Reader checks
   the expected reply and actual right count on the inherited channel.
3. The Host dialer handles socket creation, connection, verification and
   transfer. It receives no request payload, block token or Reader credential.
   Existing Host acquisition and service-only supply keep their separate
   ownership and post-Hello ordering. The Reader alone performs GSS and native
   NN/DN protocol and data IO. The Format Worker still receives bounded ranges
   and Host-correlated completion. No proxy, Host body reader, credential
   refresh or alternative endpoint follows from this grant. The Reader closes
   payload work and its connections before the reserved final NN observation.
   Publication still requires the current original witness, actual Reader reap
   and the Host's one-use receipt.

## Original ownership

The Host dialer consumes the physical attempt from the same Job's existing
Reader transport assignment before socket creation. Its one issuance ledger
enforces the disjoint NN payload, DN and final NN shares. The Reader checks the
same attempt and keeps its existing protocol and byte bounds. It receives no
second spendable allowance. A failure or unused attempt does not return spent
units. Preserve the existing concurrency, task, byte and time ceilings.
The two armed positive endpoint probes use distinct `ProbeNameNode` and
`ProbeDataNode` phases. Only the finite barrier authority may issue each once
from the existing seven-unit test reclassification. Payload and final attempts
cannot use those units, and the Grant's physical total stays fixed.

Quote and pay before construction for the actual socket and its initial and
configured capacity bounds, Host controls and sender FD, in-flight right and
receiving FD overlap, and IPC/Reader import controls. Read back the actual
capacities at the selected source boundaries. Retain the original socket and
attempt custody across the handoff. Sender close, a delivery ACK, cancellation
or timeout alone does not prove receiver close. A replacement requires known
retirement of the prior attempt. On unknown ownership retain the actual debt,
close admission and use the existing cancel/join or kill/reap path. The
[Reader accounting guide](../HDFS_ACCOUNTING.md) still governs independent
late aliases and account retirement.

## Gates before activation

- On the exact signed App/Worker/Reader, SDK and source cohort, prove
  post-Hello FD transfer and Rust/Tokio adoption, exact IPv4/IPv6 peer checks,
  actual two-way IO, and that the confined Reader cannot establish a new
  connection even to an authorized tuple or retarget an issued socket. Check
  denial with independently reachable owned controls for KDC, DNS, stock DN
  and unapproved endpoints, plus the existing UDP and file probes.
- Verify the production request, handoff and transport sources against the
  exact compiled layouts and platform capacities. Exercise wrong, foreign,
  stale and replayed requests and rights, extra or missing descriptors,
  partial transfer, bounds, cancellation, revocation, Host death, and failures
  at each ownership cut. Confirm real close, join, reap and original payment
  retirement, including recovery of an independent Job after an isolated
  failure. Refresh the selected source and build identity for both ends.
- Qualify C2 and the paired [Stage F workflow](../LOCAL_ACCEPTANCE.md#hdfs-finite-stage-f-current-paired-native-gates)
  on the owned Hadoop fixture. A positive NN or GSS DN check uses an actually
  granted FD. Direct-connect denial and outside positive controls are separate
  evidence. The private observation codec keeps its 512-byte frame and uses a
  new version and plan binding. The two positive results describe a checked
  connected right and actual close. Missing initial capacity readback remains
  unavailable, and configured capacities require actual readback. Runtime
  producers, the native output encoder and generated WebView validators must
  agree before activation. [ADR-0291](0291-keep-reader-acceptance-observations-on-original-funding.md)
  still governs publication, cleanup and evidence ordering. A loopback echo
  does not qualify HDFS or the native UI workflow.
