# Lifecycle public verification

2026-10-27. README recorded the selected public seam before the first test. This
is a finite standard-library local lifecycle prerequisite; all actual DataNode,
acceptor, throttler, watcher, authentication, native-memory and app gates remain open.
No historical authentication builder or stopped validation was executed.

## Actual vertical red/green

1. `/private/tmp/prisena-lifecycle-red-1-20261027` compiled and executed the real
   Pipe/Thread/latch consumer. Actual peer close correctly kept cross-listener
   admission refused while the worker lived; after releasing that worker, the
   public await failed at `joined retirement not implemented`. Implementing the
   caller-driven successful join/retirement made the same test pass in
   `prisena-lifecycle-green-1-20261027`.
2. `prisena-lifecycle-red-2-20261027` exposed a real defect: a closed-before-start
   pending still returned STARTED. Definite unstarted close now marks abandonment,
   retires after known resource close and refuses start. The same public test and
   the admitted-but-never-started service-stop case pass in green2. The stop case
   was not reached before the first failed assertion in red2, so it is not a
   separately invented red.
3. A focused partial static review identified STARTING-to-ABORTING after another
   caller already closed the peer: the CLOSED fast-path omitted retirement of
   that now-definitively-unstarted owner. The64-real-race public consumer failed
   in red3 with the explicit retired-owner assertion. Rechecking retireIfReady
   on that known-close path made green3 pass all11 groups. No private hook,
   fabricated Closeable or fault callback was used to schedule this ordinary race.

Remaining boundary consumers qualified already implemented behavior, not additional
red cycles. There was no compilation/expectation correction in the three red/green
cycles. Source review also required a normally returned join before retirement;
observing TERMINATED in an interrupted join's finally is not sufficient by itself.
The real interrupted-caller test confirms a still-live worker keeps its admission.

## Genuine finite consumers

All tests use the public interface. Actual owned JDK Pipe source channels close
and can be observed closed; test-owned sink channels close separately. Real
external acceptor/waiter threads join, and hidden service workers retire only
through the controller. Latches control public business work without exposing a
Thread or private controller state. A held winner stays admitted until both
admission racers finish.64 normal start/close races cover both started and
known-unstarted outcomes without a test-only scheduling callback.

Public outcomes cover:

- Peer close while a worker remains live cannot refund capacity; actual join
  restores it. Idempotent retirement/abort never multiplies allowances.
- Closing/stopping before start abandons prepared admissions and refuses later
  start; abort cannot refund a started worker.
- Stock TCP, GSS TCP and stock domain roles share combined admission with a GSS
  subset. Literal lower limits and exact16/8 plus-one refusals are exercised.
- One listener's stop/clean drain leaves the other's actual peer, subset and
  worker admission live. Open admission is not a clean service stop.
- Stop closes actual resources and interrupts, yet stays incomplete while a
  worker deliberately remains alive. The clean result follows real join.
- A real waiting caller interrupt preserves the live worker's obligation;
  another successful join later settles it. This is not native failure injection.
- A business Runnable actually throws; its failure remains separate from joined
  resource retirement. No exception message is logged by the controller.
- Invalid dimensions, foreign listener association and negative/above-five-second
  wait arguments refuse without taking resource authority or overflowing nanos.

This does not prove bounded allocator/JVM byte ownership, arbitrary Closeable.close
wall time, Thread constructor/start failure, ambiguous close/interrupt outcome,
join/hard-death fault cleanup, domain watcher transfer or actual DataNode shutdown.
Only normal real Pipe closures and the recorded ordinary business/waiter paths ran.

## Exact compiler and evidence

Every run used the cached exact linux/arm64 image with network none, source/root
read-only, a private source snapshot disjoint from writable output, explicit
private Docker configuration and no service/authentication inputs. Java sources
compile with --release 17, UTF-8, -Xlint:all and -Werror. Runtime uses only fresh
classes and standard java.base. The three actual tools and Java module/release
bytes are bound; actual controller class origin and bootstrap Pipe module are
observed. Class/JAR hashes and source/artifact before/after identities are retained.
The JAR includes production package classes only, with a fixed archive timestamp.
No external compiler/test JAR or copied Hadoop class appears on the classpath.

All owned red/green containers were positively label-checked, waited and removed;
precise no-such-container observations and private-config removal are recorded.
Historical CLI/controller bytes remain in their exact private snapshots. The
portable explicit --docker-cli/--docker-socket entrypoint is subsequently run as
its own final cohort; its new hash is not assigned to historical runs. Raw public
logs/classes/binaries remain in private output, never the repository.

The final compiler-proof refinement separately captures the exact15-class set
and hashes before the public test, rejects any additional/missing class, and
requires identical set/bytes afterwards. Annotation processing is disabled with
-proc:none, and the actual java-version command must succeed. The host controller
records nested cleanup/source/config failures before its final controller receipt;
only the normal successful cleanup path is runtime-qualified. Earlier receipts
retain their original controller/class-capture limitations without rewritten hashes.

Source review also avoids repeated immediate joins when the worker is already
joined but another caller's peer close is still in progress: the existing monitor
wait retains the same deadline and ownership. This source-level refinement has
no synthetic blocking-Closeable test or new close-fault qualification. Fresh final
checks bind its new Java classes; older passing class hashes stay historical.
