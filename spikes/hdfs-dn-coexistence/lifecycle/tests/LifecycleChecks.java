import java.nio.channels.Pipe;
import java.time.Duration;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import org.apache.hadoop.hdfs.server.datanode.prisena.PrisenaTransferService;
import org.apache.hadoop.hdfs.server.datanode.prisena.PrisenaTransferService.*;

public final class LifecycleChecks {
  private static void check(boolean condition, String message) {
    if (!condition) { throw new AssertionError(message); }
  }
  private static void await(CountDownLatch latch) throws InterruptedException {
    check(latch.await(3, TimeUnit.SECONDS), "finite latch deadline");
  }
  private static void waitForRelease(CountDownLatch gate) {
    boolean interrupted = false;
    while (true) {
      try { gate.await(); break; }
      catch (InterruptedException signal) { interrupted = true; }
    }
    if (interrupted) { Thread.currentThread().interrupt(); }
  }
  private static void liveWorkerCloseDoesNotRefund() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("lifecycle-checks"), "lifecycle-worker");
    CountDownLatch running = new CountDownLatch(1), release = new CountDownLatch(1);
    Pipe first = Pipe.open();
    PendingTransfer pending = service.admit(service.listener(Role.STOCK_TCP), first.source());
    try {
      check(pending.start(() -> { running.countDown(); waitForRelease(release); }) == StartResult.STARTED,
          "actual worker starts");
      await(running);
      check(pending.requestPeerClose() == CloseResult.CLOSED && !first.source().isOpen(),
          "real owned Pipe closed");
      Pipe second = Pipe.open();
      try {
        try {
          service.admit(service.listener(Role.GSS_TCP), second.source());
          throw new AssertionError("live worker capacity refunded on peer close");
        } catch (AdmissionException refused) {
          check(refused.reason() == Rejection.COMBINED_LIMIT && !second.source().isOpen(),
              "another listener is refused and actual rejected peer closes");
        }
      } finally { second.source().close(); second.sink().close(); }
      release.countDown();
      check(pending.awaitRetired(Duration.ofSeconds(3)) == Retirement.RETIRED,
          "retirement must join actual completed worker");
      Pipe third = Pipe.open();
      try {
        PendingTransfer replacement = service.admit(service.listener(Role.GSS_TCP), third.source());
        check(replacement.abortBeforeStart(), "released slot admits a new exact owner");
      } finally { third.source().close(); third.sink().close(); }
    } finally {
      release.countDown();
      service.requestStop();
      first.source().close(); first.sink().close();
    }
    System.out.println("PASS peer close cannot refund a live actual worker; join restores admission");
  }
  private static void unstartedCloseAndStopNeverAllowLaterStart() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("unstarted-checks"), "unstarted-worker");
    Pipe first = Pipe.open(), second = Pipe.open();
    try {
      PendingTransfer closed = service.admit(service.listener(Role.STOCK_DOMAIN), first.source());
      check(closed.requestPeerClose() == CloseResult.CLOSED && !first.source().isOpen(),
          "known pre-start peer closes");
      check(closed.start(() -> { throw new AssertionError("closed peer worker must not run"); })
          == StartResult.REFUSED, "closed-before-start transfer cannot start later");
      check(closed.awaitRetired(Duration.ZERO) == Retirement.RETIRED, "known unstarted close retires");
      PendingTransfer abandoned = service.admit(service.listener(Role.GSS_TCP), second.source());
      service.requestStop();
      check(!second.source().isOpen(), "stop closes actual admitted unstarted peer");
      check(service.awaitDrained(Duration.ZERO) == Drain.DRAINED,
          "stop abandons unstarted admission without fictitious worker join");
      check(abandoned.start(() -> { throw new AssertionError("abandoned worker must not run"); })
          == StartResult.REFUSED, "aborted pending cannot be restarted");
    } finally {
      service.requestStop();
      service.awaitDrained(Duration.ofSeconds(3));
      first.source().close(); first.sink().close(); second.source().close(); second.sink().close();
    }
    System.out.println("PASS pre-start peer close and service stop abandon ownership and refuse later start");
  }
  private static void refuses(PrisenaTransferService service, Role role, Rejection reason) throws Exception {
    Pipe peer = Pipe.open();
    try {
      try {
        service.admit(service.listener(role), peer.source());
        throw new AssertionError("unexpected transfer admission");
      } catch (AdmissionException refusal) {
        check(refusal.reason() == reason && refusal.peerClose() == CloseResult.CLOSED
            && !peer.source().isOpen(), "exact refusal closes actual peer once");
      }
    } finally { peer.source().close(); peer.sink().close(); }
  }
  private static void sharedRolesAndSubsetUseOneAdmissionOwner() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(3, 1),
        new ThreadGroup("subset-checks"), "subset-worker");
    Pipe[] peers = { Pipe.open(), Pipe.open(), Pipe.open(), Pipe.open() };
    PendingTransfer[] pending = new PendingTransfer[4];
    try {
      pending[0] = service.admit(service.listener(Role.GSS_TCP), peers[0].source());
      refuses(service, Role.GSS_TCP, Rejection.GSS_LIMIT);
      pending[1] = service.admit(service.listener(Role.STOCK_TCP), peers[1].source());
      pending[2] = service.admit(service.listener(Role.STOCK_DOMAIN), peers[2].source());
      refuses(service, Role.STOCK_TCP, Rejection.COMBINED_LIMIT);
      check(pending[1].abortBeforeStart() && pending[1].abortBeforeStart(),
          "one aborted owner retires exactly once");
      refuses(service, Role.GSS_TCP, Rejection.GSS_LIMIT);
      pending[3] = service.admit(service.listener(Role.STOCK_DOMAIN), peers[3].source());
      refuses(service, Role.STOCK_TCP, Rejection.COMBINED_LIMIT);
    } finally {
      service.requestStop();
      check(service.awaitDrained(Duration.ofSeconds(3)) == Drain.DRAINED, "all prepared owners retire");
      for (Pipe peer : peers) { peer.source().close(); peer.sink().close(); }
    }
    System.out.println("PASS stock TCP domain and GSS share combined capacity and a GSS subset");
  }
  private static void admissionRaceKeepsWinnerUntilBothAcceptorsFinish() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("race-checks"), "race-worker");
    Pipe[] peers = { Pipe.open(), Pipe.open() };
    PendingTransfer[] winners = new PendingTransfer[2];
    Throwable[] failures = new Throwable[2];
    CountDownLatch ready = new CountDownLatch(2), go = new CountDownLatch(1);
    Thread[] acceptors = new Thread[2];
    for (int i = 0; i < 2; ++i) {
      final int index = i;
      acceptors[i] = new Thread(() -> {
        ready.countDown();
        try {
          await(go);
          try {
            winners[index] = service.admit(service.listener(index == 0 ? Role.STOCK_TCP : Role.GSS_TCP),
                peers[index].source());
          } catch (AdmissionException refusal) {
            check(refusal.reason() == Rejection.COMBINED_LIMIT && !peers[index].source().isOpen(),
                "race loser closes actual peer");
          }
        } catch (Throwable failure) { failures[index] = failure; }
      }, "actual-acceptor-" + i);
      acceptors[i].start();
    }
    try {
      await(ready); go.countDown();
      for (Thread acceptor : acceptors) {
        acceptor.join(3000); check(!acceptor.isAlive(), "actual acceptor joins");
      }
      check(failures[0] == null && failures[1] == null, "race has no hidden consumer failure");
      check((winners[0] == null) != (winners[1] == null), "one actual admission winner");
      PendingTransfer winner = winners[0] == null ? winners[1] : winners[0];
      check(winner.abortBeforeStart(), "winner kept live until both race participants joined");
    } finally {
      go.countDown(); service.requestStop();
      check(service.awaitDrained(Duration.ofSeconds(3)) == Drain.DRAINED, "race owners retire");
      for (Pipe peer : peers) { peer.source().close(); peer.sink().close(); }
    }
    System.out.println("PASS two real acceptor threads cannot over-admit a shared slot");
  }
  private static void stoppedLiveWorkerRemainsIncompleteUntilActualJoin() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("stop-checks"), "stop-worker");
    Pipe peer = Pipe.open();
    CountDownLatch running = new CountDownLatch(1), release = new CountDownLatch(1);
    PendingTransfer pending = service.admit(service.listener(Role.GSS_TCP), peer.source());
    try {
      check(service.awaitDrained(Duration.ZERO) == Drain.ADMISSION_OPEN, "open admission is not clean stop");
      check(pending.start(() -> { running.countDown(); waitForRelease(release); }) == StartResult.STARTED,
          "actual stop worker starts");
      await(running); service.requestStop();
      check(!peer.source().isOpen(), "stop closes actual peer");
      check(service.awaitDrained(Duration.ZERO) == Drain.INCOMPLETE,
          "close and interrupt cannot report a still-live worker as drained");
      refuses(service, Role.STOCK_TCP, Rejection.STOPPED);
      check(!pending.abortBeforeStart(), "abort cannot refund a started worker");
      release.countDown();
      check(service.awaitDrained(Duration.ofSeconds(3)) == Drain.DRAINED, "actual joined stop completes");
      check(pending.awaitRetired(Duration.ZERO) == Retirement.RETIRED, "retirement remains idempotent");
      check(pending.start(() -> { }) == StartResult.REFUSED, "retired hidden thread cannot restart");
    } finally {
      release.countDown();service.requestStop();service.awaitDrained(Duration.ofSeconds(3));
      peer.source().close();peer.sink().close();
    }
    System.out.println("PASS stop stays incomplete while worker lives and becomes clean only after join");
  }
  private static void listenerStopDoesNotEraseAnotherListenersWorker() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(2, 1),
        new ThreadGroup("listener-checks"), "listener-worker");
    Pipe stockPeer = Pipe.open(), gssPeer = Pipe.open(), domainPeer = Pipe.open();
    CountDownLatch running = new CountDownLatch(2), stockRelease = new CountDownLatch(1),
        gssRelease = new CountDownLatch(1);
    PendingTransfer stock = service.admit(service.listener(Role.STOCK_TCP), stockPeer.source());
    PendingTransfer gss = service.admit(service.listener(Role.GSS_TCP), gssPeer.source());
    try {
      check(stock.start(() -> { running.countDown();waitForRelease(stockRelease); }) == StartResult.STARTED,
          "stock worker starts");
      check(gss.start(() -> { running.countDown();waitForRelease(gssRelease); }) == StartResult.STARTED,
          "GSS worker starts");
      await(running);service.requestStop(service.listener(Role.STOCK_TCP));
      check(!stockPeer.source().isOpen() && gssPeer.source().isOpen(), "one listener stop preserves other peer");
      check(service.awaitDrained(service.listener(Role.STOCK_TCP), Duration.ZERO) == Drain.INCOMPLETE,
          "stopped listener still has actual worker");
      stockRelease.countDown();
      check(stock.awaitRetired(Duration.ofSeconds(3)) == Retirement.RETIRED, "stock worker joined");
      check(service.awaitDrained(service.listener(Role.STOCK_TCP), Duration.ZERO) == Drain.DRAINED,
          "listener-local clean drain is scoped");
      refuses(service, Role.GSS_TCP, Rejection.GSS_LIMIT);
      PendingTransfer domain = service.admit(service.listener(Role.STOCK_DOMAIN), domainPeer.source());
      refuses(service, Role.STOCK_DOMAIN, Rejection.COMBINED_LIMIT);
      check(domain.abortBeforeStart(), "independent domain admission retires once");
      refuses(service, Role.STOCK_TCP, Rejection.STOPPED);
      check(gss.awaitRetired(Duration.ZERO) == Retirement.INCOMPLETE, "other worker was never refunded");
    } finally {
      stockRelease.countDown();gssRelease.countDown();service.requestStop();
      check(service.awaitDrained(Duration.ofSeconds(3)) == Drain.DRAINED, "all scoped owners join");
      for (Pipe peer : new Pipe[] { stockPeer, gssPeer, domainPeer }) { peer.source().close();peer.sink().close(); }
    }
    System.out.println("PASS listener-local stop preserves another listeners peer subset and worker ownership");
  }
  private static void immutableLimitsAndListenerIdentityAreValidated() throws Exception {
    for (int[] dimensions : new int[][] { {0, 1}, {17, 1}, {16, 9}, {2, 3}, {1, 0} }) {
      try { new Limits(dimensions[0], dimensions[1]);throw new AssertionError("bad limits accepted"); }
      catch (IllegalArgumentException expected) { /* Literal selected bounds. */ }
    }
    PrisenaTransferService service = new PrisenaTransferService(new Limits(16, 8),
        new ThreadGroup("identity-checks"), "identity-worker");
    PrisenaTransferService foreign = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("foreign-checks"), "foreign-worker");
    Pipe peer = Pipe.open();
    try {
      for (Duration invalid : new Duration[] { Duration.ofNanos(-1), Duration.ofSeconds(6),
          Duration.ofSeconds(Long.MAX_VALUE) }) {
        try { service.awaitDrained(invalid);throw new AssertionError("unbounded wait accepted"); }
        catch (IllegalArgumentException expected) { /* Bound checked before conversion/wait. */ }
      }
      check(service.listener(Role.GSS_TCP).role() == Role.GSS_TCP, "immutable listener role");
      try {
        service.admit(foreign.listener(Role.GSS_TCP), peer.source());
        throw new AssertionError("foreign handle accepted");
      } catch (IllegalArgumentException expected) {
        check(peer.source().isOpen(), "invalid foreign handle never takes resource ownership");
      }
    } finally { peer.source().close();peer.sink().close();service.requestStop();foreign.requestStop(); }
    System.out.println("PASS immutable lower limits hard maxima and owning listener identity are validated");
  }
  private static void exactHardMaximaRefusePlusOneAndRetireWithoutDoubleRelease() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(16, 8),
        new ThreadGroup("maximum-checks"), "maximum-worker");
    Pipe[] peers = new Pipe[18];
    PendingTransfer[] pending = new PendingTransfer[18];
    try {
      for (int i = 0; i < 16; ++i) {
        peers[i] = Pipe.open();
        Role role = i < 8 ? Role.GSS_TCP : i % 2 == 0 ? Role.STOCK_TCP : Role.STOCK_DOMAIN;
        pending[i] = service.admit(service.listener(role), peers[i].source());
      }
      refuses(service, Role.STOCK_DOMAIN, Rejection.COMBINED_LIMIT);
      check(pending[8].abortBeforeStart() && pending[8].abortBeforeStart(), "one released combined slot");
      refuses(service, Role.GSS_TCP, Rejection.GSS_LIMIT);
      peers[16] = Pipe.open();
      pending[16] = service.admit(service.listener(Role.STOCK_DOMAIN), peers[16].source());
      check(pending[0].abortBeforeStart(), "one released GSS subset slot");
      peers[17] = Pipe.open();
      pending[17] = service.admit(service.listener(Role.GSS_TCP), peers[17].source());
      refuses(service, Role.STOCK_TCP, Rejection.COMBINED_LIMIT);
    } finally {
      service.requestStop();
      check(service.awaitDrained(Duration.ZERO) == Drain.DRAINED, "all exact maximum prepared owners retire");
      for (Pipe peer : peers) { if (peer != null) { peer.source().close();peer.sink().close(); } }
    }
    System.out.println("PASS exact sixteen combined eight GSS limits refuse plus-one and reuse only retired capacity");
  }
  private static void interruptedWaiterDoesNotRefundItsStillLiveWorker() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("interruption-checks"), "interruption-worker");
    Pipe peer = Pipe.open();
    CountDownLatch running = new CountDownLatch(1), release = new CountDownLatch(1),
        waiting = new CountDownLatch(1);
    AtomicBoolean interrupted = new AtomicBoolean(false), unexpected = new AtomicBoolean(false);
    PendingTransfer pending = service.admit(service.listener(Role.STOCK_TCP), peer.source());
    Thread waiter = new Thread(() -> {
      waiting.countDown();
      try { pending.awaitRetired(Duration.ofSeconds(3));unexpected.set(true); }
      catch (InterruptedException actual) { interrupted.set(true);Thread.currentThread().interrupt(); }
    }, "actual-retirement-waiter");
    try {
      check(pending.start(() -> { running.countDown();waitForRelease(release); }) == StartResult.STARTED,
          "actual interrupted-wait test worker starts");
      await(running);waiter.start();await(waiting);waiter.interrupt();waiter.join(3000);
      check(!waiter.isAlive() && interrupted.get() && !unexpected.get(), "actual waiting caller interrupted");
      refuses(service, Role.GSS_TCP, Rejection.COMBINED_LIMIT);
      release.countDown();
      check(pending.awaitRetired(Duration.ofSeconds(3)) == Retirement.RETIRED,
          "another real join retires after the actual worker exits");
    } finally {
      release.countDown();waiter.interrupt();waiter.join(3000);service.requestStop();
      service.awaitDrained(Duration.ofSeconds(3));peer.source().close();peer.sink().close();
    }
    System.out.println("PASS interrupted caller wait never refunds a still-live actual worker");
  }
  private static void actualWorkerFailureIsSeparateFromJoinedResourceRetirement() throws Exception {
    PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
        new ThreadGroup("business-failure-checks"), "business-worker");
    Pipe peer = Pipe.open();
    try {
      PendingTransfer pending = service.admit(service.listener(Role.STOCK_TCP), peer.source());
      check(pending.start(() -> { throw new IllegalStateException("fictional business refusal"); })
          == StartResult.STARTED, "actual failed business worker starts");
      check(pending.awaitRetired(Duration.ofSeconds(3)) == Retirement.RETIRED && pending.workerFailed(),
          "business failure preserved after real join");
      check(!peer.source().isOpen(), "failed worker closes actual owned resource");
      service.requestStop();
      check(service.awaitDrained(Duration.ZERO) == Drain.DRAINED,
          "clean resource retirement never converts business failure into success");
    } finally { service.requestStop();service.awaitDrained(Duration.ofSeconds(3));peer.source().close();peer.sink().close(); }
    System.out.println("PASS actual business worker failure remains distinct from joined resource retirement");
  }
  private static void racingStartAndPeerCloseAlwaysRetiresKnownOwnership() throws Exception {
    for (int iteration = 0; iteration < 64; ++iteration) {
      PrisenaTransferService service = new PrisenaTransferService(new Limits(1, 1),
          new ThreadGroup("start-close-checks"), "start-close-worker");
      Pipe peer = Pipe.open();
      PendingTransfer pending = service.admit(service.listener(Role.STOCK_TCP), peer.source());
      CountDownLatch ready = new CountDownLatch(2), go = new CountDownLatch(1);
      Throwable[] failure = new Throwable[2];
      Thread starter = new Thread(() -> {
        ready.countDown();
        try {
          await(go);
          StartResult result = pending.start(() -> { });
          check(result == StartResult.STARTED || result == StartResult.REFUSED, "ordinary start-close result");
        } catch (Throwable error) { failure[0] = error; }
      }, "actual-start-racer");
      Thread closer = new Thread(() -> {
        ready.countDown();
        try { await(go);pending.requestPeerClose(); }
        catch (Throwable error) { failure[1] = error; }
      }, "actual-peer-close-racer");
      try {
        starter.start();closer.start();await(ready);go.countDown();
        starter.join(3000);closer.join(3000);
        check(!starter.isAlive() && !closer.isAlive() && failure[0] == null && failure[1] == null,
            "both ordinary lifecycle callers finish");
        check(pending.awaitRetired(Duration.ofMillis(100)) == Retirement.RETIRED,
            "start-close race must retire both started and definitively unstarted owners");
        check(!peer.source().isOpen(), "racing close settles actual peer");
      } finally {
        go.countDown();starter.join(3000);closer.join(3000);service.requestStop();
        service.awaitDrained(Duration.ofMillis(100));peer.source().close();peer.sink().close();
      }
    }
    System.out.println("PASS sixty-four real start-close races retire known started or unstarted ownership");
  }
  public static void main(String[] args) throws Exception {
    liveWorkerCloseDoesNotRefund();
    unstartedCloseAndStopNeverAllowLaterStart();
    sharedRolesAndSubsetUseOneAdmissionOwner();
    admissionRaceKeepsWinnerUntilBothAcceptorsFinish();
    stoppedLiveWorkerRemainsIncompleteUntilActualJoin();
    listenerStopDoesNotEraseAnotherListenersWorker();
    immutableLimitsAndListenerIdentityAreValidated();
    exactHardMaximaRefusePlusOneAndRetireWithoutDoubleRelease();
    interruptedWaiterDoesNotRefundItsStillLiveWorker();
    actualWorkerFailureIsSeparateFromJoinedResourceRetirement();
    racingStartAndPeerCloseAlwaysRetiresKnownOwnership();
    System.out.println("ORIGIN\t" + PrisenaTransferService.class.getName() + "\t"
        + PrisenaTransferService.class.getProtectionDomain().getCodeSource().getLocation());
    System.out.println("JDK\t" + Pipe.class.getModule().getName() + "\t" + Pipe.class.getClassLoader());
  }
}
