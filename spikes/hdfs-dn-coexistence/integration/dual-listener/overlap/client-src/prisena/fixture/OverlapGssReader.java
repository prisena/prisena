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
import org.apache.hadoop.fs.FileStatus;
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

/** One valid GSS read held for a parent-owned, finite mixed-peer observation. */
public final class OverlapGssReader {
  private static final int FILE_BYTES = 346300;
  private static final int BLOCK_BYTES = 65536;
  private static final String FILE_SHA = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588";
  private static final int CLIENT_RECEIVE_MAX = 512;
  private static final int SERVER_RECEIVE_MAX = 65536;
  private static final int MAX_PACKET_BYTES = 131072;
  private static final byte[] EMPTY = new byte[0];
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

  private static Throwable owningFailure;

  private OverlapGssReader() {}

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

  private static final class DriverFacts {
    final Facts transfer = new Facts();
    String role = "";
    String stage = "arguments";
    String failureStage = "";
    String failureClass = "";
    String firstBlockName = "";
    boolean loginReturned;
    boolean loginCreationUncertain;
    boolean filesystemCreationUncertain;
    boolean sixBlockShapeObserved;
    boolean readyReported;
    boolean goReceived;
    boolean earlyWithdrawn;
    boolean gssSessionOwnerSaved;
    boolean gssSessionConstructionUncertain;
    boolean gssOpenAttempted;
    boolean gssOpenReturned;
    boolean readReturned;
    boolean oracleMatched;
    boolean heldReported;
    boolean finishReceived;
    boolean controlEofObserved;
    boolean gssFinishAttempted;
    boolean gssCloseAttempted;
    boolean gssCloseUncertain;
    boolean filesystemCloseAttempted;
    boolean filesystemCloseUncertain;
    boolean logoutAttempted;
    boolean logoutUncertain;
    boolean hierarchyCloseSkipped;
    int commandBytesConsumed;

    void fail(Throwable failure) {
      if (owningFailure == null) {
        owningFailure = failure;
        failureStage = stage;
        String name = failure.getClass().getName();
        failureClass = name.matches("[A-Za-z0-9_.$]{1,256}") ? name : "unreported";
      } else if (owningFailure != failure) {
        owningFailure.addSuppressed(failure);
      }
    }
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
        && !Files.isSymbolicLink(path) && Files.size(path) == FILE_BYTES, "exact local oracle required");
    InputStream input = Files.newInputStream(path);
    Throwable primary = null;
    byte[] value;
    try {
      value = input.readNBytes(FILE_BYTES + 1);
    } catch (IOException | RuntimeException | Error failure) {
      primary = failure;
      throw failure;
    } finally {
      try { input.close(); }
      catch (IOException | RuntimeException | Error cleanup) {
        retainUncertain(input);
        if (primary == null) throw cleanup;
        if (primary != cleanup) primary.addSuppressed(cleanup);
      }
    }
    require(value.length == FILE_BYTES && FILE_SHA.equals(
        HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(value))), "local oracle hash differs");
    return value;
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

  private static List<LocatedBlock> closedShape(DistributedFileSystem fs, Path file, DriverFacts f)
      throws IOException {
    FileStatus status = fs.getFileStatus(file);
    require(status.isFile() && status.getLen() == FILE_BYTES && status.getReplication() == 1
        && status.getBlockSize() == BLOCK_BYTES && fs.isFileClosed(file), "closed replicated oracle file required");
    List<LocatedBlock> blocks = locations(fs, file,
        new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 19966), f.transfer);
    for (int index = 0; index < blocks.size(); index++) {
      long expected = index < 5 ? BLOCK_BYTES : FILE_BYTES - 5L * BLOCK_BYTES;
      require(blocks.get(index).getBlockSize() == expected, "exact closed block sizes required");
    }
    require(blocks.get(0).getBlock().getNumBytes() == BLOCK_BYTES, "exact first block required");
    String name = blocks.get(0).getBlock().getBlockName();
    require(name.equals("blk_" + blocks.get(0).getBlock().getBlockId()) && name.length() <= 24,
        "public block name differs");
    f.firstBlockName = name;
    f.sixBlockShapeObserved = true;
    return blocks;
  }

  private static int controlByte(DriverFacts f) throws IOException {
    int value = System.in.read();
    if (value < 0) f.controlEofObserved = true;
    else {
      f.commandBytesConsumed++;
      require(f.commandBytesConsumed <= 10, "finite private command bytes required");
    }
    return value;
  }

  private static void commandTail(String tail, boolean eof, DriverFacts f) throws IOException {
    for (int index = 0; index < tail.length(); index++) {
      require(controlByte(f) == tail.charAt(index), "private control command differs");
    }
    if (eof) require(controlByte(f) == -1, "private control trailing input refused");
  }

  private static boolean firstCommand(DriverFacts f) throws IOException {
    int first = controlByte(f);
    if (first == -1) { f.earlyWithdrawn = true; return false; }
    if (first == 'G') {
      commandTail("O\n", false, f);
      f.goReceived = true;
      return true;
    }
    require(first == 'F', "private first command differs");
    commandTail("INISH\n", true, f);
    f.finishReceived = true;
    f.earlyWithdrawn = true;
    return false;
  }

  private static void dataPhase(List<LocatedBlock> blocks, String principal, String service,
      byte[] oracle, DriverFacts f) {
    GssClient client = null;
    boolean constructing = false;
    try {
      f.stage = "ready";
      NormalServiceControl.report("READY");
      f.readyReported = true;
      if (!firstCommand(f)) return;
      // No session or DataNode peer exists before the actual GO command is consumed.
      f.stage = "gss-session-create";
      constructing = true;
      client = new GssClient(principal, service, f.transfer);
      constructing = false;
      f.gssSessionOwnerSaved = true;
      f.stage = "gss-open";
      f.gssOpenAttempted = true;
      client.open(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 19968));
      f.gssOpenReturned = true;
      f.stage = "one-valid-gss-read";
      byte[] actual = client.readBlock(blocks.get(0), 17L, 1025);
      f.readReturned = true;
      verifyOracle(actual, oracle, 17, 1025);
      f.oracleMatched = true;
      f.transfer.gssRangeReads++;
      require(f.transfer.gssBlockReads == 1 && f.transfer.gssAckWrites == 1,
          "one actual valid READ and status write required");
      f.stage = "read-held";
      NormalServiceControl.report("READ_HELD");
      f.heldReported = true;
      commandTail("FINISH\n", true, f);
      f.finishReceived = true;
      f.stage = "gss-finish";
      f.gssFinishAttempted = true;
      client.finish();
    } catch (Throwable failure) {
      f.gssSessionConstructionUncertain = constructing;
      f.fail(failure);
    } finally {
      if (client != null) {
        f.stage = "gss-close";
        f.gssCloseAttempted = true;
        try { client.close(); }
        catch (Throwable failure) {
          f.gssCloseUncertain = true;
          retainUncertain(client);
          f.fail(failure);
        }
      }
    }
  }

  private static void filesystem(URI nn, Configuration conf, String supplied, String principal,
      String service, byte[] oracle, DriverFacts f) {
    DistributedFileSystem owner = null;
    boolean creating = false;
    try {
      f.stage = "filesystem-create";
      creating = true;
      owner = new DistributedFileSystem();
      owner.initialize(nn, conf);
      creating = false;
      f.stage = "closed-file-witness";
      List<LocatedBlock> blocks = closedShape(owner, new Path(supplied), f);
      dataPhase(blocks, principal, service, oracle, f);
    } catch (Throwable failure) {
      f.filesystemCreationUncertain = creating;
      f.fail(failure);
    } finally {
      if (owner != null) {
        if (f.filesystemCreationUncertain || f.gssSessionConstructionUncertain || hasUncertainOwner()) {
          f.hierarchyCloseSkipped = true;
          retainUncertain(owner);
        } else {
          f.stage = "filesystem-close";
          f.filesystemCloseAttempted = true;
          try { owner.close(); f.transfer.filesystemCloseReturned = true; }
          catch (Throwable failure) {
            f.filesystemCloseUncertain = true;
            retainUncertain(owner);
            f.fail(failure);
          }
        }
      }
    }
  }

  private static boolean result(DriverFacts f, boolean passed, boolean cleanlyWithdrawn) {
    Facts t = f.transfer;
    String line = "PRISENA_OVERLAP_GSS {\"schema\":\"prisena-overlap-gss-v1\",\"role\":\"" + f.role
        + "\",\"mode\":\"gss\",\"passed\":" + passed + ",\"cleanlyWithdrawn\":" + cleanlyWithdrawn
        + ",\"localOracleValidated\":" + t.oracleValidated + ",\"loginReturned\":" + f.loginReturned
        + ",\"closedFileObserved\":" + t.closedFileObserved + ",\"sixBlockShapeObserved\":" + f.sixBlockShapeObserved
        + ",\"blocks\":" + t.blocks + ",\"firstBlockName\":\"" + f.firstBlockName
        + "\",\"readyReported\":" + f.readyReported + ",\"goReceived\":" + f.goReceived
        + ",\"earlyWithdrawn\":" + f.earlyWithdrawn + ",\"commandBytesConsumed\":" + f.commandBytesConsumed
        + ",\"gssSessionOwnerSaved\":" + f.gssSessionOwnerSaved
        + ",\"gssSessionConstructionUncertain\":" + f.gssSessionConstructionUncertain
        + ",\"gssOpenAttempted\":" + f.gssOpenAttempted + ",\"gssOpenReturned\":" + f.gssOpenReturned
        + ",\"gssNegotiated\":" + t.gssNegotiated + ",\"readReturned\":" + f.readReturned
        + ",\"oracleMatched\":" + f.oracleMatched + ",\"logicalReadOffset\":" + (f.readReturned ? 17 : -1)
        + ",\"logicalReadBytes\":" + (f.readReturned ? 1025 : 0) + ",\"heldReported\":" + f.heldReported
        + ",\"finishReceived\":" + f.finishReceived + ",\"controlEofObserved\":" + f.controlEofObserved
        + ",\"gssRangeReads\":" + t.gssRangeReads + ",\"gssBlockReads\":" + t.gssBlockReads
        + ",\"gssAckWrites\":" + t.gssAckWrites + ",\"gssPackets\":" + t.gssPackets
        + ",\"gssChecksumChunks\":" + t.gssChecksumChunks + ",\"gssWraps\":" + t.gssWraps
        + ",\"gssUnwraps\":" + t.gssUnwraps + ",\"maxReceivedToken\":" + t.maxReceivedToken
        + ",\"gssFinishAttempted\":" + f.gssFinishAttempted + ",\"gssCleanEof\":" + t.gssCleanEof
        + ",\"gssCloseAttempted\":" + f.gssCloseAttempted + ",\"gssCloseReturned\":" + t.gssCloseReturned
        + ",\"gssCloseUncertain\":" + f.gssCloseUncertain
        + ",\"filesystemCloseAttempted\":" + f.filesystemCloseAttempted
        + ",\"filesystemCloseReturned\":" + t.filesystemCloseReturned
        + ",\"filesystemCloseUncertain\":" + f.filesystemCloseUncertain
        + ",\"logoutAttempted\":" + f.logoutAttempted + ",\"logoutReturned\":" + t.loginLogoutReturned
        + ",\"logoutUncertain\":" + f.logoutUncertain + ",\"hierarchyCloseSkipped\":" + f.hierarchyCloseSkipped
        + ",\"uncertainOwnerRetained\":" + hasUncertainOwner()
        + ",\"loginCreationUncertain\":" + f.loginCreationUncertain
        + ",\"filesystemCreationUncertain\":" + f.filesystemCreationUncertain
        + ",\"stage\":\"" + f.stage + "\",\"failureStage\":\"" + f.failureStage
        + "\",\"failureClass\":\"" + f.failureClass
        + "\",\"lastServerAckConsumptionQualified\":false,\"fourEstablishedMixedPeersAfterValidReadsObserved\":false"
        + ",\"transportQualified\":false,\"actualNn20Qualified\":false,\"fullAuthenticationQualified\":false"
        + ",\"fullSourceNativeClosureQualified\":false,\"fundingQualified\":false"
        + ",\"readerCredentialBoundaryQualified\":false,\"applicationAcceptance\":false}";
    if (line.length() > 4096) return false;
    System.out.println(line);
    System.out.flush();
    return !System.out.checkError();
  }

  public static void main(String[] args) {
    DriverFacts f = new DriverFacts();
    UserGroupInformation ugi = null;
    boolean creatingLogin = false;
    try {
      require(args.length == 5, "five explicit fixture arguments required");
      require("gss-1".equals(args[4]) || "gss-2".equals(args[4]), "fixed GSS role required");
      f.role = args[4];
      require(args[1].matches("/prisena-tests/coexistence-[A-Za-z0-9-]{1,64}/proof\\.parquet"),
          "owned closed HDFS path required");
      require(args[2].length() <= 1024 && args[2].matches("[A-Za-z0-9._-]+@[A-Za-z0-9._-]+")
          && java.nio.file.Path.of(args[3]).isAbsolute(), "explicit fixture principal/keytab required");
      require("true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))
          && "false".equals(System.getProperty("sun.security.jgss.native"))
          && "true".equals(System.getProperty("sun.security.krb5.disableReferrals"))
          && "/state/fixture/krb5.conf".equals(System.getProperty("java.security.krb5.conf")),
          "explicit Java Kerberos policy required");
      byte[] publicOracle = oracle(args[0]);
      f.transfer.oracleValidated = true;
      Configuration conf = NormalServiceControl.configuration(new String[0]);
      require("kerberos".equals(raw(conf, "hadoop.security.authentication"))
          && "privacy".equals(raw(conf, "hadoop.rpc.protection"))
          && "privacy".equals(raw(conf, "dfs.data.transfer.protection"))
          && "CRC32C".equals(raw(conf, "dfs.checksum.type"))
          && "512".equals(raw(conf, "io.bytes.per.checksum"))
          && "127.0.0.1:19966".equals(raw(conf, "dfs.datanode.address"))
          && "127.0.0.1".equals(raw(conf, "dfs.datanode.prisena.gss.bind.ipv4"))
          && "19968".equals(raw(conf, "dfs.datanode.prisena.gss.port")), "explicit same fixture policy required");
      require("false".equals(raw(conf, "dfs.client.read.shortcircuit"))
          && "false".equals(raw(conf, "dfs.client.domain.socket.data.traffic"))
          && conf.getRaw("dfs.domain.socket.path") == null, "explicit public TCP policy required");
      URI nn = URI.create(raw(conf, "fs.defaultFS"));
      require("hdfs".equals(nn.getScheme()) && "127.0.0.1".equals(nn.getHost()) && nn.getPort() == 19100
          && nn.getUserInfo() == null && nn.getQuery() == null && nn.getFragment() == null
          && (nn.getPath().isEmpty() || "/".equals(nn.getPath())), "exact normal NN URI required");
      String service = raw(conf, "dfs.datanode.prisena.gss.principal");
      require(service.equals(raw(conf, "dfs.datanode.kerberos.principal"))
          && service.startsWith("dn/localhost@") && service.substring(service.lastIndexOf('@'))
              .equals(args[2].substring(args[2].lastIndexOf('@'))), "explicit DataNode service differs");
      conf.set("fs.hdfs.impl", "org.apache.hadoop.hdfs.DistributedFileSystem");
      UserGroupInformation.setConfiguration(conf);
      f.stage = "explicit-keytab-login";
      creatingLogin = true;
      ugi = UserGroupInformation.loginUserFromKeytabAndReturnUGI(args[2], args[3]);
      creatingLogin = false;
      f.loginReturned = true;
      require(ugi.isFromKeytab() && args[2].equals(ugi.getUserName()) && ugi.getRealUser() == null,
          "actual explicit fixture login differs");
      ugi.doAs((PrivilegedExceptionAction<Void>) () -> {
        filesystem(nn, conf, args[1], args[2], service, publicOracle, f);
        return null;
      });
    } catch (Throwable failure) {
      f.loginCreationUncertain = creatingLogin;
      f.fail(failure);
    } finally {
      if (ugi != null) {
        if (f.transfer.filesystemCloseReturned && !f.gssSessionConstructionUncertain && !hasUncertainOwner()) {
          f.stage = "logout";
          f.logoutAttempted = true;
          try { ugi.logoutUserFromKeytab(); f.transfer.loginLogoutReturned = true; }
          catch (Throwable failure) {
            f.logoutUncertain = true;
            retainUncertain(ugi);
            f.fail(failure);
          }
        } else {
          f.hierarchyCloseSkipped = true;
          retainUncertain(ugi);
        }
      }
    }
    Facts t = f.transfer;
    boolean retired = owningFailure == null && !hasUncertainOwner() && f.loginReturned
        && !f.loginCreationUncertain && !f.filesystemCreationUncertain && !f.gssSessionConstructionUncertain
        && !f.gssCloseUncertain && !f.filesystemCloseUncertain && !f.logoutUncertain && !f.hierarchyCloseSkipped
        && f.filesystemCloseAttempted && t.filesystemCloseReturned && f.logoutAttempted && t.loginLogoutReturned;
    boolean prepared = t.oracleValidated && t.closedFileObserved && f.sixBlockShapeObserved
        && t.blocks == 6 && f.readyReported;
    boolean passed = retired && prepared && !f.earlyWithdrawn && f.goReceived && f.gssSessionOwnerSaved
        && f.gssOpenAttempted && f.gssOpenReturned && t.gssNegotiated && f.readReturned && f.oracleMatched
        && f.heldReported && f.finishReceived && f.controlEofObserved && f.commandBytesConsumed == 10
        && f.gssFinishAttempted && t.gssCleanEof && f.gssCloseAttempted && t.gssCloseReturned
        && t.gssRangeReads == 1 && t.gssBlockReads == 1 && t.gssAckWrites == 1
        && t.gssPackets >= 2 && t.gssPackets <= 512 && t.gssChecksumChunks > 0 && t.gssChecksumChunks <= 128
        && t.gssWraps > 0 && t.gssWraps <= 4096 && t.gssUnwraps > 0 && t.gssUnwraps <= 4096
        && t.maxReceivedToken > 0 && t.maxReceivedToken <= 512;
    boolean cleanlyWithdrawn = retired && prepared && f.earlyWithdrawn && f.controlEofObserved
        && !f.goReceived && !f.gssSessionOwnerSaved && !f.gssOpenAttempted && !f.gssOpenReturned
        && !t.gssNegotiated && !f.readReturned && !f.oracleMatched && !f.heldReported
        && !f.gssFinishAttempted && !f.gssCloseAttempted && !t.gssCloseReturned
        && (f.commandBytesConsumed == 0 || f.commandBytesConsumed == 7);
    if (passed) f.stage = "one-valid-read-and-close-complete";
    else if (cleanlyWithdrawn) f.stage = "early-withdrawn-complete";
    boolean reported = false;
    try { reported = result(f, passed, cleanlyWithdrawn); }
    catch (Throwable failure) { f.fail(failure); }
    if ((!passed && !cleanlyWithdrawn) || !reported) System.exit(1);
  }
}
