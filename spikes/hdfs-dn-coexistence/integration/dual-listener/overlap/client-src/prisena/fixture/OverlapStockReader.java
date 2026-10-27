package prisena.fixture;

import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.security.MessageDigest;
import java.security.PrivilegedExceptionAction;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.fs.FSDataInputStream;
import org.apache.hadoop.fs.FileStatus;
import org.apache.hadoop.fs.Path;
import org.apache.hadoop.hdfs.DistributedFileSystem;
import org.apache.hadoop.hdfs.protocol.LocatedBlock;
import org.apache.hadoop.hdfs.protocol.LocatedBlocks;
import org.apache.hadoop.security.UserGroupInformation;

/** One finite ordinary read. Peer overlap requires independent parent evidence. */
public final class OverlapStockReader {
  private static final int FILE_BYTES = 346300;
  private static final int BLOCK_BYTES = 65536;
  private static final String FILE_SHA =
      "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588";
  private static final Object[] UNCERTAIN_OWNERS = new Object[4];
  private static Throwable owningFailure;

  private OverlapStockReader() { }

  private static final class Facts {
    String role = "";
    boolean localOracleValidated;
    boolean loginReturned;
    boolean loginCreationUncertain;
    boolean filesystemCreationUncertain;
    boolean inputCreationUncertain;
    boolean mainThreadSubjectActionObserved;
    boolean closedFileObserved;
    boolean sixBlockShapeObserved;
    boolean readyBarrierReported;
    boolean goReceived;
    boolean earlyWithdrawn;
    boolean inputOpenReturned;
    boolean readReturned;
    boolean oracleMatched;
    boolean readHeldBarrierReported;
    boolean finishReceived;
    boolean controlEofReceived;
    boolean inputCloseAttempted;
    boolean inputCloseReturned;
    boolean inputCloseUncertain;
    boolean filesystemCloseAttempted;
    boolean filesystemCloseReturned;
    boolean filesystemCloseUncertain;
    boolean logoutAttempted;
    boolean logoutReturned;
    boolean logoutUncertain;
    boolean hierarchyCloseSkipped;
    long initialPosition = -1;
    long positionAfterRead = -1;
    String firstBlockName = "";
    String stage = "arguments";
    String failureStage = "";
    String failureClass = "";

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

  private static void retain(Object owner) {
    for (Object held : UNCERTAIN_OWNERS) if (held == owner) return;
    for (int index = 0; index < UNCERTAIN_OWNERS.length; index++) {
      if (UNCERTAIN_OWNERS[index] == null) { UNCERTAIN_OWNERS[index] = owner; return; }
    }
    throw new IllegalStateException("finite owner retention invariant");
  }

  private static boolean uncertain() {
    for (Object held : UNCERTAIN_OWNERS) if (held != null) return true;
    return false;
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
        retain(input);
        if (primary == null) throw cleanup;
        if (primary != cleanup) primary.addSuppressed(cleanup);
      }
    }
    require(value.length == FILE_BYTES && FILE_SHA.equals(
        HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(value))), "local oracle hash differs");
    return value;
  }

  private static void closedShape(DistributedFileSystem fs, Path file, Facts facts) throws IOException {
    FileStatus status = fs.getFileStatus(file);
    require(status.isFile() && status.getLen() == FILE_BYTES && status.getReplication() == 1
        && status.getBlockSize() == BLOCK_BYTES && fs.isFileClosed(file), "closed replicated oracle file required");
    LocatedBlocks observed = fs.getLocatedBlocks(file, 0, FILE_BYTES);
    require(observed != null && !observed.isUnderConstruction() && observed.getFileLength() == FILE_BYTES,
        "closed NN file witness required");
    List<LocatedBlock> blocks = observed.getLocatedBlocks();
    require(blocks != null && blocks.size() == 6, "six ordinary blocks required");
    long next = 0;
    for (int index = 0; index < blocks.size(); index++) {
      LocatedBlock block = blocks.get(index);
      long expected = index < 5 ? BLOCK_BYTES : FILE_BYTES - 5L * BLOCK_BYTES;
      require(!block.isStriped() && !block.isCorrupt() && block.getStartOffset() == next
          && block.getBlockSize() == expected && block.getLocations().length == 1
          && "127.0.0.1".equals(block.getLocations()[0].getIpAddr())
          && block.getLocations()[0].getXferPort() == 19966, "ordinary block shape differs");
      next = Math.addExact(next, block.getBlockSize());
    }
    require(next == FILE_BYTES && blocks.get(0).getBlock().getNumBytes() == BLOCK_BYTES,
        "exact first block required");
    String name = blocks.get(0).getBlock().getBlockName();
    require(name.equals("blk_" + blocks.get(0).getBlock().getBlockId()) && name.length() <= 24,
        "public block name differs");
    facts.firstBlockName = name;
    facts.closedFileObserved = true;
    facts.sixBlockShapeObserved = true;
  }

  private static void commandTail(String expected) throws IOException {
    for (int index = 0; index < expected.length(); index++) {
      require(System.in.read() == expected.charAt(index), "private control command differs");
    }
  }

  private static void finishAndEof(Facts facts) throws IOException {
    commandTail("FINISH\n");
    facts.finishReceived = true;
    require(System.in.read() == -1, "private control trailing input refused");
    facts.controlEofReceived = true;
  }

  /** A pre-GO close is planned withdrawal, never a successful data read. */
  private static boolean startOrWithdraw(Facts facts) throws IOException {
    int first = System.in.read();
    if (first == -1) {
      facts.controlEofReceived = true;
      facts.earlyWithdrawn = true;
      return false;
    }
    if (first == 'G') {
      commandTail("O\n");
      facts.goReceived = true;
      return true;
    }
    require(first == 'F', "private initial control command differs");
    commandTail("INISH\n");
    facts.finishReceived = true;
    require(System.in.read() == -1, "private control trailing input refused");
    facts.controlEofReceived = true;
    facts.earlyWithdrawn = true;
    return false;
  }

  private static void readAndHold(FSDataInputStream input, byte[] oracle, Facts facts) throws Exception {
    byte[] expected = Arrays.copyOf(oracle, BLOCK_BYTES);
    facts.initialPosition = input.getPos();
    require(facts.initialPosition == 0, "new public stream position differs");
    facts.stage = "positioned-read";
    byte[] actual = new byte[BLOCK_BYTES];
    input.readFully(0L, actual);
    facts.readReturned = true;
    require(Arrays.equals(actual, expected), "first full block differs");
    facts.oracleMatched = true;
    facts.positionAfterRead = input.getPos();
    require(facts.positionAfterRead == facts.initialPosition, "positioned read changed position");
    facts.stage = "read-held-barrier";
    NormalServiceControl.report("READ_HELD");
    facts.readHeldBarrierReported = true;
    facts.stage = "finish-command";
    finishAndEof(facts);
  }

  private static void filesystem(URI nn, Configuration conf, String supplied, byte[] oracle, Facts facts) {
    DistributedFileSystem owner = null;
    FSDataInputStream input = null;
    boolean creatingFilesystem = false;
    boolean creatingInput = false;
    try {
      facts.stage = "filesystem-create";
      creatingFilesystem = true;
      owner = new DistributedFileSystem();
      owner.initialize(nn, conf);
      creatingFilesystem = false;
      DistributedFileSystem fs = owner;
      facts.stage = "closed-file-witness";
      Path file = new Path(supplied);
      closedShape(fs, file, facts);
      facts.stage = "ready-barrier";
      NormalServiceControl.report("READY");
      facts.readyBarrierReported = true;
      facts.stage = "start-command";
      if (startOrWithdraw(facts)) {
        facts.stage = "input-open";
        creatingInput = true;
        input = fs.open(file, 8192);
        creatingInput = false;
        facts.inputOpenReturned = true;
        readAndHold(input, oracle, facts);
      }
    } catch (Throwable failure) {
      facts.filesystemCreationUncertain = creatingFilesystem;
      facts.inputCreationUncertain = creatingInput;
      facts.fail(failure);
    } finally {
      if (input != null) {
        facts.stage = "input-close";
        facts.inputCloseAttempted = true;
        try { input.close(); facts.inputCloseReturned = true; }
        catch (Throwable failure) { facts.inputCloseUncertain = true; retain(input); facts.fail(failure); }
      }
      if (owner != null) {
        if (facts.filesystemCreationUncertain || facts.inputCreationUncertain || uncertain()) {
          facts.hierarchyCloseSkipped = true;
          retain(owner);
        } else {
          facts.stage = "filesystem-close";
          facts.filesystemCloseAttempted = true;
          try { owner.close(); facts.filesystemCloseReturned = true; }
          catch (Throwable failure) { facts.filesystemCloseUncertain = true; retain(owner); facts.fail(failure); }
        }
      }
    }
  }

  private static boolean result(Facts f, boolean passed) {
    String line = "PRISENA_OVERLAP_STOCK {\"schema\":\"prisena-overlap-stock-v1\",\"role\":\"" + f.role
        + "\",\"passed\":" + passed + ",\"localOracleValidated\":" + f.localOracleValidated
        + ",\"loginReturned\":" + f.loginReturned
        + ",\"mainThreadSubjectActionObserved\":" + f.mainThreadSubjectActionObserved
        + ",\"closedFileObserved\":" + f.closedFileObserved + ",\"sixBlockShapeObserved\":" + f.sixBlockShapeObserved
        + ",\"readyBarrierReported\":" + f.readyBarrierReported + ",\"goReceived\":" + f.goReceived
        + ",\"earlyWithdrawn\":" + f.earlyWithdrawn + ",\"inputOpenReturned\":" + f.inputOpenReturned
        + ",\"readReturned\":" + f.readReturned + ",\"oracleMatched\":" + f.oracleMatched
        + ",\"readHeldBarrierReported\":" + f.readHeldBarrierReported
        + ",\"finishReceived\":" + f.finishReceived + ",\"controlEofReceived\":" + f.controlEofReceived
        + ",\"logicalReadBytes\":" + (f.readReturned ? BLOCK_BYTES : 0)
        + ",\"initialPosition\":" + f.initialPosition + ",\"positionAfterRead\":" + f.positionAfterRead
        + ",\"firstBlockName\":\"" + f.firstBlockName
        + "\",\"inputCloseAttempted\":" + f.inputCloseAttempted + ",\"inputCloseReturned\":" + f.inputCloseReturned
        + ",\"inputCloseUncertain\":" + f.inputCloseUncertain + ",\"filesystemCloseAttempted\":" + f.filesystemCloseAttempted
        + ",\"filesystemCloseReturned\":" + f.filesystemCloseReturned + ",\"filesystemCloseUncertain\":" + f.filesystemCloseUncertain
        + ",\"logoutAttempted\":" + f.logoutAttempted + ",\"logoutReturned\":" + f.logoutReturned
        + ",\"logoutUncertain\":" + f.logoutUncertain + ",\"hierarchyCloseSkipped\":" + f.hierarchyCloseSkipped
        + ",\"uncertainOwnerRetained\":" + uncertain()
        + ",\"loginCreationUncertain\":" + f.loginCreationUncertain
        + ",\"filesystemCreationUncertain\":" + f.filesystemCreationUncertain
        + ",\"inputCreationUncertain\":" + f.inputCreationUncertain
        + ",\"stage\":\"" + f.stage + "\",\"failureStage\":\"" + f.failureStage
        + "\",\"failureClass\":\"" + f.failureClass
        + "\",\"fourEstablishedMixedPeersAfterValidReadsObserved\":false,\"ordinaryTcpReuseQualified\":false"
        + ",\"actualNn20Qualified\":false,\"fullAuthenticationQualified\":false,\"fullSourceNativeClosureQualified\":false"
        + ",\"fundingQualified\":false,\"readerCredentialBoundaryQualified\":false,\"applicationAcceptance\":false}";
    // All fields are ASCII and bounded; include the one printed newline in the byte cap.
    if (line.length() + 1 > 4096) return false;
    System.out.println(line);
    System.out.flush();
    return !System.out.checkError();
  }

  public static void main(String[] args) {
    Facts facts = new Facts();
    Thread mainThread = Thread.currentThread();
    UserGroupInformation ugi = null;
    boolean creatingLogin = false;
    try {
      require(args.length == 5, "five explicit fixture arguments required");
      require("stock-1".equals(args[4]) || "stock-2".equals(args[4]), "explicit ordinary overlap role required");
      facts.role = args[4];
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
      facts.localOracleValidated = true;
      Configuration conf = NormalServiceControl.configuration(new String[0]);
      require("kerberos".equals(raw(conf, "hadoop.security.authentication"))
          && "privacy".equals(raw(conf, "hadoop.rpc.protection"))
          && "privacy".equals(raw(conf, "dfs.data.transfer.protection"))
          && "CRC32C".equals(raw(conf, "dfs.checksum.type"))
          && "512".equals(raw(conf, "io.bytes.per.checksum"))
          && "127.0.0.1:19966".equals(raw(conf, "dfs.datanode.address")), "same finite ordinary HDFS policy required");
      // Configuration(false) omits the empty XML value; getRaw therefore returns null.
      require("false".equals(raw(conf, "dfs.client.read.shortcircuit"))
          && "false".equals(raw(conf, "dfs.client.domain.socket.data.traffic"))
          && conf.getRaw("dfs.domain.socket.path") == null, "public TCP reader policy required");
      URI nn = URI.create(raw(conf, "fs.defaultFS"));
      require("hdfs".equals(nn.getScheme()) && "127.0.0.1".equals(nn.getHost()) && nn.getPort() == 19100
          && nn.getUserInfo() == null && nn.getQuery() == null && nn.getFragment() == null
          && (nn.getPath().isEmpty() || "/".equals(nn.getPath())), "exact normal NN URI required");
      // Public role label only; it grants no peer or transport evidence.
      conf.set("mapreduce.task.attempt.id", "prisena_overlap_" + args[4].replace('-', '_'));
      UserGroupInformation.setConfiguration(conf);
      facts.stage = "explicit-keytab-login";
      creatingLogin = true;
      ugi = UserGroupInformation.loginUserFromKeytabAndReturnUGI(args[2], args[3]);
      creatingLogin = false;
      facts.loginReturned = true;
      require(ugi.isFromKeytab() && args[2].equals(ugi.getUserName()) && ugi.getRealUser() == null,
          "actual explicit fixture login differs");
      ugi.doAs((PrivilegedExceptionAction<Void>) () -> {
        require(Thread.currentThread() == mainThread, "owning main thread required");
        facts.mainThreadSubjectActionObserved = true;
        filesystem(nn, conf, args[1], publicOracle, facts);
        return null;
      });
    } catch (Throwable failure) {
      facts.loginCreationUncertain = creatingLogin;
      facts.fail(failure);
    } finally {
      if (ugi != null) {
        if (facts.filesystemCloseReturned && !uncertain()) {
          facts.stage = "logout";
          facts.logoutAttempted = true;
          try { ugi.logoutUserFromKeytab(); facts.logoutReturned = true; }
          catch (Throwable failure) { facts.logoutUncertain = true; retain(ugi); facts.fail(failure); }
        } else {
          facts.hierarchyCloseSkipped = true;
          retain(ugi);
        }
      }
    }
    boolean preparedAndClosed = owningFailure == null && !uncertain() && facts.localOracleValidated
        && facts.loginReturned && facts.mainThreadSubjectActionObserved && facts.closedFileObserved
        && facts.sixBlockShapeObserved && facts.readyBarrierReported
        && facts.filesystemCloseReturned && facts.logoutReturned;
    boolean passed = preparedAndClosed && !facts.earlyWithdrawn && facts.goReceived && facts.inputOpenReturned
        && facts.readReturned && facts.oracleMatched && facts.readHeldBarrierReported
        && facts.finishReceived && facts.controlEofReceived && facts.inputCloseReturned
        && facts.initialPosition == 0 && facts.positionAfterRead == 0;
    boolean cleanWithdrawal = preparedAndClosed && facts.earlyWithdrawn && !facts.goReceived
        && facts.controlEofReceived && !facts.inputOpenReturned && !facts.readReturned
        && !facts.oracleMatched && !facts.readHeldBarrierReported && !facts.inputCloseAttempted
        && facts.initialPosition == -1 && facts.positionAfterRead == -1;
    if (passed) facts.stage = "public-read-and-close-complete";
    else if (cleanWithdrawal) facts.stage = "early-withdrawal-and-close-complete";
    boolean reported = false;
    try { reported = result(facts, passed); }
    catch (Throwable failure) { facts.fail(failure); }
    if ((!passed && !cleanWithdrawal) || !reported) System.exit(1);
  }
}
