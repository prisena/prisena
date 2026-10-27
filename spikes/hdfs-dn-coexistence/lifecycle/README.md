# Finite shared transfer lifecycle prerequisite

**Implemented isolated admission/thread/Pipe prerequisite; no DataNode or authentication integration.**
Root selected the reversible16-combined/8-GSS/no-admission-queue cohort and public
seam under standing owner implementation delegation. Immutable lower limits obey
1 <= GSS <= combined, combined <=16 and GSS <=8. These are component constructor
ceilings, not deployed DataNode settings, JVM memory payment or supported capacity.

## Public ownership interface

`PrisenaTransferService` creates three opaque owning listener handles: STOCK_TCP,
GSS_TCP and STOCK_DOMAIN. Their role/service association cannot change. `admit`
atomically reserves combined and GSS-subset capacity before consumer construction
and returns an opaque `PendingTransfer`; it accepts an actual `Closeable` resource.
A foreign handle is refused before ownership transfer. Successful admission moves
peer-close responsibility to the controller. On refusal it attempts one close;
an uncertain close stays caller-owned, faults future admission/clean drain, and
is reported without retaining or formatting an arbitrary exception payload.
Accepted-but-unadmitted socket/backlog/byte ownership is future integration work.

`pending.start(Runnable)` internally constructs and exclusively owns its actual
Thread in the supplied trusted ThreadGroup with a bounded static name prefix.
No Thread, releasePermit, mutable counter or external numeric grant escapes.
A request to close an unstarted peer definitively abandons that pending transfer;
abort/stop/close before start can never restart it. The supplied business Runnable
is the production execution interface, not a test callback for cleanup/payment.
Its failure remains distinct from resource retirement via safe workerFailed state.

Peer close, interrupt and worker finally never refund a running worker. A bounded
caller-driven reaper in `admit`/`awaitRetired`/`awaitDrained` performs an actual
successful Thread.join before retirement/refund. Private state prevents joining
a never-started-later Thread, concurrent joiner duplication and double retirement.
There is no background reaper, completion queue or per-transfer helper thread.
A completed Runnable or caught exception alone is not a joined Thread.

`abortBeforeStart`, `requestPeerClose`, `requestStop` and individual `awaitRetired`
maintain distinct ownership transitions. Service/listener-local `stopAdmission`
fences later admission; `requestStop` additionally closes known peers, abandons
unstarted admissions and interrupts existing workers. `awaitDrained` requires its
admission fence, then joins actual matching workers. One listener's clean drain
cannot erase another listener's peer/worker or reset global metrics. Clean here
means only this controller's settled local obligations, never business success,
whole DataNode shutdown, source quiescence or Job account-zero.

Wait arguments are0..5seconds and use original per-call monotonic elapsed time;
interrupted waits throw and retain obligations. This is not an operation-wide
work quota or a preemptive deadline for arbitrary Java scheduling/Closeable.close.
Close runs outside the controller monitor and may itself block. Construction/start,
close or interrupt uncertainty retains an obligation without retry; no runtime
qualification of those failure/hard-death paths is supplied by normal consumers.
Input resources/Runnables are trusted stable native objects. Callers do not close,
transfer or reuse an admitted peer independently. Domain watcher handoff is absent.

## Executed finite checks and reproduction

Eleven public groups use real JDK Pipe channels, real Threads/latches, and literal
admission outcomes. They cover live-worker no-refund after actual peer close;
pre-start close/stop and restart refusal; shared roles/subset; two acceptor races;
stop incomplete-to-clean; scoped listener stop; immutable dimensions/foreign
handles/wait bounds; actual16/8 plus-one; interrupted wait; business failure; and
64 ordinary start-close races. No fake Closeable, private cleanup mock, counter
inspection or payment surrogate is used. See [TESTING.md](TESTING.md).

From repository root, pass explicit existing local tool/socket paths and a fresh
absolute private output. No ambient Docker selection or user Docker config is used:

```sh
python3 spikes/hdfs-dn-coexistence/lifecycle/run_checks.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --output /private/tmp/prisena-lifecycle-fresh
```

The compiler uses only cached image
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`,
linux/arm64, Temurin17.0.18+8. It overrides entrypoint, strips child environment,
runs network none/read-only with512MiB memory,2CPUs,96PIDs,64MiB tmpfs, bounded
logs and100-second timeout plus5-second kill-after allowance. Only this directory's
explicit source allowlist is privately snapshotted and mounted read-only; output
is separate so the source has no writable bind alias. No whole worktree, keytab,
cache, credentials, historical builder or daemon is mounted/invoked.

Three compiler/runtime tool hashes, Java modules/release bytes, class origins,
source snapshots, exact15-class bytes before/after the public test and a
deterministic-dated production-only JAR are recorded. Annotation processing is
disabled with -proc:none; java-version must succeed. Nested cleanup/source/config
errors remain recorded as uncertainty in the owned controller receipt. The classpath contains only fresh output classes: no external
JAR, current directory, wildcard, Hadoop config or old replacement-class JAR.
This does not qualify an actual Hadoop caller or runtime closure. Each compiler
container is label-checked, actually waited, removed and positively observed
absent; private Docker config is removed. Full public sources/classes/raw logs
remain only in private outputs, with summarized hashes in verification.json.
Historical red/green controllers retain their exact executed bytes/arguments;
the final portable controller has a separate fresh source/artifact identity.

## Still pending

Actual DataNode/Peer/acceptor construction and bind/startup unwind, stock byte-stream
compatibility, shared real throttlers/reconfiguration/outgoing references, domain
watcher ownership transfer, socket backlogs/buffers and accepted-peer limits,
GSS/SASL/authentication, native/JVM byte allocation/funding, allocator/start/close/
join fault and hard-death qualification, rollout and application HDFS remain open.
The count controller is actual local admission, not a memory-payment ledger. No
existing source pin/manifest/lock or historical proof is changed. Source identities
in source-inventory.json are design references, not a newly qualified derivative.
The interrupted separate SASL validation remains stopped and unqualified.
