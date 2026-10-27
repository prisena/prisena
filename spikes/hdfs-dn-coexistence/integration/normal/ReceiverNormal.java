import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.security.MessageDigest;
import java.security.PrivilegedExceptionAction;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HexFormat;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;
import javax.security.auth.Subject;
import javax.security.auth.callback.CallbackHandler;
import javax.security.auth.login.AppConfigurationEntry;
import javax.security.auth.login.Configuration;
import javax.security.auth.login.LoginContext;
import org.apache.hadoop.hdfs.protocol.datatransfer.IOStreamPair;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssDataTransferReceiver;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssLimits;
import org.apache.hadoop.hdfs.protocol.datatransfer.sasl.DataTransferSaslUtil;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.BaseHeaderProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.ClientOperationHeaderProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.ClientReadStatusProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto.DataTransferEncryptorStatus;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.OpReadBlockProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.Status;
import org.apache.hadoop.hdfs.protocol.proto.HdfsProtos.ExtendedBlockProto;
import org.apache.hadoop.thirdparty.protobuf.ByteString;
import org.apache.hadoop.thirdparty.protobuf.CodedInputStream;
import org.ietf.jgss.GSSContext;
import org.ietf.jgss.GSSCredential;
import org.ietf.jgss.GSSException;
import org.ietf.jgss.GSSManager;
import org.ietf.jgss.MessageProp;
import org.ietf.jgss.Oid;

/** Normal real receiver consumer. No mock GSS, private hook, or storage authority. */
public final class ReceiverNormal {
  private static final String CLIENT = "metadata-client@PRISENA.METADATA.INVALID";
  private static final String ACCEPTOR = "metadata-service/fixture@PRISENA.METADATA.INVALID";
  private static final int PORT = 61190;
  private static final int CLIENT_RECEIVE_MAX = 512;
  private static final int SERVER_RECEIVE_MAX = 65536;
  private static final byte[] EMPTY = new byte[0];
  private static final byte[] PUBLIC32 = {
      0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31};
  // Independent literal oracles: bytes00..ff repeated4 times plus00; 'P' then00..1f.
  private static final String FIRST_SHA256 = "b3981d93eeb64aa900f3e48cfcd48e9bbc89b77732c49ea201c93656c62b6a09";
  private static final String SECOND_SHA256 = "732dbe7de87dd8fc780d6109dc188a907821af2c54012974f989cd12399c2c91";

  private ReceiverNormal() {}

  private static final class FixtureConfiguration extends Configuration {
    private final Map<String, String> options;
    FixtureConfiguration(String principal, String keytab, boolean initiator) {
      Map<String, String> selected = new HashMap<>();
      selected.put("principal", principal);
      selected.put("keyTab", keytab);
      selected.put("isInitiator", Boolean.toString(initiator));
      for (String name : new String[] {"useKeyTab", "storeKey", "doNotPrompt"}) selected.put(name, "true");
      for (String name : new String[] {"useTicketCache", "renewTGT", "refreshKrb5Config", "tryFirstPass",
          "useFirstPass", "storePass", "debug"}) selected.put(name, "false");
      options = Map.copyOf(selected);
    }
    @Override public AppConfigurationEntry[] getAppConfigurationEntry(String name) {
      if (!"prisena-fixture".equals(name)) return null;
      return new AppConfigurationEntry[] {new AppConfigurationEntry(
          "com.sun.security.auth.module.Krb5LoginModule",
          AppConfigurationEntry.LoginModuleControlFlag.REQUIRED, options)};
    }
  }

  private static final class Worker {
    volatile String stage = "not-started";
    volatile String failureType = "";
    int gssMajor = -1;
    int gssMinor = -1;
    boolean completed;
    boolean cleanupReturned = true;
    boolean negotiated;
    boolean terminalSuccess;
    boolean emptyCompletion;
    boolean finalOutputWasNull;
    boolean eof;
    boolean reused;
    boolean peerCloseReturned;
    boolean contextCloseReturned;
    boolean credentialCloseReturned;
    // Strong residual owners on uncertain cleanup; never queried/retried by another thread.
    PrisenaGssDataTransferReceiver uncertainReceiver;
    GSSContext uncertainContext;
    GSSCredential uncertainCredential;
    int requests;
    int acknowledgements;
    int controlsSent;
    int controlsReceived;
    int controlBytes;
    int processingCalls;
    int applicationWraps;
    int applicationUnwraps;
    int firstResponseRecords;
    int secondResponseRecords;
    int maxResponseTokenBytes;
    int clientPlaintextLimit = -1;
    void failure(Throwable error) {
      failureType = error.getClass().getName();
      Throwable status = error instanceof java.security.PrivilegedActionException
          ? ((java.security.PrivilegedActionException) error).getException() : error;
      if (status instanceof GSSException) {
        gssMajor = ((GSSException) status).getMajor();
        gssMinor = ((GSSException) status).getMinor();
      }
    }
  }

  private static void require(boolean value, String fixedText) {
    if (!value) throw new IllegalStateException(fixedText);
  }

  private static <T> T as(Subject subject, PrivilegedExceptionAction<T> action) throws Exception {
    return Subject.doAs(subject, action);
  }

  private static void properties(MessageProp value, boolean privacy) {
    require(value.getPrivacy() == privacy && value.getQOP() == 0 && !value.isDuplicateToken()
        && !value.isOldToken() && !value.isUnseqToken() && !value.isGapToken(), "message properties differ");
  }

  private static void healthyClient(GSSContext context, Oid kerberos) throws Exception {
    require(context.isEstablished() && context.isInitiator() && kerberos.equals(context.getMech())
        && CLIENT.equals(context.getSrcName().toString()) && ACCEPTOR.equals(context.getTargName().toString())
        && context.getMutualAuthState() && context.getReplayDetState() && context.getSequenceDetState()
        && context.getConfState() && context.getIntegState() && !context.getAnonymityState(),
        "actual client context differs");
  }

  private static int varint(InputStream input, int ceiling) throws IOException {
    long value = 0;
    for (int index = 0; index < 5; index++) {
      int next = input.read();
      if (next < 0) throw new IOException("normal protobuf prefix unavailable");
      value |= (long) (next & 127) << (7 * index);
      if ((next & 128) == 0) {
        require(value <= ceiling, "normal protobuf body ceiling");
        return (int) value;
      }
    }
    throw new IOException("normal protobuf prefix ceiling");
  }

  private static byte[] exact(InputStream input, int count) throws IOException {
    byte[] bytes = input.readNBytes(count);
    require(bytes.length == count, "normal body unavailable");
    return bytes;
  }

  private static void writeControl(OutputStream output, byte[] payload, Worker facts) throws IOException {
    require(payload != null && payload.length <= 65536, "normal control payload bound");
    DataTransferEncryptorMessageProto proto = DataTransferEncryptorMessageProto.newBuilder()
        .setStatus(DataTransferEncryptorStatus.SUCCESS).setPayload(ByteString.copyFrom(payload)).build();
    require(proto.getSerializedSize() <= 65536 && facts.controlBytes <= 262144 - proto.getSerializedSize(),
        "normal control aggregate bound");
    facts.controlBytes += proto.getSerializedSize();
    require(++facts.controlsSent <= 4, "normal sent control count");
    proto.writeDelimitedTo(output);
    output.flush();
  }

  private static byte[] readControl(InputStream input, Worker facts) throws IOException {
    int size = varint(input, 65536);
    require(facts.controlBytes <= 262144 - size, "normal control aggregate bound");
    facts.controlBytes += size;
    CodedInputStream coded = CodedInputStream.newInstance(exact(input, size));
    coded.setSizeLimit(65536);
    coded.setRecursionLimit(15);
    DataTransferEncryptorMessageProto proto = DataTransferEncryptorMessageProto.parseFrom(coded);
    require(coded.isAtEnd() && proto.getStatus() == DataTransferEncryptorStatus.SUCCESS
        && proto.hasPayload() && !proto.hasMessage() && proto.getCipherOptionCount() == 0
        && !proto.hasHandshakeSecret() && !proto.hasAccessTokenError(), "normal SUCCESS envelope differs");
    require(++facts.controlsReceived <= 4, "normal received control count");
    return proto.getPayload().toByteArray();
  }

  private static byte[] request(int offset, int length) throws IOException {
    ExtendedBlockProto block = ExtendedBlockProto.newBuilder().setPoolId("public-pool")
        .setBlockId(7).setGenerationStamp(9).setNumBytes(64).build();
    OpReadBlockProto read = OpReadBlockProto.newBuilder().setHeader(ClientOperationHeaderProto.newBuilder()
        .setBaseHeader(BaseHeaderProto.newBuilder().setBlock(block)).setClientName("normal-public"))
        .setOffset(offset).setLen(length).setSendChecksums(true).build();
    ByteArrayOutputStream output = new ByteArrayOutputStream();
    // Independent Hadoop DataTransfer v28 READ_BLOCK opcode81, then generated delimited messages.
    output.write(0); output.write(28); output.write(81);
    read.writeDelimitedTo(output);
    require(output.size() <= 1024, "public request bound");
    return output.toByteArray();
  }

  private static byte[] acknowledgement(Status status) throws IOException {
    ByteArrayOutputStream output = new ByteArrayOutputStream();
    ClientReadStatusProto.newBuilder().setStatus(status).build().writeDelimitedTo(output);
    require(output.size() <= 16, "public ack bound");
    return output.toByteArray();
  }

  private static void checkedRead(PrisenaGssDataTransferReceiver receiver, int offset, int length,
      Worker facts) throws IOException {
    OpReadBlockProto read = receiver.readReadBlock().orElseThrow();
    require(read.getOffset() == offset && read.getLen() == length && read.getSendChecksums()
        && "normal-public".equals(read.getHeader().getClientName())
        && !read.getHeader().getBaseHeader().hasToken(), "public READ_BLOCK fields differ");
    ExtendedBlockProto block = read.getHeader().getBaseHeader().getBlock();
    require("public-pool".equals(block.getPoolId()) && block.getBlockId() == 7
        && block.getGenerationStamp() == 9 && block.getNumBytes() == 64, "public block fields differ");
    facts.requests++;
  }

  private static void sendRecord(OutputStream output, GSSContext context, byte[] bytes,
      int offset, int length, Worker facts) throws Exception {
    require(length > 0 && length <= facts.clientPlaintextLimit, "client plaintext admission");
    MessageProp prop = new MessageProp(0, true);
    byte[] token = context.wrap(bytes, offset, length, prop);
    properties(prop, true);
    require(token != null && token.length > 0 && token.length <= SERVER_RECEIVE_MAX,
        "client protected token bound");
    DataOutputStream framed = new DataOutputStream(output);
    framed.writeInt(token.length);
    framed.write(token);
    framed.flush();
    facts.applicationWraps++;
  }

  private static int response(InputStream input, GSSContext context, int count, String expectedSha,
      Worker facts) throws Exception {
    MessageDigest digest = MessageDigest.getInstance("SHA-256");
    int total = 0;
    int records = 0;
    DataInputStream framed = new DataInputStream(input);
    while (total < count) {
      require(records < 16, "normal response record count bound");
      long size = Integer.toUnsignedLong(framed.readInt());
      require(size > 0 && size <= CLIENT_RECEIVE_MAX, "actual response token bound");
      byte[] token = exact(framed, (int) size);
      MessageProp prop = new MessageProp(0, false);
      byte[] plain = context.unwrap(token, 0, token.length, prop);
      properties(prop, true);
      require(plain != null && plain.length > 0 && plain.length <= count - total,
          "normal response plaintext bound");
      digest.update(plain);
      total += plain.length;
      records++;
      facts.applicationUnwraps++;
      facts.maxResponseTokenBytes = Math.max(facts.maxResponseTokenBytes, token.length);
    }
    require(expectedSha.equals(HexFormat.of().formatHex(digest.digest())), "public response oracle differs");
    return records;
  }

  private static void server(Subject subject, ServerSocket listener, AtomicReference<Socket> owned,
      Worker facts) {
    try {
      as(subject, () -> {
        GSSCredential credential = null;
        GSSContext callerOwnedContext = null;
        PrisenaGssDataTransferReceiver receiver = null;
        facts.stage = "server-accept";
        try (Socket socket = listener.accept()) {
          owned.set(socket);
          require(socket.getInetAddress().isLoopbackAddress() && socket.getLocalPort() == PORT,
              "actual server socket differs");
          socket.setSoTimeout(10000);
          GSSManager manager = GSSManager.getInstance();
          Oid kerberos = new Oid("1.2.840.113554.1.2.2");
          Oid principal = new Oid("1.2.840.113554.1.2.2.1");
          facts.stage = "server-explicit-context";
          credential = manager.createCredential(manager.createName(ACCEPTOR, principal, kerberos),
              GSSCredential.DEFAULT_LIFETIME, kerberos, GSSCredential.ACCEPT_ONLY);
          callerOwnedContext = manager.createContext(credential);
          receiver = new PrisenaGssDataTransferReceiver(callerOwnedContext, ACCEPTOR,
              PrisenaGssLimits.firstCohort(), socket.getInputStream(), socket.getOutputStream());
          callerOwnedContext = null; // Receiver alone owns and disposes the successful transfer.
          facts.stage = "receiver-negotiate";
          receiver.negotiate();
          facts.negotiated = true;
          IOStreamPair streams = receiver.streams();
          require(receiver.streams() == streams, "returned adapters differ");
          facts.stage = "receiver-first-read-ack";
          checkedRead(receiver, 3, 5, facts);
          facts.stage = "receiver-chunked-output";
          byte[] public1025 = new byte[1025];
          for (int index = 0; index < public1025.length; index++) public1025[index] = (byte) index;
          streams.out.write(public1025);
          streams.out.flush();
          require(receiver.readClientReadStatus().getStatus() == Status.CHECKSUM_OK, "public first ack differs");
          facts.acknowledgements++;
          facts.stage = "receiver-reused-read-ack";
          checkedRead(receiver, 11, 7, facts);
          require(receiver.streams() == streams, "reused adapters differ");
          facts.reused = true;
          streams.out.write('P');
          streams.out.write(PUBLIC32, 0, PUBLIC32.length);
          streams.out.flush();
          require(receiver.readClientReadStatus().getStatus() == Status.SUCCESS, "public second ack differs");
          facts.acknowledgements++;
          facts.stage = "receiver-clean-eof";
          require(receiver.readReadBlock().isEmpty() && receiver.readReadBlock().isEmpty()
              && streams.in.read() == -1, "clean protected EOF differs");
          facts.eof = true;
          facts.completed = true;
          facts.stage = "receiver-normal-complete";
        } finally {
          // No automatic retry: uncertain dispose retains credential/login obligations.
          boolean contextRetired = true;
          if (receiver != null) {
            try { receiver.close(); facts.contextCloseReturned = true; }
            catch (Throwable failure) {
              contextRetired = false; facts.cleanupReturned = false; facts.uncertainReceiver = receiver;
            }
          } else if (callerOwnedContext != null) {
            try { callerOwnedContext.dispose(); } catch (Throwable failure) {
              contextRetired = false; facts.cleanupReturned = false; facts.uncertainContext = callerOwnedContext;
            }
          }
          if (credential != null && contextRetired) {
            try { credential.dispose(); facts.credentialCloseReturned = true; }
            catch (Throwable failure) { facts.cleanupReturned = false; facts.uncertainCredential = credential; }
          } else if (credential != null) {
            facts.uncertainCredential = credential;
          }
        }
        facts.peerCloseReturned = true; // Reached only after the real Socket.close returned normally.
        return null;
      });
    } catch (Throwable failure) { facts.failure(failure); }
  }

  private static void client(Subject subject, AtomicReference<Socket> owned, Worker facts) {
    try {
      as(subject, () -> {
        GSSCredential credential = null;
        GSSContext context = null;
        facts.stage = "client-connect";
        try (Socket socket = new Socket()) {
          owned.set(socket);
          socket.connect(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), PORT), 3000);
          socket.setSoTimeout(10000);
          require(socket.getInetAddress().isLoopbackAddress() && socket.getPort() == PORT,
              "actual client socket differs");
          GSSManager manager = GSSManager.getInstance();
          Oid kerberos = new Oid("1.2.840.113554.1.2.2");
          Oid principal = new Oid("1.2.840.113554.1.2.2.1");
          facts.stage = "client-explicit-context";
          credential = manager.createCredential(manager.createName(CLIENT, principal, kerberos),
              GSSCredential.DEFAULT_LIFETIME, kerberos, GSSCredential.INITIATE_ONLY);
          context = manager.createContext(manager.createName(ACCEPTOR, principal, kerberos), kerberos,
              credential, GSSContext.DEFAULT_LIFETIME);
          context.requestMutualAuth(true);
          context.requestReplayDet(true);
          context.requestSequenceDet(true);
          context.requestConf(true);
          context.requestInteg(true);
          context.requestCredDeleg(false);
          InputStream input = socket.getInputStream();
          OutputStream output = socket.getOutputStream();
          facts.stage = "client-hadoop-handshake";
          new DataOutputStream(output).writeInt(DataTransferSaslUtil.SASL_TRANSFER_MAGIC_NUMBER);
          byte[] initial = context.initSecContext(EMPTY, 0, 0);
          facts.processingCalls++;
          require(initial != null && initial.length > 0, "initial context token unavailable");
          writeControl(output, initial, facts);
          byte[] finalServerToken = readControl(input, facts);
          require(finalServerToken.length > 0, "mutual server token unavailable");
          byte[] completion = context.initSecContext(finalServerToken, 0, finalServerToken.length);
          facts.processingCalls++;
          healthyClient(context, kerberos);
          require(completion == null || completion.length == 0, "normal final client token differs");
          facts.finalOutputWasNull = completion == null;
          writeControl(output, completion == null ? EMPTY : completion, facts);
          facts.emptyCompletion = true;
          facts.stage = "client-layer-selection";
          byte[] wrappedOffer = readControl(input, facts);
          MessageProp offerProp = new MessageProp(0, false);
          byte[] offer = context.unwrap(wrappedOffer, 0, wrappedOffer.length, offerProp);
          properties(offerProp, false);
          require(Arrays.equals(offer, new byte[] {4, 1, 0, 0}), "server auth-conf offer differs");
          byte[] selection = {4, 0, 2, 0}; // auth-conf,512 token bytes, absent authzid.
          require(context.getWrapSizeLimit(0, false, 65536) >= selection.length, "selection wrap admission");
          MessageProp selectProp = new MessageProp(0, false);
          byte[] protectedSelection = context.wrap(selection, 0, selection.length, selectProp);
          properties(selectProp, false);
          writeControl(output, protectedSelection, facts);
          require(readControl(input, facts).length == 0, "terminal empty Hadoop SUCCESS unavailable");
          facts.terminalSuccess = true;
          facts.negotiated = true;
          healthyClient(context, kerberos);
          facts.clientPlaintextLimit = context.getWrapSizeLimit(0, true, SERVER_RECEIVE_MAX);
          byte[] firstRequest = request(3, 5);
          facts.stage = "client-split-read-ack";
          // Version and generated message body cross actual confidential record boundaries.
          sendRecord(output, context, firstRequest, 0, 1, facts);
          sendRecord(output, context, firstRequest, 1, firstRequest.length - 2, facts);
          sendRecord(output, context, firstRequest, firstRequest.length - 1, 1, facts);
          facts.stage = "client-chunked-response";
          facts.firstResponseRecords = response(input, context, 1025, FIRST_SHA256, facts);
          require(facts.firstResponseRecords >= 3, "normal protected chunking not observed");
          byte[] firstAck = acknowledgement(Status.CHECKSUM_OK);
          sendRecord(output, context, firstAck, 0, firstAck.length, facts);
          facts.stage = "client-reused-read-ack";
          byte[] secondRequest = request(11, 7);
          sendRecord(output, context, secondRequest, 0, secondRequest.length, facts);
          facts.secondResponseRecords = response(input, context, 33, SECOND_SHA256, facts);
          require(facts.secondResponseRecords == 2, "normal single-byte/array writes differ");
          byte[] secondAck = acknowledgement(Status.SUCCESS);
          sendRecord(output, context, secondAck, 0, secondAck.length, facts);
          facts.reused = true;
          facts.stage = "client-half-close";
          socket.shutdownOutput();
          require(input.read() == -1, "server clean socket EOF unavailable");
          facts.eof = true;
          healthyClient(context, kerberos);
          facts.completed = true;
          facts.stage = "client-normal-complete";
        } finally {
          boolean contextRetired = true;
          if (context != null) try { context.dispose(); facts.contextCloseReturned = true; } catch (Throwable failure) {
            contextRetired = false; facts.cleanupReturned = false; facts.uncertainContext = context;
          }
          if (credential != null && contextRetired) try { credential.dispose(); facts.credentialCloseReturned = true; }
          catch (Throwable failure) { facts.cleanupReturned = false; facts.uncertainCredential = credential; }
          else if (credential != null) { facts.uncertainCredential = credential; }
        }
        facts.peerCloseReturned = true;
        return null;
      });
    } catch (Throwable failure) { facts.failure(failure); }
  }

  private static boolean join(Thread thread, long deadline) throws InterruptedException {
    while (thread.isAlive()) {
      long remaining = deadline - System.nanoTime();
      if (remaining <= 0) return false;
      thread.join(Math.max(1L, Math.min(remaining / 1_000_000L, 100L)));
    }
    // Even a worker already observed terminated is actually joined before cleanup/publication.
    thread.join();
    return true;
  }

  public static void main(String[] args) {
    Worker server = new Worker();
    Worker client = new Worker();
    Subject clientSubject = new Subject();
    Subject acceptorSubject = new Subject();
    LoginContext clientLogin = null;
    LoginContext acceptorLogin = null;
    boolean clientLoggedIn = false;
    boolean acceptorLoggedIn = false;
    boolean loginCleanup = true;
    boolean socketCleanup = true;
    boolean listenerCloseReturned = false;
    boolean forcedWakeup = false;
    boolean serverStarted = false;
    boolean clientStarted = false;
    boolean serverJoined = false;
    boolean clientJoined = false;
    ServerSocket listener = null;
    Thread serverThread = null;
    Thread clientThread = null;
    AtomicReference<Socket> serverSocket = new AtomicReference<>();
    AtomicReference<Socket> clientSocket = new AtomicReference<>();
    String stage = "preconditions";
    String failureType = "";
    try {
      require(args.length == 0, "no consumer arguments");
      require("true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))
          && "true".equals(System.getProperty("sun.security.krb5.disableReferrals"))
          && "/state/fixture/krb5.conf".equals(System.getProperty("java.security.krb5.conf")),
          "explicit fixture policy differs");
      for (String name : new String[] {"sun.security.krb5.principal", "sun.security.jgss.native",
          "java.security.krb5.kdc", "java.security.krb5.realm", "sun.security.krb5.rcache",
          "java.security.auth.login.config", "sun.security.krb5.debug", "sun.security.jgss.debug",
          "java.security.properties", "sun.security.jgss.mechanism"}) {
        require(System.getProperty(name) == null, "alternate property present");
      }
      CallbackHandler noPrompt = callbacks -> { throw new IOException("unexpected fixture callback"); };
      clientLogin = new LoginContext("prisena-fixture", clientSubject, noPrompt,
          new FixtureConfiguration(CLIENT, "/state/fixture/client.keytab", true));
      acceptorLogin = new LoginContext("prisena-fixture", acceptorSubject, noPrompt,
          new FixtureConfiguration(ACCEPTOR, "/state/fixture/acceptor.keytab", false));
      stage = "client-login";
      clientLogin.login(); clientLoggedIn = true;
      stage = "acceptor-login";
      acceptorLogin.login(); acceptorLoggedIn = true;
      stage = "listener-bind";
      listener = new ServerSocket();
      listener.setSoTimeout(10000);
      listener.bind(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), PORT), 1);
      require(listener.getInetAddress().isLoopbackAddress() && listener.getLocalPort() == PORT,
          "actual loopback listener differs");
      ServerSocket actualListener = listener;
      serverThread = new Thread(() -> server(acceptorSubject, actualListener, serverSocket, server),
          "prisena-normal-receiver");
      clientThread = new Thread(() -> client(clientSubject, clientSocket, client), "prisena-normal-client");
      stage = "real-workers";
      serverThread.start(); serverStarted = true;
      clientThread.start(); clientStarted = true;
      long deadline = System.nanoTime() + 30_000_000_000L;
      serverJoined = join(serverThread, deadline);
      clientJoined = join(clientThread, deadline);
      require(serverJoined && clientJoined, "actual normal worker join incomplete");
      stage = "normal-receiver-observed";
    } catch (Throwable failure) { failureType = failure.getClass().getName(); }
    finally {
      boolean live = (serverThread != null && serverThread.isAlive())
          || (clientThread != null && clientThread.isAlive());
      if (live) {
        forcedWakeup = true;
        for (Socket socket : new Socket[] {serverSocket.get(), clientSocket.get()}) {
          if (socket != null) try { socket.close(); } catch (Throwable failure) { socketCleanup = false; }
        }
      }
      if (listener != null) try { listener.close(); listenerCloseReturned = true; }
      catch (Throwable failure) { socketCleanup = false; }
      long drain = System.nanoTime() + 5_000_000_000L;
      for (Thread worker : new Thread[] {serverThread, clientThread}) {
        if (worker != null && worker.isAlive()) worker.interrupt();
      }
      try {
        if (serverThread != null) serverJoined = join(serverThread, drain);
        if (clientThread != null) clientJoined = join(clientThread, drain);
      } catch (InterruptedException failure) { Thread.currentThread().interrupt(); loginCleanup = false; }
      // Never remove login/Subject keys while a context owner or worker is uncertain.
      if (serverStarted && clientStarted && serverJoined && clientJoined
          && server.cleanupReturned && client.cleanupReturned) {
        if (clientLoggedIn) try { clientLogin.logout(); } catch (Throwable failure) { loginCleanup = false; }
        if (acceptorLoggedIn) try { acceptorLogin.logout(); } catch (Throwable failure) { loginCleanup = false; }
      } else { loginCleanup = false; }
    }
    boolean passed = failureType.isEmpty() && server.failureType.isEmpty() && client.failureType.isEmpty()
        && serverStarted && clientStarted && serverJoined && clientJoined && !forcedWakeup
        && server.completed && client.completed && server.negotiated && client.negotiated
        && client.terminalSuccess && client.emptyCompletion && server.requests == 2 && server.acknowledgements == 2
        && server.reused && client.reused && server.eof && client.eof && server.cleanupReturned
        && client.cleanupReturned && loginCleanup && socketCleanup && listenerCloseReturned
        && server.peerCloseReturned && client.peerCloseReturned && server.contextCloseReturned
        && client.contextCloseReturned && server.credentialCloseReturned && client.credentialCloseReturned
        && client.processingCalls == 2
        && client.controlsSent == 3 && client.controlsReceived == 3 && client.applicationWraps == 6
        && client.firstResponseRecords >= 3 && client.secondResponseRecords == 2;
    System.out.println("{\"schema\":\"prisena-receiver-normal-v1\",\"passed\":" + passed
        + ",\"receiverNegotiated\":" + server.negotiated + ",\"clientNegotiated\":" + client.negotiated
        + ",\"terminalSuccessObserved\":" + client.terminalSuccess + ",\"emptyCompletionObserved\":" + client.emptyCompletion
        + ",\"finalClientOutputWasNull\":" + client.finalOutputWasNull
        + ",\"readRequests\":" + server.requests + ",\"readAcknowledgements\":" + server.acknowledgements
        + ",\"adaptersReused\":" + (server.reused && client.reused)
        + ",\"cleanEof\":" + (server.eof && client.eof)
        + ",\"serverWorkerStarted\":" + serverStarted + ",\"clientWorkerStarted\":" + clientStarted
        + ",\"serverWorkerJoined\":" + serverJoined + ",\"clientWorkerJoined\":" + clientJoined
        + ",\"forcedWakeup\":" + forcedWakeup + ",\"cleanupReturned\":"
        + (server.cleanupReturned && client.cleanupReturned && loginCleanup && socketCleanup)
        + ",\"serverPeerCloseReturned\":" + server.peerCloseReturned
        + ",\"clientPeerCloseReturned\":" + client.peerCloseReturned
        + ",\"listenerCloseReturned\":" + listenerCloseReturned
        + ",\"serverContextCloseReturned\":" + server.contextCloseReturned
        + ",\"clientContextCloseReturned\":" + client.contextCloseReturned
        + ",\"serverCredentialCloseReturned\":" + server.credentialCloseReturned
        + ",\"clientCredentialCloseReturned\":" + client.credentialCloseReturned
        + ",\"controlSent\":" + client.controlsSent + ",\"controlReceived\":" + client.controlsReceived
        + ",\"controlBodyBytes\":" + client.controlBytes + ",\"clientProcessingCalls\":" + client.processingCalls
        + ",\"clientApplicationWraps\":" + client.applicationWraps
        + ",\"clientApplicationUnwraps\":" + client.applicationUnwraps
        + ",\"firstResponseRecords\":" + client.firstResponseRecords
        + ",\"secondResponseRecords\":" + client.secondResponseRecords
        + ",\"maxResponseTokenBytes\":" + client.maxResponseTokenBytes
        + ",\"clientSendPlaintextLimit\":" + client.clientPlaintextLimit
        + ",\"serverReceiveMax\":65536,\"clientReceiveMax\":512,\"firstResponseBytes\":1025,\"secondResponseBytes\":33"
        + ",\"stage\":\"" + stage + "\",\"failureType\":\"" + failureType
        + "\",\"serverStage\":\"" + server.stage + "\",\"serverFailureType\":\"" + server.failureType
        + "\",\"clientStage\":\"" + client.stage + "\",\"clientFailureType\":\"" + client.failureType
        + "\",\"serverGssMajor\":" + server.gssMajor + ",\"serverGssMinor\":" + server.gssMinor
        + ",\"clientGssMajor\":" + client.gssMajor + ",\"clientGssMinor\":" + client.gssMinor + "}");
    if (!passed) System.exit(1);
  }
}
