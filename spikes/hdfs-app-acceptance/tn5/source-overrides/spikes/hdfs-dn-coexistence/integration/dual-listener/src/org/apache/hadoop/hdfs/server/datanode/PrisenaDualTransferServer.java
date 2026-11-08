package org.apache.hadoop.hdfs.server.datanode;

import com.sun.security.jgss.InquireType;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.security.PrivilegedExceptionAction;
import java.security.Provider;
import java.security.Security;
import java.time.Duration;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import javax.security.auth.Subject;
import javax.security.auth.kerberos.KerberosPrincipal;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.hdfs.DFSConfigKeys;
import org.apache.hadoop.hdfs.client.HdfsClientConfigKeys;
import org.apache.hadoop.hdfs.net.Peer;
import org.apache.hadoop.hdfs.net.TcpPeerServer;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssDataTransferReceiver;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssLimits;
import org.apache.hadoop.hdfs.server.datanode.prisena.PrisenaTransferService;
import org.apache.hadoop.security.UserGroupInformation;
import org.apache.hadoop.security.authentication.util.SubjectUtil;
import org.ietf.jgss.GSSContext;
import org.ietf.jgss.GSSCredential;
import org.ietf.jgss.GSSManager;
import org.ietf.jgss.GSSName;
import org.ietf.jgss.Oid;

/**
 * Excluded development two-TCP owner. Domain traffic is refused, not qualified.
 * No source/runtime/bundle trust, complete authentication or native funding grant.
 */
final class PrisenaDualTransferServer {
  static final String ENABLED = "dfs.datanode.prisena.gss.development.enabled";
  static final String BIND_IP = "dfs.datanode.prisena.gss.bind.ipv4";
  static final String PORT = "dfs.datanode.prisena.gss.port";
  static final String PRINCIPAL = "dfs.datanode.prisena.gss.principal";
  static final String HANDSHAKE_READ_TIMEOUT =
      "dfs.datanode.prisena.gss.handshake.read.timeout.ms";
  private static final String KRB5 = "1.2.840.113554.1.2.2";
  private static final String KRB5_PRINCIPAL = "1.2.840.113554.1.2.2.1";
  private static final Duration WAIT = Duration.ofSeconds(5);
  private static PrisenaDualTransferServer processOwner;
  private final PrisenaAcceptanceTokenRefusal acceptanceRefusal;

  PrisenaAcceptanceTokenRefusal acceptanceRefusal() { return acceptanceRefusal; }
  private final Object lock = new Object();
  private final DataNode datanode;
  private final Configuration conf;
  private final Policy policy;
  private final UserGroupInformation capturedUgi;
  private final Provider provider;
  private final ThreadGroup threadGroup;
  private final PrisenaTransferService service;
  private final CountDownLatch startGate = new CountDownLatch(1);
  private final Thread[] acceptors = new Thread[2];
  private final boolean[] startAttempted = new boolean[2];
  private final boolean[] startReturned = new boolean[2];
  private final TcpPeerServer[] listeners = new TcpPeerServer[2];
  private final boolean[] closeAttempted = new boolean[2];
  private final boolean[] closeReturned = new boolean[2];
  private final Peer[] uncertainUnadmitted = new Peer[2];
  private final GssWorker[] uncertainGssOwners = new GssWorker[8];
  private DataXceiverServer canonical;
  private boolean bound;
  private boolean running;
  private boolean stopped;
  private boolean failed;
  private boolean uncertain;

  static boolean enabled(Configuration conf) throws IOException {
    String raw = conf.getRaw(ENABLED);
    if (raw == null || raw.equals("false")) return false;
    if (!raw.equals("true")) throw new IOException("explicit GSS development enable must be true or false");
    return true;
  }

  /** Requires explicit settings before the existing SecurityUtil.login call. */
  static void validateBeforeLogin(Configuration conf) throws IOException {
    if (enabled(conf)) Policy.read(conf);
  }

  /**
   * Called exactly once immediately after successful existing SecurityUtil.login.
   * Source prerequisite: startup is serialized against global UGI reset/replacement.
   * That login sets the global login UGI before this getter's non-null branch.
   */
  static UserGroupInformation captureAfterLogin(Configuration conf) throws IOException {
    Policy policy = Policy.read(conf);
    UserGroupInformation captured = UserGroupInformation.getLoginUser();
    if (!UserGroupInformation.isSecurityEnabled() || !captured.isFromKeytab()
        || captured.getRealUser() != null
        || captured.getAuthenticationMethod() != UserGroupInformation.AuthenticationMethod.KERBEROS
        || !policy.principal.equals(captured.getUserName())) {
      throw new IOException("explicit successful DataNode keytab login identity required");
    }
    return captured;
  }

  PrisenaDualTransferServer(DataNode datanode, Configuration conf,
      UserGroupInformation capturedUgi, ThreadGroup threadGroup) throws IOException {
    this.datanode = datanode;
    this.conf = conf;
    this.policy = Policy.read(conf);
    // Absent property is the normal path. Startup freezes a single refusal-only slot.
    this.acceptanceRefusal = PrisenaAcceptanceTokenRefusal.fromRaw(
        conf.getRaw(PrisenaAcceptanceTokenRefusal.PROPERTY), policy.principal,
        policy.address.getPort(), System.nanoTime());
    if (capturedUgi == null || !policy.principal.equals(capturedUgi.getUserName())
        || !capturedUgi.isFromKeytab()
        || capturedUgi.getAuthenticationMethod() != UserGroupInformation.AuthenticationMethod.KERBEROS
        || capturedUgi.getRealUser() != null) {
      throw new IOException("captured DataNode login UGI required");
    }
    this.capturedUgi = capturedUgi;
    this.threadGroup = threadGroup;
    if (datanode.getDnConf().socketWriteTimeout <= 0
        || datanode.getDnConf().socketWriteTimeout > 10000) {
      throw new IOException("development transfer write timeout must be1..10000ms");
    }
    if (datanode.getDnConf().socketTimeout < 1
        || datanode.getDnConf().socketTimeout > PrisenaLeasedPeer.MAX_GSS_READ_TIMEOUT_MILLIS
        || datanode.getDnConf().socketKeepaliveTimeout < 1
        || datanode.getDnConf().socketKeepaliveTimeout > PrisenaLeasedPeer.MAX_GSS_READ_TIMEOUT_MILLIS) {
      throw new IOException("development operation/keepalive read timeouts must be1..10000ms");
    }
    this.provider = requiredProvider();
    service = new PrisenaTransferService(new PrisenaTransferService.Limits(16, 8),
        threadGroup, "prisena-transfer");
    synchronized (PrisenaDualTransferServer.class) {
      if (processOwner != null) throw new IOException("one development DataNode group per JVM; old owner remains");
      processOwner = this; // Retains even a failed startup's uncertain native/socket owners.
    }
  }

  /**
   * DataNode stores this owner before calling bind, retaining every partial socket.
   * Nothing accepts until both private acceptor starts have returned.
   */
  void bind(InetSocketAddress stockAddress, int backlog, int receiveBuffer) throws IOException {
    synchronized (lock) {
      if (bound || stopped || failed) throw new IOException("dual transfer bind state refused");
    }
    if (stockAddress.isUnresolved() || stockAddress.getPort() < 1024
        || stockAddress.getPort() == policy.address.getPort() || backlog < 1 || backlog > 128) {
      throw new IOException("explicit distinct unprivileged TCP endpoints/bounded backlog required");
    }
    try {
      synchronized (lock) {
        if (bound || stopped || failed) throw new IOException("dual transfer bind state refused");
        listeners[0] = TcpPeerServer.createUnboundForPrisena(datanode.getDnConf().socketWriteTimeout);
        listeners[1] = TcpPeerServer.createUnboundForPrisena(datanode.getDnConf().socketWriteTimeout);
        listeners[0].bindForPrisena(stockAddress, backlog);
        listeners[1].bindForPrisena(policy.address, backlog);
        for (TcpPeerServer listener : listeners) {
          listener.setAcceptTimeoutForPrisena(1000);
          if (receiveBuffer > 0) listener.setReceiveBufferSize(receiveBuffer);
        }
        // The only DataXceiverServer: every outgoing/reconfiguration/throttler reference stays here.
        canonical = new DataXceiverServer(listeners[0], conf, datanode, this);
        acceptors[0] = new Thread(threadGroup,
            new Acceptor(0, PrisenaTransferService.Role.STOCK_TCP), "prisena-stock-acceptor");
        acceptors[1] = new Thread(threadGroup,
            new Acceptor(1, PrisenaTransferService.Role.GSS_TCP), "prisena-gss-acceptor");
        for (Thread acceptor : acceptors) acceptor.setDaemon(true);
        bound = true;
      }
    } catch (Throwable failure) {
      markFailed();
      throw new IOException("dual transfer bind/initialization failed; inspect retained cleanup state");
    }
  }

  DataXceiverServer canonicalServer() throws IOException {
    synchronized (lock) {
      if (!bound || stopped || canonical == null) throw new IOException("canonical transfer server unavailable");
      return canonical;
    }
  }
  InetSocketAddress stockAddress() throws IOException {
    synchronized (lock) {
      if (!bound || stopped) throw new IOException("stock transfer address unavailable");
      return listeners[0].getStreamingAddr();
    }
  }

  void startBeforeNameNodeRegistration() throws IOException {
    synchronized (lock) {
      if (!bound || stopped || failed || running) throw new IOException("dual transfer start state refused");
    }
    try {
      synchronized (lock) {
        if (!bound || stopped || failed || running) throw new IOException("dual transfer start state refused");
        for (int index = 0; index < 2; index++) {
          startAttempted[index] = true;
          acceptors[index].start();
          startReturned[index] = true;
        }
        running = true;
      }
      startGate.countDown();
    } catch (Throwable failure) {
      synchronized (lock) {
        for (int index = 0; index < 2; index++) {
          if (startAttempted[index] && !startReturned[index]) uncertain = true;
        }
      }
      markFailed();
      throw new IOException("dual transfer start failed; no listener-only fallback");
    }
  }

  void requireRunning() throws IOException {
    synchronized (lock) {
      if (!running || stopped || failed || uncertain) throw new IOException("dual transfer group is not ready");
    }
  }

  void markUncertain() {
    synchronized (lock) { uncertain = true; }
    markFailed();
  }

  void markFailed() {
    synchronized (lock) { failed = true; }
    datanode.shouldRun = false;
    requestStop();
  }

  /** Stop intent never refunds a live controller worker or clears canonical metrics/maps. */
  void requestStop() {
    synchronized (lock) { stopped = true; running = false; }
    service.stopAdmission();
    if (canonical != null) canonical.prisenaStopRegistration();
    startGate.countDown();
    for (int index = 0; index < 2; index++) {
      TcpPeerServer listener;
      synchronized (lock) {
        listener = listeners[index];
        if (listener == null || closeAttempted[index]) continue;
        closeAttempted[index] = true;
      }
      try {
        listener.close();
        synchronized (lock) { closeReturned[index] = true; }
      } catch (Throwable failure) {
        synchronized (lock) { uncertain = true; }
      }
    }
    service.requestStop();
    for (Thread acceptor : acceptors) {
      if (acceptor != null) {
        try { acceptor.interrupt(); }
        catch (Throwable failure) { synchronized (lock) { uncertain = true; } }
      }
    }
  }

  /** Actual private acceptor joins and controller-worker joins; uncertainty is persistent. */
  void stopAndJoin() throws IOException {
    long deadline = System.nanoTime() + WAIT.toNanos();
    requestStop();
    try {
      for (int index = 0; index < 2; index++) {
        Thread acceptor = acceptors[index];
        boolean attempted;
        synchronized (lock) { attempted = startAttempted[index]; }
        if (!attempted) continue; // This exclusively owned Thread was never started.
        if (acceptor == Thread.currentThread()) throw new IOException("acceptor self join refused");
        long remaining = Math.max(0, deadline - System.nanoTime());
        if (acceptor.getState() == Thread.State.TERMINATED) acceptor.join();
        else if (remaining > 0) acceptor.join(remaining / 1000000L, (int)(remaining % 1000000L));
        if (acceptor.getState() != Thread.State.TERMINATED || acceptor.isAlive()) {
          throw new IOException("dual transfer acceptor retirement incomplete");
        }
      }
      PrisenaTransferService.Drain drained =
          service.awaitDrained(Duration.ofNanos(Math.max(0, deadline - System.nanoTime())));
      // Conversion may fail after listener.close returned. Observe its persistent
      // result only after the actual acceptor joins, never by retrying Socket close.
      boolean conversionUncertain = false;
      for (TcpPeerServer listener : listeners) {
        if (listener != null && listener.hasUnresolvedConversionCloseForPrisena()) {
          conversionUncertain = true;
        }
      }
      int registeredPeers = canonical == null ? 0 : canonical.getNumPeers();
      synchronized (lock) {
        if (conversionUncertain) uncertain = true;
        for (int index = 0; index < 2; index++) {
          if (listeners[index] != null && !closeReturned[index]) uncertain = true;
          if (uncertainUnadmitted[index] != null) uncertain = true;
        }
        if (uncertain || drained != PrisenaTransferService.Drain.DRAINED || registeredPeers != 0) {
          throw new IOException("dual transfer cleanup remains incomplete or uncertain");
        }
      }
      synchronized (PrisenaDualTransferServer.class) {
        if (processOwner == this) processOwner = null;
      }
    } catch (InterruptedException interrupted) {
      Thread.currentThread().interrupt();
      throw new IOException("dual transfer join interrupted; owners remain retained");
    }
  }

  private final class Acceptor implements Runnable {
    private final int index;
    private final PrisenaTransferService.ListenerHandle role;
    Acceptor(int index, PrisenaTransferService.Role role) {
      this.index = index;
      this.role = service.listener(role);
    }
    @Override public void run() {
      try {
        startGate.await();
        while (true) {
          synchronized (lock) { if (stopped) return; }
          Peer raw = null;
          PrisenaTransferService.PendingTransfer pending = null;
          try {
            raw = listeners[index].accept();
            // Admission transfers the actual raw Peer before any worker/Runnable construction.
            pending = service.admit(role, raw);
            PrisenaLeasedPeer peer = new PrisenaLeasedPeer(raw, pending, role.role() == PrisenaTransferService.Role.GSS_TCP);
            raw = null;
            Runnable actual = role.role() == PrisenaTransferService.Role.GSS_TCP
                ? new GssWorker(peer) : new StockWorker(peer);
            PrisenaTransferService.StartResult started = pending.start(actual);
            if (started == PrisenaTransferService.StartResult.UNCERTAIN) markFailed();
            else if (started == PrisenaTransferService.StartResult.REFUSED) pending.abortBeforeStart();
          } catch (java.net.SocketTimeoutException timeout) {
            // Finite accept wakeup only; no provider/protocol retry is attempted.
          } catch (PrisenaTransferService.AdmissionException refusal) {
            if (refusal.peerClose() != PrisenaTransferService.CloseResult.CLOSED) {
              synchronized (lock) { uncertainUnadmitted[index] = raw; uncertain = true; }
              markFailed();
              return;
            }
            raw = null; // The controller already closed this unadmitted raw peer exactly once.
          } catch (Throwable failure) {
            if (pending != null) {
              pending.abortBeforeStart();
              pending.requestStop();
            } else if (raw != null) {
              try { raw.close(); }
              catch (Throwable closeFailure) {
                synchronized (lock) { uncertainUnadmitted[index] = raw; uncertain = true; }
              }
            }
            synchronized (lock) { if (stopped) return; }
            markFailed();
            return;
          }
        }
      } catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
        synchronized (lock) { if (stopped) return; }
        markFailed();
      }
    }
  }

  private final class StockWorker implements Runnable {
    private final PrisenaLeasedPeer peer;
    StockWorker(PrisenaLeasedPeer peer) { this.peer = peer; }
    @Override public void run() {
      try {
        capturedUgi.doAs((PrivilegedExceptionAction<Void>) () -> {
          DataXceiver.create(peer, datanode, canonical).run();
          return null;
        });
      } catch (IOException failure) {
        throw new IllegalStateException("stock transfer worker failed");
      } catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
        throw new IllegalStateException("stock transfer worker interrupted");
      }
    }
  }

  private final class GssWorker implements Runnable {
    private final PrisenaLeasedPeer peer;
    private GSSManager manager;
    private GSSCredential credential;
    private GSSContext context;
    private boolean contextCreationAttempted;
    private boolean contextCreationReturned;
    private PrisenaGssDataTransferReceiver receiver;
    GssWorker(PrisenaLeasedPeer peer) { this.peer = peer; }

    @Override public void run() {
      try {
        capturedUgi.doAs((PrivilegedExceptionAction<Void>) () -> {
          try {
            // Actual NIO peer timeout precedes credential/context/receiver creation.
            peer.setReadTimeout(policy.handshakeReadTimeoutMillis);
            createAcceptor();
            contextCreationAttempted = true;
            context = manager.createContext(credential);
            contextCreationReturned = true;
            receiver = new PrisenaGssDataTransferReceiver(context, policy.principal,
                PrisenaGssLimits.firstCohort(), peer.getInputStream(), peer.getOutputStream());
            context = null; // Only the returned receiver now owns the actual context.
            DataXceiver.createGss(peer, datanode, canonical, receiver).run();
            return null;
          } catch (Exception | Error failure) {
            if (receiver == null) retainUncertain(this);
            throw failure;
          } finally {
            closeGssOwners();
          }
        });
      } catch (IOException failure) {
        throw new IllegalStateException("GSS transfer worker failed");
      } catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
        throw new IllegalStateException("GSS transfer worker interrupted");
      }
    }

    private void createAcceptor() throws Exception {
      if (!"true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))) {
        throw new IOException("explicit Subject-only GSS policy required");
      }
      Subject subject = SubjectUtil.current();
      if (subject == null || !subject.getPrincipals(KerberosPrincipal.class)
          .contains(new KerberosPrincipal(policy.principal))) {
        throw new IOException("captured DataNode Kerberos Subject required");
      }
      Oid mechanism = new Oid(KRB5);
      manager = GSSManager.getInstance();
      manager.addProviderAtFront(provider, mechanism); // Local manager only, never global provider order.
      GSSName name = manager.createName(policy.principal, new Oid(KRB5_PRINCIPAL), mechanism);
      Set<Object> privateCredentials = subject.getPrivateCredentials();
      synchronized (privateCredentials) {
        for (Object existing : privateCredentials) {
          if (existing instanceof GSSCredential) throw new IOException("shared Subject GSS credential refused");
        }
        credential = manager.createCredential(name, GSSCredential.DEFAULT_LIFETIME,
            mechanism, GSSCredential.ACCEPT_ONLY);
      }
      Oid[] actual = credential.getMechs();
      if (actual.length != 1 || !mechanism.equals(actual[0])
          || credential.getUsage(mechanism) != GSSCredential.ACCEPT_ONLY
          || !policy.principal.equals(credential.getName(mechanism).toString())
          || credential.getRemainingAcceptLifetime(mechanism) <= 0) {
        throw new IOException("explicit Kerberos acceptor credential refused");
      }
    }

    private void closeGssOwners() {
      if (contextCreationAttempted && !contextCreationReturned) {
        retainUncertain(this); // A constructor that did not return supplies no disposal proof.
        return; // Retain the explicit credential rather than disposing a possibly borrowed alias.
      }
      boolean contextSettled = false;
      try {
        if (receiver != null) {
          receiver.close();
          receiver = null;
          context = null;
        } else if (context != null) {
          context.dispose();
          context = null;
        }
        contextSettled = true;
      } catch (Throwable failure) {
        retainUncertain(this);
      }
      if (contextSettled && credential != null) {
        try { credential.dispose(); credential = null; manager = null; }
        catch (Throwable failure) { retainUncertain(this); }
      }
    }
  }

  private void retainUncertain(GssWorker worker) {
    synchronized (lock) {
      uncertain = true;
      boolean retained = false;
      for (GssWorker existing : uncertainGssOwners) if (existing == worker) retained = true;
      if (!retained) {
        for (int index = 0; index < uncertainGssOwners.length; index++) {
          if (uncertainGssOwners[index] == null) { uncertainGssOwners[index] = worker; retained = true; break; }
        }
      }
      if (!retained) throw new IllegalStateException("finite GSS owner retention invariant");
    }
    markFailed();
  }

  private static Provider requiredProvider() throws IOException {
    if (!"true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))
        || !"false".equals(System.getProperty("sun.security.jgss.native"))
        || InquireType.PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1 == null) {
      throw new IOException("explicit controlled Java GSS policy required");
    }
    Provider value = Security.getProvider("SunJGSS");
    if (value == null || !"sun.security.jgss.SunProvider".equals(value.getClass().getName())
        || !"java.security.jgss".equals(value.getClass().getModule().getName())
        || !"sun.security.jgss.krb5.Krb5MechFactory".equals(value.getProperty("GssApiMechanism."+KRB5))) {
      throw new IOException("explicit controlled Java Kerberos provider required");
    }
    return value; // These finite observations are not complete bundle provenance or trust.
  }

  private record Policy(String principal, InetSocketAddress address, int handshakeReadTimeoutMillis) {
    static Policy read(Configuration conf) throws IOException {
      if (!enabled(conf) || !UserGroupInformation.isSecurityEnabled()
          || !"true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))) {
        throw new IOException("enabled explicit Kerberos/Subject-only development configuration required");
      }
      String domain = conf.getTrimmed(DFSConfigKeys.DFS_DOMAIN_SOCKET_PATH_KEY, "");
      if (!domain.isEmpty()
          || conf.getBoolean(HdfsClientConfigKeys.Read.ShortCircuit.KEY, HdfsClientConfigKeys.Read.ShortCircuit.DEFAULT)
          || conf.getBoolean(HdfsClientConfigKeys.DFS_CLIENT_DOMAIN_SOCKET_DATA_TRAFFIC,
              HdfsClientConfigKeys.DFS_CLIENT_DOMAIN_SOCKET_DATA_TRAFFIC_DEFAULT)) {
        throw new IOException("GSS development cohort requires domain and short-circuit disabled before bind");
      }
      String principal = required(conf, PRINCIPAL);
      principal(principal);
      if (!principal.equals(required(conf, DFSConfigKeys.DFS_DATANODE_KERBEROS_PRINCIPAL_KEY))
          || required(conf, DFSConfigKeys.DFS_DATANODE_KEYTAB_FILE_KEY).isEmpty()
          || !"16".equals(required(conf, DFSConfigKeys.DFS_DATANODE_MAX_RECEIVER_THREADS_KEY))) {
        throw new IOException("same explicit DataNode SPN/keytab and combined16/GSS8 cohort required");
      }
      String[] parts = required(conf, BIND_IP).split("\\.", -1);
      if (parts.length != 4) throw new IOException("explicit numeric IPv4 bind address required");
      byte[] bytes = new byte[4];
      try {
        for (int index = 0; index < 4; index++) {
          if (!parts[index].matches("0|[1-9][0-9]{0,2}")) throw new NumberFormatException();
          int value = Integer.parseInt(parts[index]);
          if (value > 255) throw new NumberFormatException();
          bytes[index] = (byte)value;
        }
        int port = Integer.parseInt(required(conf, PORT));
        int readTimeout = Integer.parseInt(required(conf, HANDSHAKE_READ_TIMEOUT));
        if (port < 1024 || port > 65535 || readTimeout < 1 || readTimeout > PrisenaLeasedPeer.MAX_GSS_READ_TIMEOUT_MILLIS) {
          throw new NumberFormatException();
        }
        return new Policy(principal, new InetSocketAddress(InetAddress.getByAddress(bytes), port), readTimeout);
      } catch (NumberFormatException failure) {
        throw new IOException("explicit unprivileged IPv4 GSS endpoint/read-timeout refused");
      }
    }
    private static String required(Configuration conf, String key) throws IOException {
      String value = conf.getRaw(key);
      if (value == null || value.isEmpty() || !value.equals(value.trim()) || value.length() > 4096 || value.contains("${")) {
        throw new IOException("explicit bounded GSS/DataNode setting required");
      }
      for (int index = 0; index < value.length(); index++) {
        char character = value.charAt(index);
        if (Character.isISOControl(character)) {
          throw new IOException("controlled GSS/DataNode setting character refused");
        }
      }
      return value;
    }
    private static void principal(String value) throws IOException {
      int slash = value.indexOf('/');
      int realm = value.lastIndexOf('@');
      if (slash <= 0 || realm <= slash + 1 || realm == value.length()-1 || value.contains("_HOST")
          || value.getBytes(StandardCharsets.UTF_8).length > 4096) {
        throw new IOException("complete explicit DataNode service/host@REALM required");
      }
      for (int index = 0; index < value.length(); index++) {
        char character = value.charAt(index);
        if (character < 32 || character == 127) throw new IOException("DataNode SPN character refused");
      }
    }
  }
}
