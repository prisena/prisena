package org.apache.hadoop.hdfs.server.datanode.prisena;

import java.io.Closeable;
import java.io.IOException;
import java.time.Duration;
import java.util.Objects;

/** Finite local admission/lifecycle only; no listener, protocol or memory payment. */
public final class PrisenaTransferService {
  public static final int MAX_COMBINED = 16;
  public static final int MAX_GSS = 8;
  private static final long MAX_WAIT_NANOS = Duration.ofSeconds(5).toNanos();

  public enum Role { STOCK_TCP, GSS_TCP, STOCK_DOMAIN }
  public enum Rejection { COMBINED_LIMIT, GSS_LIMIT, STOPPED, UNCERTAIN }
  public enum CloseResult { CLOSED, IN_PROGRESS, UNCERTAIN }
  public enum StartResult { STARTED, REFUSED, UNCERTAIN }
  public enum Retirement { RETIRED, INCOMPLETE, UNCERTAIN }
  public enum Drain { DRAINED, INCOMPLETE, UNCERTAIN, ADMISSION_OPEN }
  public record Limits(int combined, int gss) {
    public Limits {
      if (combined < 1 || combined > MAX_COMBINED || gss < 1
          || gss > MAX_GSS || gss > combined) {
        throw new IllegalArgumentException("invalid finite transfer limits");
      }
    }
  }
  public static final class AdmissionException extends IOException {
    private static final long serialVersionUID = 1L;
    private final Rejection reason;
    private final CloseResult peerClose;
    private AdmissionException(Rejection reason, CloseResult peerClose) {
      super("transfer admission refused: " + reason);
      this.reason = reason;
      this.peerClose = peerClose;
    }
    public Rejection reason() { return reason; }
    public CloseResult peerClose() { return peerClose; }
  }
  public static final class ListenerHandle {
    private final PrisenaTransferService owner;
    private final Role role;
    private boolean stopped;
    private ListenerHandle(PrisenaTransferService owner, Role role) {
      this.owner = owner;
      this.role = role;
    }
    public Role role() { return role; }
  }
  private enum Phase { ADMITTED, STARTING, RUNNING, ABORTING, UNCERTAIN, RETIRED }
  private enum PeerState { OPEN, CLOSING, CLOSED, UNCERTAIN }

  public static final class PendingTransfer {
    private final PrisenaTransferService owner;
    private final ListenerHandle listener;
    private Closeable peer;
    private Phase phase = Phase.ADMITTED;
    private PeerState peerState = PeerState.OPEN;
    private Thread worker;
    private boolean joined;
    private boolean joining;
    private boolean stopRequested;
    private boolean workerFailed;
    private PendingTransfer(PrisenaTransferService owner, ListenerHandle listener, Closeable peer) {
      this.owner = owner;
      this.listener = listener;
      this.peer = peer;
    }
    public StartResult start(Runnable actualWorker) { return owner.start(this, actualWorker); }
    public boolean abortBeforeStart() { return owner.abort(this); }
    public CloseResult requestPeerClose() { return owner.closePeer(this); }
    public void requestStop() { owner.stopOne(this); }
    public Retirement awaitRetired(Duration timeout) throws InterruptedException {
      return owner.awaitOne(this, waitNanos(timeout));
    }
    /** Business completion metadata only; retirement is a separate obligation. */
    public boolean workerFailed() {
      synchronized (owner.lock) { return workerFailed; }
    }
  }

  private final Object lock = new Object();
  private final Limits limits;
  private final ThreadGroup threadGroup;
  private final String threadPrefix;
  private final ListenerHandle[] listeners = new ListenerHandle[Role.values().length];
  private final PendingTransfer[] slots = new PendingTransfer[MAX_COMBINED];
  private int combined;
  private int gss;
  private long nextWorker;
  private boolean stopped;
  private boolean uncertain;

  public PrisenaTransferService(Limits limits, ThreadGroup threadGroup, String threadPrefix) {
    this.limits = Objects.requireNonNull(limits, "limits");
    this.threadGroup = Objects.requireNonNull(threadGroup, "threadGroup");
    if (threadPrefix == null || !threadPrefix.matches("[A-Za-z0-9_-]{1,64}")) {
      throw new IllegalArgumentException("bounded static thread prefix required");
    }
    this.threadPrefix = threadPrefix;
    for (Role role : Role.values()) { listeners[role.ordinal()] = new ListenerHandle(this, role); }
  }
  public ListenerHandle listener(Role role) {
    return listeners[Objects.requireNonNull(role, "role").ordinal()];
  }
  private void requireListener(ListenerHandle listener) {
    if (listener == null || listener.owner != this) {
      throw new IllegalArgumentException("foreign listener handle");
    }
  }
  /** Success takes peer ownership. Refusal closes once; uncertain close stays caller-owned. */
  public PendingTransfer admit(ListenerHandle listener, Closeable peer) throws AdmissionException {
    requireListener(listener);
    Objects.requireNonNull(peer, "peer");
    reapCompleted();
    Rejection rejection;
    synchronized (lock) {
      rejection = uncertain ? Rejection.UNCERTAIN : (stopped || listener.stopped)
          ? Rejection.STOPPED : combined >= limits.combined() ? Rejection.COMBINED_LIMIT
          : listener.role == Role.GSS_TCP && gss >= limits.gss() ? Rejection.GSS_LIMIT : null;
      if (rejection == null) {
        for (int i = 0; i < slots.length; ++i) {
          if (slots[i] == null) {
            PendingTransfer pending = new PendingTransfer(this, listener, peer);
            slots[i] = pending;
            combined++;
            if (listener.role == Role.GSS_TCP) { gss++; }
            return pending;
          }
        }
        throw new IllegalStateException("finite admission invariant");
      }
    }
    CloseResult closed = closeUnadmitted(peer);
    throw new AdmissionException(rejection, closed);
  }
  private CloseResult closeUnadmitted(Closeable peer) {
    try { peer.close(); return CloseResult.CLOSED; }
    catch (Throwable failure) {
      synchronized (lock) { uncertain = true; lock.notifyAll(); }
      return CloseResult.UNCERTAIN;
    }
  }
  private StartResult start(PendingTransfer pending, Runnable actualWorker) {
    Objects.requireNonNull(actualWorker, "actualWorker");
    long sequence;
    synchronized (lock) {
      if (pending.phase != Phase.ADMITTED) { return StartResult.REFUSED; }
      if (stopped || pending.listener.stopped || uncertain || nextWorker == Long.MAX_VALUE) {
        pending.phase = Phase.ABORTING;
        sequence = -1;
      } else {
        pending.phase = Phase.STARTING;
        sequence = nextWorker++;
      }
    }
    if (sequence < 0) { closePeer(pending); return StartResult.REFUSED; }
    Thread worker;
    try {
      worker = new Thread(threadGroup, () -> runWorker(pending, actualWorker),
          threadPrefix + "-" + sequence);
      worker.setDaemon(true);
    } catch (Throwable failure) {
      markUncertain(pending);
      closePeer(pending);
      return StartResult.UNCERTAIN;
    }
    StartResult result;
    synchronized (lock) {
      if (stopped || pending.listener.stopped || pending.stopRequested || uncertain) {
        // This private Thread was never started and is never exposed or retried.
        pending.phase = Phase.ABORTING;
        result = StartResult.REFUSED;
      } else {
        pending.worker = worker;
        try {
          worker.start();
          pending.phase = Phase.RUNNING;
          result = StartResult.STARTED;
        } catch (Throwable failure) {
          // No inference from isAlive/NEW after an indeterminate start failure.
          pending.phase = Phase.UNCERTAIN;
          uncertain = true;
          result = StartResult.UNCERTAIN;
        }
      }
      lock.notifyAll();
    }
    if (result != StartResult.STARTED) { closePeer(pending); }
    return result;
  }
  private void runWorker(PendingTransfer pending, Runnable actualWorker) {
    try { actualWorker.run(); }
    catch (Throwable failure) {
      synchronized (lock) { pending.workerFailed = true; }
    } finally {
      // Closing and finally intent deliberately do not refund a running worker.
      closePeer(pending);
      synchronized (lock) { lock.notifyAll(); }
    }
  }
  private void markUncertain(PendingTransfer pending) {
    synchronized (lock) {
      pending.phase = Phase.UNCERTAIN;
      uncertain = true;
      lock.notifyAll();
    }
  }
  private CloseResult closePeer(PendingTransfer pending) {
    Closeable peer;
    synchronized (lock) {
      if (pending.peerState == PeerState.CLOSED) {
        // A concurrent starter may only now have definitively abandoned its
        // private unstarted Thread. Known prior close still enables retirement.
        retireIfReady(pending);
        lock.notifyAll();
        return CloseResult.CLOSED;
      }
      if (pending.peerState == PeerState.UNCERTAIN) { return CloseResult.UNCERTAIN; }
      if (pending.peerState == PeerState.CLOSING) { return CloseResult.IN_PROGRESS; }
      pending.stopRequested = true;
      if (pending.phase == Phase.ADMITTED) { pending.phase = Phase.ABORTING; }
      pending.peerState = PeerState.CLOSING;
      peer = pending.peer;
    }
    boolean closed = false;
    try { peer.close(); closed = true; }
    catch (Throwable failure) { /* Only bounded state is retained, never an exception payload. */ }
    synchronized (lock) {
      pending.peerState = closed ? PeerState.CLOSED : PeerState.UNCERTAIN;
      if (!closed) { uncertain = true; }
      retireIfReady(pending);
      lock.notifyAll();
      return closed ? CloseResult.CLOSED : CloseResult.UNCERTAIN;
    }
  }
  private boolean abort(PendingTransfer pending) {
    synchronized (lock) {
      if (pending.phase == Phase.RETIRED) { return true; }
      if (pending.phase != Phase.ADMITTED) { return false; }
      pending.phase = Phase.ABORTING;
    }
    closePeer(pending);
    synchronized (lock) { return pending.phase == Phase.RETIRED; }
  }
  private void retireIfReady(PendingTransfer pending) {
    if (pending.peerState != PeerState.CLOSED || pending.phase == Phase.RETIRED) { return; }
    if (pending.phase != Phase.ABORTING && !(pending.phase == Phase.RUNNING && pending.joined)) { return; }
    for (int i = 0; i < slots.length; ++i) {
      if (slots[i] == pending) {
        slots[i] = null;
        combined--;
        if (pending.listener.role == Role.GSS_TCP) { gss--; }
        pending.phase = Phase.RETIRED;
        pending.peer = null;
        pending.worker = null;
        return;
      }
    }
    throw new IllegalStateException("retirement ownership invariant");
  }
  private void reapCompleted() {
    for (PendingTransfer pending : snapshot(null)) {
      if (pending == null) { continue; }
      synchronized (lock) {
        if (pending.phase != Phase.RUNNING || pending.worker == null
            || pending.worker.getState() != Thread.State.TERMINATED) { continue; }
      }
      try { awaitOne(pending, 0); }
      catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
        return;
      }
    }
  }
  private Retirement awaitOne(PendingTransfer pending, long nanos) throws InterruptedException {
    long began = System.nanoTime();
    while (true) {
      Thread worker;
      long remaining = Math.max(0, nanos - (System.nanoTime() - began));
      synchronized (lock) {
        if (pending.phase == Phase.RETIRED) { return Retirement.RETIRED; }
        if (pending.phase == Phase.UNCERTAIN) { return Retirement.UNCERTAIN; }
        if (pending.phase == Phase.ADMITTED) { return Retirement.INCOMPLETE; }
        if (pending.joined) {
          // One successful join is sufficient. If another caller is still
          // closing the peer, wait for its settlement rather than busy-rejoin.
          retireIfReady(pending);
          if (pending.phase == Phase.RETIRED) { return Retirement.RETIRED; }
          if (pending.peerState == PeerState.UNCERTAIN) { return Retirement.UNCERTAIN; }
          if (remaining == 0) { return Retirement.INCOMPLETE; }
          TimeWait.waitOn(lock, remaining);
          continue;
        }
        worker = pending.worker;
        if (pending.phase == Phase.STARTING || pending.joining || worker == null) {
          if (pending.peerState == PeerState.UNCERTAIN) { return Retirement.UNCERTAIN; }
          if (remaining == 0) { return Retirement.INCOMPLETE; }
          TimeWait.waitOn(lock, remaining);
          continue;
        }
        if (worker == Thread.currentThread()) { throw new IllegalStateException("self join refused"); }
        if (remaining == 0 && worker.getState() != Thread.State.TERMINATED) {
          return pending.peerState == PeerState.UNCERTAIN ? Retirement.UNCERTAIN : Retirement.INCOMPLETE;
        }
        pending.joining = true;
      }
      boolean joinReturned = false;
      try {
        // A hidden, exclusively started Thread cannot be restarted after join.
        if (worker.getState() == Thread.State.TERMINATED) { worker.join(); }
        else if (remaining > 0) { worker.join(remaining / 1_000_000, (int)(remaining % 1_000_000)); }
        joinReturned = true;
      } finally {
        synchronized (lock) {
          pending.joining = false;
          if (joinReturned && worker.getState() == Thread.State.TERMINATED && !worker.isAlive()) {
            pending.joined = true;
            retireIfReady(pending);
          }
          lock.notifyAll();
        }
      }
      synchronized (lock) {
        if (pending.phase == Phase.RETIRED) { return Retirement.RETIRED; }
        if (pending.peerState == PeerState.UNCERTAIN) { return Retirement.UNCERTAIN; }
      }
      if (System.nanoTime() - began >= nanos) { return Retirement.INCOMPLETE; }
    }
  }
  private static final class TimeWait {
    private TimeWait() { }
    static void waitOn(Object monitor, long nanos) throws InterruptedException {
      monitor.wait(nanos / 1_000_000, (int)(nanos % 1_000_000));
    }
  }
  private static long waitNanos(Duration timeout) {
    Objects.requireNonNull(timeout, "timeout");
    if (timeout.isNegative() || timeout.compareTo(Duration.ofSeconds(5)) > 0) {
      throw new IllegalArgumentException("wait must be zero through five seconds");
    }
    return timeout.toNanos();
  }
  private void stopOne(PendingTransfer pending) {
    Thread worker;
    synchronized (lock) { pending.stopRequested = true; worker = pending.worker; }
    closePeer(pending);
    if (worker != null) {
      try { worker.interrupt(); } catch (Throwable failure) { markUncertain(pending); }
    }
  }
  public void stopAdmission() { synchronized (lock) { stopped = true; lock.notifyAll(); } }
  public void stopAdmission(ListenerHandle listener) {
    requireListener(listener);
    synchronized (lock) { listener.stopped = true; lock.notifyAll(); }
  }
  public void requestStop() {
    stopAdmission();
    for (PendingTransfer pending : snapshot(null)) { if (pending != null) { stopOne(pending); } }
  }
  public void requestStop(ListenerHandle listener) {
    stopAdmission(listener);
    for (PendingTransfer pending : snapshot(listener)) { if (pending != null) { stopOne(pending); } }
  }
  private PendingTransfer[] snapshot(ListenerHandle listener) {
    PendingTransfer[] result = new PendingTransfer[MAX_COMBINED];
    synchronized (lock) {
      for (int i = 0; i < slots.length; ++i) {
        PendingTransfer pending = slots[i];
        if (pending != null && (listener == null || pending.listener == listener)) { result[i] = pending; }
      }
    }
    return result;
  }
  public Drain awaitDrained(Duration timeout) throws InterruptedException { return awaitAll(null, timeout); }
  public Drain awaitDrained(ListenerHandle listener, Duration timeout) throws InterruptedException {
    requireListener(listener);
    return awaitAll(listener, timeout);
  }
  private Drain awaitAll(ListenerHandle listener, Duration timeout) throws InterruptedException {
    long nanos = waitNanos(timeout);
    long started = System.nanoTime();
    synchronized (lock) {
      if (!(stopped || listener != null && listener.stopped)) { return Drain.ADMISSION_OPEN; }
    }
    boolean incomplete = false;
    boolean unresolved = false;
    for (PendingTransfer pending : snapshot(listener)) {
      if (pending != null) {
        Retirement result = awaitOne(pending, Math.max(0, nanos - (System.nanoTime() - started)));
        unresolved |= result == Retirement.UNCERTAIN;
        incomplete |= result != Retirement.RETIRED;
      }
    }
    synchronized (lock) {
      if (uncertain || unresolved) { return Drain.UNCERTAIN; }
      if (incomplete) { return Drain.INCOMPLETE; }
      for (PendingTransfer pending : slots) {
        if (pending != null && (listener == null || pending.listener == listener)) { return Drain.INCOMPLETE; }
      }
      return Drain.DRAINED;
    }
  }
}
