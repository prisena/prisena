package prisena.fixture;

import java.io.ByteArrayOutputStream;
import java.io.Closeable;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URI;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.security.MessageDigest;
import java.security.PrivilegedExceptionAction;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import java.util.Set;
import javax.security.auth.Subject;
import javax.security.auth.kerberos.KerberosPrincipal;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.fs.FSDataInputStream;
import org.apache.hadoop.fs.FSDataOutputStream;
import org.apache.hadoop.fs.FileSystem;
import org.apache.hadoop.fs.Path;
import org.apache.hadoop.hdfs.DistributedFileSystem;
import org.apache.hadoop.hdfs.protocol.LocatedBlock;
import org.apache.hadoop.hdfs.protocol.LocatedBlocks;
import org.apache.hadoop.hdfs.protocol.datatransfer.DataTransferProtoUtil;
import org.apache.hadoop.hdfs.protocol.datatransfer.PacketHeader;
import org.apache.hadoop.hdfs.protocol.datatransfer.Sender;
import org.apache.hadoop.hdfs.protocol.datatransfer.sasl.DataTransferSaslUtil;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.BlockOpResponseProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.ClientReadStatusProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto.DataTransferEncryptorStatus;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.Status;
import org.apache.hadoop.hdfs.server.datanode.CachingStrategy;
import org.apache.hadoop.security.UserGroupInformation;
import org.apache.hadoop.security.authentication.util.SubjectUtil;
import org.apache.hadoop.thirdparty.protobuf.ByteString;
import org.apache.hadoop.thirdparty.protobuf.CodedInputStream;
import org.apache.hadoop.util.DataChecksum;
import org.ietf.jgss.GSSContext;
import org.ietf.jgss.GSSCredential;
import org.ietf.jgss.GSSManager;
import org.ietf.jgss.MessageProp;
import org.ietf.jgss.Oid;

/** Normal owned-storage public-API consumer; never a production Reader or NN20 proof. */
public final class CoexistenceNormal {
  private static final int FILE_BYTES = 346300;
  private static final int BLOCK_BYTES = 65536;
  private static final String FILE_SHA = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588";
  private static final int CLIENT_RECEIVE_MAX = 512;
  private static final int SERVER_RECEIVE_MAX = 65536;
  private static final int MAX_PACKET_BYTES = 131072;
  private static final byte[] EMPTY = new byte[0];
  private static final long[][] RANGES = {{0,4},{17,1025},{65520,32},{131056,64},{346292,8}};
  // Retain uncertain caller-owned objects until the actual process is reaped; no cleanup retry.
  private static final Object[] uncertainOwners = new Object[4];

  private static void retainUncertain(Object owner) {
    for (Object held : uncertainOwners) if (held == owner) return;
    for (int index = 0; index < uncertainOwners.length; index++) {
      if (uncertainOwners[index] == null) { uncertainOwners[index] = owner; return; }
    }
    throw new IllegalStateException("normal finite owner retention invariant");
  }

  private static boolean hasUncertainOwner() {
    for (Object held : uncertainOwners) if (held != null) return true;
    return false;
  }

  private CoexistenceNormal() {}

  private static final class Facts {
    boolean oracleValidated;
    boolean normalReadinessObserved;
    boolean ordinaryCloseUncertain;
    boolean writerCloseReturned;
    boolean ordinarySequential;
    boolean ordinaryPositioned;
    boolean ordinaryStreamReuse;
    boolean ordinaryReadback;
    boolean closedFileObserved;
    boolean filesystemCloseReturned;
    boolean loginLogoutReturned;
    boolean gssNegotiated;
    boolean gssCleanEof;
    boolean gssCloseReturned;
    int blocks;
    int ordinaryRangeReads;
    int gssRangeReads;
    int gssBlockReads;
    int gssAckWrites;
    int gssPackets;
    int gssChecksumChunks;
    int gssWraps;
    int gssUnwraps;
    int maxReceivedToken;
    String stage = "arguments";
    String failureClass = "";
  }

  private static void require(boolean condition, String fixed) throws IOException {
    if (!condition) throw new IOException(fixed);
  }

  private static String raw(Configuration conf, String key) throws IOException {
    String value = conf.getRaw(key);
    require(value != null && !value.isEmpty() && value.length() <= 4096
        && value.equals(value.trim()) && !value.contains("${"), "explicit fixture setting required");
    for (int index = 0; index < value.length(); index++) {
      require(!Character.isISOControl(value.charAt(index)), "fixture setting character refused");
    }
    return value;
  }

  private static byte[] exact(InputStream input, int count) throws IOException {
    require(count >= 0 && count <= MAX_PACKET_BYTES, "finite input allocation required");
    byte[] bytes = input.readNBytes(count);
    require(bytes.length == count, "normal input body incomplete");
    return bytes;
  }

  private static int delimitedLength(InputStream input, int maximum) throws IOException {
    long value = 0;
    for (int index = 0; index < 5; index++) {
      int next = input.read();
      require(next >= 0, "normal protobuf prefix incomplete");
      value |= (long) (next & 127) << (index * 7);
      if ((next & 128) == 0) {
        require(value > 0 && value <= maximum, "normal protobuf body limit");
        return (int) value;
      }
    }
    throw new IOException("normal protobuf prefix limit");
  }

  private static CodedInputStream coded(byte[] body, int maximum) {
    CodedInputStream value = CodedInputStream.newInstance(body);
    value.setSizeLimit(maximum);
    value.setRecursionLimit(15);
    return value;
  }

  private static void properties(MessageProp value, boolean privacy) throws IOException {
    require(value.getPrivacy() == privacy && value.getQOP() == 0 && !value.isDuplicateToken()
        && !value.isOldToken() && !value.isUnseqToken() && !value.isGapToken(), "actual message protection differs");
  }

  private static void verifyOracle(byte[] actual, byte[] oracle, int offset, int length) throws IOException {
    require(actual.length == length && Arrays.equals(actual, Arrays.copyOfRange(oracle, offset, offset + length)),
        "independent public oracle differs");
  }

  private static byte[] oracle(String supplied) throws Exception {
    java.nio.file.Path path = java.nio.file.Path.of(supplied);
    require(path.isAbsolute() && Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)
        && !Files.isSymbolicLink(path) && Files.size(path) == FILE_BYTES, "exact public oracle file required");
    byte[] value;
    try (InputStream input = Files.newInputStream(path)) { value = input.readNBytes(FILE_BYTES + 1); }
    require(value.length == FILE_BYTES && FILE_SHA.equals(
        HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(value))), "public oracle hash differs");
    return value;
  }

  private static void sequential(FSDataInputStream input, byte[] oracle) throws IOException {
    byte[] actual = new byte[FILE_BYTES];
    input.readFully(actual);
    require(input.read() == -1 && Arrays.equals(actual, oracle), "ordinary sequential read differs");
  }

  private static void closeOrdinary(Closeable stream, Facts facts) throws IOException {
    try { stream.close(); }
    catch (Throwable failure) {
      facts.ordinaryCloseUncertain = true;
      retainUncertain(stream);
      throw failure;
    }
  }

  private static void awaitReady(DistributedFileSystem fs, Facts facts) throws Exception {
    facts.stage = "ordinary-readiness";
    long deadline = System.nanoTime() + 30_000_000_000L;
    for (int attempt = 0; attempt < 300; attempt++) {
      require(System.nanoTime() - deadline < 0, "normal NN/DN readiness deadline exceeded");
      org.apache.hadoop.hdfs.protocol.DatanodeInfo[] nodes = fs.getDataNodeStats();
      require(System.nanoTime() - deadline < 0, "normal NN/DN readiness deadline exceeded");
      boolean safeMode = fs.isInSafeMode();
      require(System.nanoTime() - deadline < 0, "normal NN/DN readiness deadline exceeded");
      if (!safeMode && nodes.length == 1
          && "127.0.0.1".equals(nodes[0].getIpAddr()) && nodes[0].getXferPort() == 19966) {
        require(System.nanoTime() - deadline < 0, "normal NN/DN readiness deadline exceeded");
        facts.normalReadinessObserved = true;
        return;
      }
      require(System.nanoTime() - deadline < 0, "normal NN/DN readiness deadline exceeded");
      Thread.sleep(100);
    }
    throw new IOException("normal NN/DN readiness observation limit");
  }

  private static void ordinary(DistributedFileSystem fs, Path file, byte[] oracle, Facts facts) throws Exception {
    require(!fs.exists(file), "fresh owned HDFS file required");
    require(fs.mkdirs(file.getParent()), "owned HDFS directory unavailable");
    facts.stage = "ordinary-write-close";
    FSDataOutputStream output = fs.create(file, false, 8192, (short) 1, BLOCK_BYTES);
    try {
      output.write(oracle);
    } finally {
      closeOrdinary(output, facts);
      facts.writerCloseReturned = true;
    }
    require(fs.getFileStatus(file).isFile() && fs.getFileStatus(file).getLen() == FILE_BYTES,
        "ordinary stored file length differs");
    facts.stage = "ordinary-sequential";
    FSDataInputStream sequentialInput = fs.open(file, 8192);
    try { sequential(sequentialInput, oracle); }
    finally { closeOrdinary(sequentialInput, facts); }
    facts.ordinarySequential = true;
    facts.stage = "ordinary-positioned-reuse";
    FSDataInputStream input = fs.open(file, 8192);
    try {
      for (long[] range : RANGES) {
        int offset = Math.toIntExact(range[0]);
        int count = Math.toIntExact(range[1]);
        input.seek(offset);
        byte[] actual = new byte[count];
        input.readFully(actual);
        verifyOracle(actual, oracle, offset, count);
        long position = input.getPos();
        input.readFully(offset, actual);
        verifyOracle(actual, oracle, offset, count);
        require(input.getPos() == position, "ordinary positioned read changed stream position");
        facts.ordinaryRangeReads++;
      }
    } finally { closeOrdinary(input, facts); }
    facts.ordinaryPositioned = true;
    facts.ordinaryStreamReuse = true;
    facts.stage = "ordinary-reopen-readback";
    FSDataInputStream readbackInput = fs.open(file, 8192);
    try { sequential(readbackInput, oracle); }
    finally { closeOrdinary(readbackInput, facts); }
    facts.ordinaryReadback = true;
  }

  private static List<LocatedBlock> locations(DistributedFileSystem fs, Path file,
      InetSocketAddress stock, Facts facts) throws IOException {
    LocatedBlocks observed = fs.getLocatedBlocks(file, 0, FILE_BYTES);
    require(observed != null && !observed.isUnderConstruction() && observed.getFileLength() == FILE_BYTES,
        "closed real NN file observation required");
    List<LocatedBlock> blocks = observed.getLocatedBlocks();
    require(blocks != null && blocks.size() == 6, "six real replicated blocks required");
    long next = 0;
    for (LocatedBlock block : blocks) {
      require(!block.isStriped() && !block.isCorrupt() && block.getStartOffset() == next
          && block.getBlockSize() > 0 && block.getBlockSize() <= BLOCK_BYTES
          && block.getLocations().length == 1 && block.getBlockToken() != null
          && block.getBlockToken().getIdentifier().length > 0 && block.getBlockToken().getIdentifier().length <= 65536
          && block.getBlockToken().getPassword().length == 32, "real block/token cohort differs");
      require(stock.getAddress().getHostAddress().equals(block.getLocations()[0].getIpAddr())
          && stock.getPort() == block.getLocations()[0].getXferPort(), "NN advertised stock endpoint differs");
      next = Math.addExact(next, block.getBlockSize());
    }
    require(next == FILE_BYTES, "real blocks do not cover exact closed file");
    facts.blocks = blocks.size();
    facts.closedFileObserved = true;
    return blocks;
  }

  /** One actual initiator/context/socket; only the owning thread calls its GSS APIs. */
  private static final class GssClient implements Closeable {
    private final Thread owner = Thread.currentThread();
    private final String principal;
    private final String service;
    private final Facts facts;
    private Socket socket;
    private InputStream rawInput;
    private OutputStream rawOutput;
    private GSSCredential credential;
    private GSSContext context;
    private GSSManager manager;
    private boolean credentialCreationAttempted;
    private boolean credentialCreationReturned;
    private boolean creationAttempted;
    private boolean creationReturned;
    private boolean closeAttempted;
    private boolean ready;
    private int controls;
    private int controlBytes;
    private int plaintextLimit;
    private int receivedRecords;
    private int wrapAdmissions;
    private int receivedBytes;
    private byte[] decoded;
    private int decodedPosition;
    private long handshakeDeadline;

    GssClient(String principal, String service, Facts facts) {
      this.principal = principal;
      this.service = service;
      this.facts = facts;
    }

    private void owner() throws IOException { require(owner == Thread.currentThread(), "GSS caller thread differs"); }
    private void deadline() throws IOException {
      require(System.nanoTime() - handshakeDeadline < 0, "normal handshake deadline exceeded");
    }
    private void healthy() throws Exception {
      owner();
      require(context.isEstablished() && context.isInitiator()
          && "1.2.840.113554.1.2.2".equals(context.getMech().toString())
          && principal.equals(context.getSrcName().toString()) && service.equals(context.getTargName().toString())
          && context.getMutualAuthState() && context.getReplayDetState() && context.getSequenceDetState()
          && context.getConfState() && context.getIntegState() && !context.getAnonymityState(),
          "actual initiator context differs");
    }

    private void controlWrite(byte[] payload) throws IOException {
      deadline();
      require(payload != null && payload.length <= 65500 && ++controls <= 8, "normal control output bound");
      DataTransferEncryptorMessageProto message = DataTransferEncryptorMessageProto.newBuilder()
          .setStatus(DataTransferEncryptorStatus.SUCCESS).setPayload(ByteString.copyFrom(payload)).build();
      controlBytes += message.getSerializedSize();
      require(message.getSerializedSize() <= 65536 && controlBytes <= 262144, "normal control aggregate bound");
      message.writeDelimitedTo(rawOutput);
      rawOutput.flush();
      deadline();
    }

    private byte[] controlRead() throws IOException {
      deadline();
      require(++controls <= 8, "normal control input count");
      int length = delimitedLength(rawInput, 65536);
      controlBytes += length;
      require(controlBytes <= 262144, "normal control aggregate bound");
      CodedInputStream coded = coded(exact(rawInput, length), 65536);
      DataTransferEncryptorMessageProto message = DataTransferEncryptorMessageProto.parseFrom(coded);
      require(coded.isAtEnd() && message.getStatus() == DataTransferEncryptorStatus.SUCCESS
          && message.hasPayload() && !message.hasMessage() && message.getCipherOptionCount() == 0
          && !message.hasHandshakeSecret() && !message.hasAccessTokenError(), "normal SUCCESS envelope differs");
      deadline();
      return message.getPayload().toByteArray();
    }

    void open(InetSocketAddress address) throws Exception {
      owner();
      require(socket == null && !closeAttempted, "fresh GSS client required");
      socket = new Socket();
      socket.connect(address, 3000);
      socket.setSoTimeout(10000);
      require(socket.getInetAddress().isLoopbackAddress() && socket.getPort() == address.getPort(),
          "actual GSS mapped endpoint differs");
      rawInput = socket.getInputStream();
      rawOutput = socket.getOutputStream();
      manager = GSSManager.getInstance();
      Oid mechanism = new Oid("1.2.840.113554.1.2.2");
      Oid nameType = new Oid("1.2.840.113554.1.2.2.1");
      Subject subject = SubjectUtil.current();
      require(subject != null && subject.getPrincipals(KerberosPrincipal.class)
          .contains(new KerberosPrincipal(principal)), "actual explicit initiator Subject differs");
      Set<Object> privateCredentials = subject.getPrivateCredentials();
      synchronized (privateCredentials) {
        for (Object existing : privateCredentials) {
          require(!(existing instanceof GSSCredential), "borrowed Subject GSS credential refused");
        }
        credentialCreationAttempted = true;
        credential = manager.createCredential(manager.createName(principal, nameType, mechanism),
            GSSCredential.DEFAULT_LIFETIME, mechanism, GSSCredential.INITIATE_ONLY);
        credentialCreationReturned = true;
      }
      require(credential.getMechs().length == 1 && mechanism.equals(credential.getMechs()[0])
          && credential.getUsage(mechanism) == GSSCredential.INITIATE_ONLY
          && principal.equals(credential.getName(mechanism).toString())
          && credential.getRemainingInitLifetime(mechanism) > 0, "actual explicit initiator credential differs");
      creationAttempted = true;
      context = manager.createContext(manager.createName(service, nameType, mechanism), mechanism,
          credential, GSSContext.DEFAULT_LIFETIME);
      creationReturned = true;
      context.requestMutualAuth(true);
      context.requestReplayDet(true);
      context.requestSequenceDet(true);
      context.requestConf(true);
      context.requestInteg(true);
      context.requestCredDeleg(false);
      handshakeDeadline = System.nanoTime() + 10_000_000_000L;
      new DataOutputStream(rawOutput).writeInt(DataTransferSaslUtil.SASL_TRANSFER_MAGIC_NUMBER);
      byte[] initial = context.initSecContext(EMPTY, 0, 0);
      require(initial != null && initial.length > 0, "normal initial GSS token missing");
      controlWrite(initial);
      byte[] returned = controlRead();
      require(returned.length > 0, "actual final server token missing");
      byte[] completion = context.initSecContext(returned, 0, returned.length);
      healthy();
      require(completion == null || completion.length == 0, "normal empty client completion required");
      controlWrite(completion == null ? EMPTY : completion);
      byte[] encodedOffer = controlRead();
      MessageProp offerProperties = new MessageProp(0, false);
      byte[] offer = context.unwrap(encodedOffer, 0, encodedOffer.length, offerProperties);
      properties(offerProperties, false);
      require(Arrays.equals(offer, new byte[] {4,1,0,0}), "auth-conf-only server maximum differs");
      byte[] selection = {4,0,2,0};
      require(context.getWrapSizeLimit(0, false, 65536) >= 4, "normal selection wrap limit");
      MessageProp selectionProperties = new MessageProp(0, false);
      byte[] selected = context.wrap(selection, 0, selection.length, selectionProperties);
      properties(selectionProperties, false);
      controlWrite(selected);
      require(controlRead().length == 0, "terminal empty Hadoop SUCCESS missing");
      healthy();
      plaintextLimit = Math.min(SERVER_RECEIVE_MAX, context.getWrapSizeLimit(0, true, SERVER_RECEIVE_MAX));
      require(plaintextLimit > 0 && controls == 6, "normal confidential plaintext limit");
      ready = true;
      facts.gssNegotiated = true;
    }

    private void protectedWrite(byte[] bytes, int offset, int length) throws IOException {
      owner();
      require(ready && !closeAttempted, "GSS application stream unavailable");
      try {
        int position = offset;
        int remaining = length;
        while (remaining > 0) {
          require(++wrapAdmissions <= 4096, "normal application wrap count");
          int count = Math.min(plaintextLimit, remaining);
          healthy();
          MessageProp prop = new MessageProp(0, true);
          byte[] token = context.wrap(bytes, position, count, prop);
          properties(prop, true);
          require(token != null && token.length > 0 && token.length <= SERVER_RECEIVE_MAX,
              "actual sent token exceeds server maximum");
          DataOutputStream framed = new DataOutputStream(rawOutput);
          framed.writeInt(token.length);
          framed.write(token);
          facts.gssWraps++;
          position += count;
          remaining -= count;
        }
      } catch (Exception failure) {
        ready = false;
        throw new IOException("normal protected output refused");
      }
    }

    private final OutputStream protectedOutput = new OutputStream() {
      @Override public void write(int value) throws IOException { write(new byte[] {(byte) value}, 0, 1); }
      @Override public void write(byte[] value, int offset, int length) throws IOException {
        protectedWrite(value, offset, length);
      }
      @Override public void flush() throws IOException { owner(); rawOutput.flush(); }
    };

    private final InputStream protectedInput = new InputStream() {
      @Override public int read() throws IOException {
        byte[] value = new byte[1];
        return read(value, 0, 1) == -1 ? -1 : value[0] & 255;
      }
      @Override public int read(byte[] target, int offset, int length) throws IOException {
        owner();
        require(ready && !closeAttempted, "GSS application stream unavailable");
        if (length == 0) return 0;
        try {
          if (decoded == null) {
            int first = rawInput.read();
            if (first < 0) return -1;
            long size = first;
            for (int index = 0; index < 3; index++) {
              int next = rawInput.read();
              require(next >= 0, "normal token prefix incomplete");
              size = (size << 8) | next;
            }
            require(size > 0 && size <= CLIENT_RECEIVE_MAX && ++receivedRecords <= 4096,
                "actual received token maximum differs");
            receivedBytes += (int) size;
            require(receivedBytes <= 1048576, "normal received token aggregate bound");
            byte[] token = exact(rawInput, (int) size);
            healthy();
            MessageProp prop = new MessageProp(0, false);
            decoded = context.unwrap(token, 0, token.length, prop);
            properties(prop, true);
            require(decoded != null && decoded.length > 0 && decoded.length <= SERVER_RECEIVE_MAX,
                "normal plaintext record bound");
            facts.gssUnwraps++;
            facts.maxReceivedToken = Math.max(facts.maxReceivedToken, (int) size);
            decodedPosition = 0;
          }
          int count = Math.min(length, decoded.length - decodedPosition);
          System.arraycopy(decoded, decodedPosition, target, offset, count);
          decodedPosition += count;
          if (decodedPosition == decoded.length) { decoded = null; decodedPosition = 0; }
          return count;
        } catch (Exception failure) {
          ready = false;
          throw new IOException("normal protected input refused");
        }
      }
    };

    byte[] readBlock(LocatedBlock located, long offset, int length) throws Exception {
      owner();
      require(ready && !closeAttempted && length > 0 && length <= 1025 && offset >= 0
          && offset + length <= located.getBlockSize(), "bounded real block range required");
      new Sender(new DataOutputStream(protectedOutput)).readBlock(located.getBlock(), located.getBlockToken(),
          "prisena-normal-public", offset, length, true, CachingStrategy.newDefaultStrategy());
      CodedInputStream responseBytes = coded(exact(protectedInput,
          delimitedLength(protectedInput, 65536)), 65536);
      BlockOpResponseProto response = BlockOpResponseProto.parseFrom(responseBytes);
      require(responseBytes.isAtEnd() && response.getStatus() == Status.SUCCESS && response.hasReadOpChecksumInfo()
          && !response.hasMessage(), "actual successful BlockOpResponse required");
      DataChecksum checksum = DataTransferProtoUtil.fromProto(response.getReadOpChecksumInfo().getChecksum());
      require(checksum != null && checksum.getChecksumType() == DataChecksum.Type.CRC32C
          && checksum.getBytesPerChecksum() == 512 && checksum.getChecksumSize() == 4,
          "actual stored checksum cohort differs");
      long nextOffset = response.getReadOpChecksumInfo().getChunkOffset();
      require(nextOffset >= 0 && nextOffset <= offset && offset - nextOffset < 512,
          "actual checksum-aligned first offset differs");
      ByteArrayOutputStream requested = new ByteArrayOutputStream(length);
      DataInputStream input = new DataInputStream(protectedInput);
      long lastSequence = -1;
      boolean terminal = false;
      for (int packet = 0; packet < 512; packet++) {
        int packetBytes = input.readInt();
        int protoBytes = input.readUnsignedShort();
        require(packetBytes >= 4 && packetBytes <= MAX_PACKET_BYTES && protoBytes > 0
            && protoBytes <= PacketHeader.PKT_MAX_HEADER_LEN - PacketHeader.PKT_LENGTHS_LEN,
            "actual HDFS packet prefix limit");
        PacketHeader header = new PacketHeader();
        header.setFieldsFromData(packetBytes, exact(input, protoBytes));
        require(header.sanityCheck(lastSequence) && header.getOffsetInBlock() == nextOffset
            && !header.getSyncBlock(), "actual packet header differs");
        lastSequence = header.getSeqno();
        int dataBytes = header.getDataLen();
        require(dataBytes >= 0 && dataBytes <= BLOCK_BYTES && nextOffset + dataBytes <= located.getBlockSize(),
            "actual packet block bounds differ");
        int chunks = dataBytes == 0 ? 0 : 1 + (dataBytes - 1) / 512;
        int checksumBytes = chunks * 4;
        require(packetBytes == 4 + checksumBytes + dataBytes, "actual packet checksum/data lengths differ");
        byte[] sums = exact(input, checksumBytes);
        byte[] data = exact(input, dataBytes);
        if (dataBytes > 0) {
          checksum.verifyChunkedSums(ByteBuffer.wrap(data), ByteBuffer.wrap(sums), "normal-public", nextOffset);
        }
        long copyStart = Math.max(offset, nextOffset);
        long copyEnd = Math.min(offset + length, nextOffset + dataBytes);
        if (copyEnd > copyStart) {
          require(requested.size() <= length - (copyEnd - copyStart), "normal requested range aggregate bound");
          requested.write(data, Math.toIntExact(copyStart - nextOffset), Math.toIntExact(copyEnd - copyStart));
        }
        nextOffset += dataBytes;
        facts.gssPackets++;
        facts.gssChecksumChunks += chunks;
        if (header.isLastPacketInBlock()) { terminal = true; break; }
      }
      require(terminal && requested.size() == length, "real packet response incomplete");
      ClientReadStatusProto.newBuilder().setStatus(Status.CHECKSUM_OK).build().writeDelimitedTo(protectedOutput);
      protectedOutput.flush(); // Unlike BlockReaderRemote's helper, this IOException is never swallowed.
      facts.gssAckWrites++;
      facts.gssBlockReads++;
      return requested.toByteArray();
    }

    void finish() throws Exception {
      owner();
      socket.shutdownOutput();
      require(protectedInput.read() == -1, "actual normal GSS connection EOF unavailable");
      healthy();
      facts.gssCleanEof = true;
    }

    @Override public void close() throws IOException {
      owner();
      require(!closeAttempted, "GSS cleanup already attempted");
      closeAttempted = true;
      ready = false;
      boolean clean = true;
      if (socket != null) try { socket.close(); } catch (Throwable failure) { clean = false; }
      boolean contextSettled = (!creationAttempted || creationReturned)
          && (!credentialCreationAttempted || credentialCreationReturned);
      if (context != null) {
        try { context.dispose(); context = null; }
        catch (Throwable failure) { clean = false; contextSettled = false; }
      }
      if (contextSettled && credential != null) {
        try { credential.dispose(); credential = null; }
        catch (Throwable failure) { clean = false; }
      }
      if (!clean || !contextSettled) {
        retainUncertain(this);
        throw new IOException("normal GSS cleanup remains uncertain");
      }
      decoded = null;
      facts.gssCloseReturned = true;
    }
  }

  private static void gss(List<LocatedBlock> blocks, InetSocketAddress endpoint,
      String principal, String service, byte[] oracle, Facts facts) throws Exception {
    GssClient client = new GssClient(principal, service, facts);
    try {
      facts.stage = "gss-real-datanode-negotiate";
      client.open(endpoint);
      facts.stage = "gss-real-block-ranges";
      for (long[] range : RANGES) {
        long position = range[0];
        int remaining = Math.toIntExact(range[1]);
        ByteArrayOutputStream actual = new ByteArrayOutputStream(remaining);
        while (remaining > 0) {
          LocatedBlock found = null;
          for (LocatedBlock block : blocks) {
            if (position >= block.getStartOffset() && position < block.getStartOffset() + block.getBlockSize()) {
              found = block;
              break;
            }
          }
          require(found != null, "real NN block range not covered");
          long blockOffset = position - found.getStartOffset();
          int count = Math.min(remaining, Math.toIntExact(found.getBlockSize() - blockOffset));
          actual.write(client.readBlock(found, blockOffset, count));
          position += count;
          remaining -= count;
        }
        verifyOracle(actual.toByteArray(), oracle, Math.toIntExact(range[0]), Math.toIntExact(range[1]));
        facts.gssRangeReads++;
      }
      require(facts.gssBlockReads == 7 && facts.gssAckWrites == 7, "actual same-connection READ reuse differs");
      client.finish();
    } finally { client.close(); }
  }

  public static void main(String[] args) {
    Facts facts = new Facts();
    UserGroupInformation ugi = null;
    boolean loginOwned = false;
    try {
      require(args.length == 4, "oracle path, fresh HDFS path, client principal and keytab required");
      require(args[1].matches("/prisena-tests/coexistence-[A-Za-z0-9-]{1,64}/proof\\.parquet"),
          "fresh owned coexistence path required");
      require(args[2].length() <= 1024 && args[2].matches("[A-Za-z0-9._-]+@[A-Za-z0-9._-]+"),
          "explicit fixture client principal required");
      require(java.nio.file.Path.of(args[3]).isAbsolute(), "explicit fixture keytab path required");
      require("true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))
          && "false".equals(System.getProperty("sun.security.jgss.native"))
          && "true".equals(System.getProperty("sun.security.krb5.disableReferrals")),
          "explicit normal Java Kerberos policy required");
      byte[] publicOracle = oracle(args[0]);
      facts.oracleValidated = true;
      Configuration conf = new Configuration(false);
      conf.addResource(new Path("/state/hdfs-conf/core-site.xml"));
      conf.addResource(new Path("/state/hdfs-conf/hdfs-site.xml"));
      require("kerberos".equals(raw(conf, "hadoop.security.authentication"))
          && "privacy".equals(raw(conf, "hadoop.rpc.protection"))
          && "privacy".equals(raw(conf, "dfs.data.transfer.protection"))
          && "512".equals(raw(conf, "io.bytes.per.checksum"))
          && "CRC32C".equals(raw(conf, "dfs.checksum.type")), "ordinary fixture policy differs");
      URI nn = URI.create(raw(conf, "fs.defaultFS"));
      require("hdfs".equals(nn.getScheme()) && "127.0.0.1".equals(nn.getHost()) && nn.getPort() == 19100
          && nn.getUserInfo() == null && nn.getQuery() == null && nn.getFragment() == null
          && (nn.getPath().isEmpty() || "/".equals(nn.getPath())), "explicit normal NN URI differs");
      require("127.0.0.1:19966".equals(raw(conf, "dfs.datanode.address"))
          && "127.0.0.1".equals(raw(conf, "dfs.datanode.prisena.gss.bind.ipv4"))
          && "19968".equals(raw(conf, "dfs.datanode.prisena.gss.port")), "explicit single-DN mapping differs");
      String service = raw(conf, "dfs.datanode.prisena.gss.principal");
      require(service.equals(raw(conf, "dfs.datanode.kerberos.principal"))
          && service.startsWith("dn/localhost@") && service.substring(service.lastIndexOf('@'))
              .equals(args[2].substring(args[2].lastIndexOf('@'))), "explicit DataNode service differs");
      conf.set("fs.hdfs.impl", "org.apache.hadoop.hdfs.DistributedFileSystem");
      UserGroupInformation.setConfiguration(conf);
      facts.stage = "explicit-client-keytab-login";
      ugi = UserGroupInformation.loginUserFromKeytabAndReturnUGI(args[2], args[3]);
      loginOwned = true;
      require(ugi.isFromKeytab() && args[2].equals(ugi.getUserName()) && ugi.getRealUser() == null,
          "actual explicit fixture login differs");
      final UserGroupInformation selected = ugi;
      selected.doAs((PrivilegedExceptionAction<Void>) () -> {
        FileSystem rawFs = FileSystem.newInstance(nn, conf);
        try {
          require(rawFs.getClass() == DistributedFileSystem.class, "unmodified public HDFS filesystem required");
          DistributedFileSystem fs = (DistributedFileSystem) rawFs;
          Path file = new Path(args[1]);
          awaitReady(fs, facts);
          ordinary(fs, file, publicOracle, facts);
          List<LocatedBlock> blocks = locations(fs, file,
              new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 19966), facts);
          gss(blocks, new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 19968),
              args[2], service, publicOracle, facts);
          return null;
        } finally {
          // DFSClient.closeOutputStreams(false) retries and suppresses output-close
          // errors. It must not overwrite a previously uncertain caller-owned stream.
          if (hasUncertainOwner()) { retainUncertain(rawFs); }
          else {
            try { rawFs.close(); facts.filesystemCloseReturned = true; }
            catch (Throwable failure) { retainUncertain(rawFs); throw failure; }
          }
        }
      });
      facts.stage = "normal-public-coexistence-complete";
    } catch (Throwable failure) {
      facts.failureClass = failure.getClass().getName();
    } finally {
      if (loginOwned && facts.filesystemCloseReturned && !hasUncertainOwner()) {
        try { ugi.logoutUserFromKeytab(); facts.loginLogoutReturned = true; }
        catch (Throwable failure) { retainUncertain(ugi); facts.failureClass = failure.getClass().getName(); }
      } else if (loginOwned) { retainUncertain(ugi); }
    }
    boolean passed = facts.failureClass.isEmpty() && facts.oracleValidated && facts.normalReadinessObserved
        && !facts.ordinaryCloseUncertain && facts.writerCloseReturned && facts.ordinarySequential
        && facts.ordinaryPositioned && facts.ordinaryStreamReuse && facts.ordinaryReadback && facts.closedFileObserved
        && facts.filesystemCloseReturned && facts.loginLogoutReturned && facts.gssNegotiated && facts.gssCleanEof
        && facts.gssCloseReturned && facts.blocks == 6 && facts.ordinaryRangeReads == 5 && facts.gssRangeReads == 5
        && facts.gssBlockReads == 7 && facts.gssAckWrites == 7 && facts.gssPackets >= 14 && facts.gssChecksumChunks > 0
        && facts.gssWraps > 0 && facts.gssUnwraps > 0 && facts.maxReceivedToken > 0 && facts.maxReceivedToken <= 512;
    System.out.println("PRISENA_NORMAL_CLIENT {\"schema\":\"prisena-two-tcp-normal-client-v1\",\"passed\":" + passed
        + ",\"oracleValidated\":" + facts.oracleValidated
        + ",\"normalReadinessObserved\":" + facts.normalReadinessObserved
        + ",\"ordinaryCloseUncertain\":" + facts.ordinaryCloseUncertain
        + ",\"writerCloseReturned\":" + facts.writerCloseReturned + ",\"ordinarySequential\":" + facts.ordinarySequential
        + ",\"ordinaryPositioned\":" + facts.ordinaryPositioned + ",\"ordinaryPublicStreamReuse\":" + facts.ordinaryStreamReuse
        + ",\"ordinaryReadback\":" + facts.ordinaryReadback + ",\"closedFileObserved\":" + facts.closedFileObserved
        + ",\"filesystemCloseReturned\":" + facts.filesystemCloseReturned + ",\"loginLogoutReturned\":" + facts.loginLogoutReturned
        + ",\"gssNegotiated\":" + facts.gssNegotiated + ",\"gssCleanEof\":" + facts.gssCleanEof
        + ",\"gssCloseReturned\":" + facts.gssCloseReturned + ",\"blocks\":" + facts.blocks
        + ",\"ordinaryRangeReads\":" + facts.ordinaryRangeReads + ",\"gssRangeReads\":" + facts.gssRangeReads
        + ",\"gssBlockReads\":" + facts.gssBlockReads + ",\"gssAckWrites\":" + facts.gssAckWrites
        + ",\"gssPackets\":" + facts.gssPackets + ",\"gssChecksumChunks\":" + facts.gssChecksumChunks
        + ",\"gssWraps\":" + facts.gssWraps + ",\"gssUnwraps\":" + facts.gssUnwraps
        + ",\"maxReceivedToken\":" + facts.maxReceivedToken + ",\"stage\":\"" + facts.stage
        + "\",\"failureClass\":\"" + facts.failureClass
        + "\",\"expectedOracleSha256\":\"" + FILE_SHA + "\",\"expectedFileBytes\":346300,\"sameGssConnection\":"
        + (facts.gssNegotiated && facts.gssBlockReads == 7 && facts.gssAckWrites == 7 && facts.gssCloseReturned)
        + ",\"ordinaryTcpReuseQualified\":false,\"actualNn20Qualified\":false,\"applicationAcceptance\":false}");
    if (!passed) System.exit(1);
  }
}
